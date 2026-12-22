//! Sign-in, MFA, session and sign-out handlers (PEHCHAAN-KAVACH §4).
//! Browsers receive an HttpOnly cookie. Native apps send `x-nirapad-client: native`
//! and receive the token in the body, then send it as a Bearer token.
//! A privileged account gets a pending session until it passes TOTP (§4.5).

use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::ConnectInfo,
    http::{header, HeaderMap},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::authz::enforce::AuthContext;
use crate::clock::Clock;
use crate::db::Db;
use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::identity::accounts::{self, AccountError};
use crate::identity::limits::{self, MAX_FAILURES_PER_ACCOUNT, MAX_FAILURES_PER_ADDRESS};
use crate::identity::password::{hash_password, verify_password};
use crate::identity::session::{hash_token, issue_token};
use crate::identity::sessions;
use crate::identity::totp::{self, TotpKey};

pub const SESSION_COOKIE: &str = "nirapad_session";

#[derive(Clone)]
pub struct AuthState {
    pub db: Db,
    pub clock: Arc<dyn Clock>,
    pub session_ttl_secs: i64,
    pub trusted_proxies: Arc<Vec<String>>,
    /// Required for TOTP. Absent means MFA enrolment is refused (fail closed).
    pub totp_key: Option<Arc<TotpKey>>,
    /// WebAuthn relying party. Absent means passkey routes are unavailable (fail closed).
    pub webauthn: Option<Arc<webauthn_rs::prelude::Webauthn>>,
    /// Hash verified against when the account is unknown, so timing does not reveal existence.
    pub dummy_hash: Arc<String>,
    /// Keys the stored account digests in `login_attempts` (defect L9). Production sets it from
    /// `LOGIN_LIMIT_KEY`; the constructor default is random for this process only.
    pub login_key: Arc<Vec<u8>>,
}

impl AuthState {
    pub fn new(
        db: Db,
        clock: Arc<dyn Clock>,
        session_ttl_secs: i64,
        trusted_proxies: Vec<String>,
        totp_key: Option<TotpKey>,
    ) -> Self {
        let dummy = hash_password("timing-equaliser-only").expect("dummy hash");
        Self {
            db,
            clock,
            session_ttl_secs,
            trusted_proxies: Arc::new(trusted_proxies),
            totp_key: totp_key.map(Arc::new),
            webauthn: None,
            dummy_hash: Arc::new(dummy),
            login_key: Arc::new(random_login_key()),
        }
    }

    /// Replaces the process-local default with a configured, stable key.
    pub fn with_login_key(mut self, key: Vec<u8>) -> Self {
        self.login_key = Arc::new(key);
        self
    }

    pub fn with_webauthn(mut self, w: webauthn_rs::prelude::Webauthn) -> Self {
        self.webauthn = Some(Arc::new(w));
        self
    }
}

/// Random 32-byte key for processes that were not given `LOGIN_LIMIT_KEY` (development and tests).
fn random_login_key() -> Vec<u8> {
    use rand::RngCore;
    let mut k = vec![0u8; crate::identity::limits::MIN_KEY_BYTES];
    rand::thread_rng().fill_bytes(&mut k);
    k
}

fn account_err(e: AccountError) -> ApiError {
    match e {
        AccountError::Db(_) | AccountError::Query => ApiError::Unavailable,
        _ => ApiError::Internal,
    }
}

fn store_err(_: sessions::SessionStoreError) -> ApiError {
    ApiError::Unavailable
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct CodeRequest {
    pub code: String,
}

#[derive(Debug, Serialize)]
pub struct SessionResponse {
    pub status: &'static str,
    pub account_id: i64,
    pub roles: Vec<&'static str>,
    pub csrf_token: String,
    pub expires_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub shadow: serde_json::Value,
}

/// The client address used for rate limiting. X-Forwarded-For is read only when the
/// direct peer is an explicitly trusted proxy; otherwise the socket address is used.
pub fn client_address(headers: &HeaderMap, peer: Option<SocketAddr>, trusted: &[String]) -> String {
    let peer_ip = peer
        .map(|p| p.ip().to_string())
        .unwrap_or_else(|| "unknown".into());
    if trusted.contains(&peer_ip) {
        if let Some(last) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|xff| xff.rsplit(',').next())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return last.to_string();
        }
    }
    peer_ip
}

fn session_cookie(token: &str, max_age: i64) -> String {
    format!(
        "{SESSION_COOKIE}={token}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Strict"
    )
}

fn role_names(roles: &[crate::authz::rbac::Role]) -> Vec<&'static str> {
    roles.iter().map(|r| r.as_str()).collect()
}

pub async fn login(
    Extension(st): Extension<AuthState>,
    connect: Option<ConnectInfo<SocketAddr>>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let now = st.clock.now_unix();
    let addr = client_address(&headers, connect.map(|c| c.0), &st.trusted_proxies);
    let account_key = body.username.trim().to_ascii_lowercase();
    let digest = limits::account_digest(&st.login_key, &account_key);

    let acct_failures = limits::failures(&st.db, "account_key", &digest, now)
        .await
        .map_err(store_err)?;
    let addr_failures = limits::failures(&st.db, "client_addr", &addr, now)
        .await
        .map_err(store_err)?;
    if acct_failures >= MAX_FAILURES_PER_ACCOUNT || addr_failures >= MAX_FAILURES_PER_ADDRESS {
        return Err(ApiError::RateLimited);
    }

    let found = accounts::find_by_email(&st.db, &body.username)
        .await
        .map_err(account_err)?;
    let hash = found
        .as_ref()
        .map(|a| a.password_hash.clone())
        .unwrap_or_else(|| st.dummy_hash.to_string());
    let password_ok = verify_password(&body.password, &hash).is_ok();
    let account = match found {
        Some(a) if a.is_active && password_ok => a,
        _ => {
            limits::record(&st.db, &digest, &addr, false, now)
                .await
                .map_err(store_err)?;
            return Err(ApiError::Unauthorized);
        }
    };
    limits::record(&st.db, &digest, &addr, true, now)
        .await
        .map_err(store_err)?;

    let privileged = account.is_privileged();
    let (token, token_hash) = issue_token();
    let (csrf_token, _) = issue_token();
    sessions::create(
        &st.db,
        account.id,
        &token_hash,
        &csrf_token,
        !privileged,
        now,
        st.session_ttl_secs,
        &addr,
    )
    .await
    .map_err(store_err)?;

    let status = match (privileged, account.totp_enrolled) {
        (false, _) => "signed_in",
        (true, true) => "mfa_required",
        (true, false) => "enrolment_required",
    };
    let native = headers
        .get("x-nirapad-client")
        .and_then(|v| v.to_str().ok())
        == Some("native");
    let payload = SessionResponse {
        status,
        account_id: account.id,
        roles: role_names(&account.roles),
        csrf_token,
        expires_at: now + st.session_ttl_secs,
        token: native.then(|| token.clone()),
        shadow: shadow_banner(),
    };
    let mut resp = Json(payload).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie(&token, st.session_ttl_secs)
            .parse()
            .map_err(|_| ApiError::Internal)?,
    );
    Ok(resp)
}

/// Completes MFA for a pending session with a current TOTP code.
pub async fn mfa(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<CodeRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = st.clock.now_unix();
    let account = accounts::get(&st.db, ctx.account_id)
        .await
        .map_err(account_err)?
        .ok_or(ApiError::Unauthorized)?;
    if ctx.mfa_verified {
        return Ok(Json(
            serde_json::json!({"status": "signed_in", "shadow": shadow_banner()}),
        ));
    }
    let key = st.totp_key.as_ref().ok_or(ApiError::Unavailable)?;
    let (sealed, confirmed) = totp::stored(&st.db, ctx.account_id)
        .await
        .map_err(store_err)?
        .ok_or(ApiError::MfaRequired)?;
    if !confirmed {
        return Err(ApiError::MfaRequired);
    }
    let fail_key = limits::account_digest(&st.login_key, &format!("mfa:{}", account.email));
    if limits::failures(&st.db, "account_key", &fail_key, now)
        .await
        .map_err(store_err)?
        >= MAX_FAILURES_PER_ACCOUNT
    {
        return Err(ApiError::RateLimited);
    }
    let secret = key.open(&sealed).map_err(|_| ApiError::Internal)?;
    let step = match totp::matching_step(&secret, &account.email, body.code.trim(), now) {
        Ok(s) => s,
        Err(_) => {
            limits::record(&st.db, &fail_key, "", false, now)
                .await
                .map_err(store_err)?;
            return Err(ApiError::Unauthorized);
        }
    };
    if !totp::record_step(&st.db, ctx.account_id, step)
        .await
        .map_err(store_err)?
    {
        // A code is accepted once only.
        return Err(ApiError::Unauthorized);
    }
    sessions::mark_mfa_verified(&st.db, ctx.session_id)
        .await
        .map_err(store_err)?;
    Ok(Json(
        serde_json::json!({"status": "signed_in", "shadow": shadow_banner()}),
    ))
}

/// Starts TOTP enrolment. Returns the secret for manual entry and the otpauth URI.
pub async fn totp_enrol(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let account = accounts::get(&st.db, ctx.account_id)
        .await
        .map_err(account_err)?
        .ok_or(ApiError::Unauthorized)?;
    if !account.is_privileged() {
        return Err(ApiError::Forbidden);
    }
    if account.totp_enrolled {
        // Re-enrolment needs an administrator-led reset; it is not offered here.
        return Err(ApiError::Conflict);
    }
    let key = st.totp_key.as_ref().ok_or(ApiError::Unavailable)?;
    let secret = totp::new_secret();
    let sealed = key.seal(&secret);
    totp::store_pending(&st.db, ctx.account_id, &sealed)
        .await
        .map_err(store_err)?;
    let (base32, url) = totp::enrolment_material(&secret, &account.email);
    Ok(Json(serde_json::json!({
        "status": "pending_confirmation",
        "secret_base32": base32,
        "otpauth_url": url,
        "shadow": shadow_banner(),
    })))
}

/// Confirms enrolment with a first code, then completes MFA for this session.
pub async fn totp_confirm(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<CodeRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = st.clock.now_unix();
    let account = accounts::get(&st.db, ctx.account_id)
        .await
        .map_err(account_err)?
        .ok_or(ApiError::Unauthorized)?;
    let key = st.totp_key.as_ref().ok_or(ApiError::Unavailable)?;
    let (sealed, confirmed) = totp::stored(&st.db, ctx.account_id)
        .await
        .map_err(store_err)?
        .ok_or(ApiError::Conflict)?;
    if confirmed {
        return Err(ApiError::Conflict);
    }
    let secret = key.open(&sealed).map_err(|_| ApiError::Internal)?;
    let step = totp::matching_step(&secret, &account.email, body.code.trim(), now)
        .map_err(|_| ApiError::Unauthorized)?;
    totp::confirm(&st.db, ctx.account_id)
        .await
        .map_err(store_err)?;
    totp::record_step(&st.db, ctx.account_id, step)
        .await
        .map_err(store_err)?;
    sessions::mark_mfa_verified(&st.db, ctx.session_id)
        .await
        .map_err(store_err)?;
    Ok(Json(
        serde_json::json!({"status": "enrolled", "shadow": shadow_banner()}),
    ))
}

pub async fn me(
    Extension(ctx): Extension<AuthContext>,
    Extension(st): Extension<AuthState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let rec = sessions::find_active(&st.db, &hash_token(&ctx.token), st.clock.now_unix())
        .await
        .map_err(store_err)?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(serde_json::json!({
        "account_id": ctx.account_id,
        "roles": role_names(&ctx.roles),
        "mfa_verified": ctx.mfa_verified,
        "csrf_token": rec.csrf_token,
        "shadow": shadow_banner(),
    })))
}

pub async fn logout(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
) -> Result<Response, ApiError> {
    sessions::revoke(&st.db, &hash_token(&ctx.token))
        .await
        .map_err(store_err)?;
    let mut resp = Json(serde_json::json!({"status": "signed_out", "shadow": shadow_banner()}))
        .into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie("", 0)
            .parse()
            .map_err(|_| ApiError::Internal)?,
    );
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn xff_ignored_without_trusted_proxy() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static("9.9.9.9"));
        let peer: SocketAddr = "10.0.0.5:4000".parse().unwrap();
        assert_eq!(client_address(&h, Some(peer), &[]), "10.0.0.5");
    }

    #[test]
    fn xff_used_only_from_trusted_proxy() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("1.2.3.4, 10.0.0.1"),
        );
        let peer: SocketAddr = "10.0.0.1:4000".parse().unwrap();
        assert_eq!(
            client_address(&h, Some(peer), &["10.0.0.1".to_string()]),
            "10.0.0.1"
        );
        let other: SocketAddr = "10.0.0.7:4000".parse().unwrap();
        assert_eq!(
            client_address(&h, Some(other), &["10.0.0.1".to_string()]),
            "10.0.0.7"
        );
    }

    #[test]
    fn cookie_is_hardened() {
        let c = session_cookie("t", 28800);
        assert!(c.contains("HttpOnly") && c.contains("Secure") && c.contains("SameSite=Strict"));
        assert!(c.contains("Max-Age=28800"));
    }
}
