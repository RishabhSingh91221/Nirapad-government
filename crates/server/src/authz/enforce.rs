//! Central enforcement gate. Default deny: a route with no policy entry is refused.
//! A non-public route needs a live session (checked in PostgreSQL), a listed role, a CSRF
//! token for cookie-authenticated writes, MFA for privileged roles, and a fresh step-up
//! where the policy requires one. Role checks are strict: Admin is not a wildcard (§3.3).

use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request},
    middleware::Next,
    response::IntoResponse,
    response::Response,
};
use subtle::ConstantTimeEq;

use crate::authz::policy::{PolicyEntry, RoutePolicy, StepUp};
use crate::authz::rbac::Role;
use crate::error::ApiError;
use crate::http::auth::{AuthState, SESSION_COOKIE};
use crate::identity::{hash_token, sessions};

pub const CSRF_HEADER: &str = "x-csrf-token";
pub const STEP_UP_WINDOW_SECS: i64 = 300;

fn step_up_is_fresh(step_up_at: Option<i64>, now: i64) -> bool {
    step_up_at.is_some_and(|at| at <= now && now.saturating_sub(at) <= STEP_UP_WINDOW_SECS)
}

/// Routes a session that has not yet completed MFA may reach. Nothing else.
const PENDING_MFA_ROUTES: &[(&str, &str)] = &[
    ("POST", "/v1/auth/mfa"),
    ("POST", "/v1/auth/totp/enrol"),
    ("POST", "/v1/auth/totp/confirm"),
    ("GET", "/v1/auth/me"),
    ("POST", "/v1/auth/logout"),
];

/// Identity of the caller, set by the gate. Handlers must use this and never an identifier
/// supplied in the request body.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub account_id: i64,
    pub session_id: i64,
    pub roles: Vec<Role>,
    pub mfa_verified: bool,
    pub token: String,
    /// True when administrator access comes from an approved break-glass grant (D10).
    pub elevated: bool,
}

#[derive(Debug, PartialEq)]
enum Credential {
    Bearer(String),
    Cookie(String),
}

fn credential(headers: &HeaderMap) -> Option<Credential> {
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        let v = v.to_str().ok()?;
        let token = v.strip_prefix("Bearer ")?.trim();
        return (!token.is_empty()).then(|| Credential::Bearer(token.to_string()));
    }
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    let prefix = format!("{SESSION_COOKIE}=");
    raw.split(';').map(str::trim).find_map(|kv| {
        kv.strip_prefix(prefix.as_str())
            .filter(|t| !t.is_empty())
            .map(|t| Credential::Cookie(t.to_string()))
    })
}

fn pending_allowed(entry: &PolicyEntry) -> bool {
    PENDING_MFA_ROUTES
        .iter()
        .any(|(m, p)| *m == entry.method && *p == entry.path)
}

/// The authorization gate. A refusal never reaches a route, so the route counter would miss it;
/// every refusal is counted here instead, under the policy's route template (or "unmatched").
pub async fn enforce(req: Request<Body>, next: Next<Body>) -> Result<Response, ApiError> {
    let method = req.method().to_string();
    let route = RoutePolicy::find(&method, req.uri().path())
        .map_or_else(|| "unmatched".to_string(), |entry| entry.path.to_string());
    match gate(req, next).await {
        Ok(response) => Ok(response),
        Err(refusal) => {
            let response = refusal.into_response();
            crate::metrics::record_refusal(&method, &route, response.status().as_u16());
            Ok(response)
        }
    }
}

async fn gate(req: Request<Body>, next: Next<Body>) -> Result<Response, ApiError> {
    let mut req = req;
    let method = req.method().clone();
    let path = req.uri().path().to_string();

    let entry = RoutePolicy::find(method.as_str(), &path).ok_or(ApiError::Forbidden)?;
    if entry.public {
        return Ok(next.run(req).await);
    }

    let st = req
        .extensions()
        .get::<AuthState>()
        .cloned()
        .ok_or(ApiError::Internal)?;
    let (token, from_cookie) = match credential(req.headers()).ok_or(ApiError::Unauthorized)? {
        Credential::Bearer(t) => (t, false),
        Credential::Cookie(t) => (t, true),
    };

    let now = st.clock.now_unix();
    let rec = sessions::find_active(&st.db, &hash_token(&token), now)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .ok_or(ApiError::Unauthorized)?;

    // Break-glass (spec D10): a super-administrator holds Admin only while an approved grant is
    // active. The grant is per account and time-limited, and its uses are recorded below.
    let mut roles = rec.roles.clone();
    let mut grant: Option<i64> = None;
    if roles.contains(&Role::SuperAdmin) {
        grant = crate::breakglass::active_grant(&st.db, rec.account_id, now)
            .await
            .map_err(|_| ApiError::Unavailable)?;
        if grant.is_some() {
            roles.push(Role::Admin);
        }
    }
    let elevated = grant.is_some() && !rec.roles.contains(&Role::Admin);
    if !entry.roles.iter().any(|r| roles.contains(r)) {
        return Err(ApiError::Forbidden);
    }

    if !rec.mfa_verified && !pending_allowed(entry) {
        return Err(ApiError::MfaRequired);
    }

    let mutating = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if from_cookie && mutating {
        let presented = req
            .headers()
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let ok: bool = presented.as_bytes().ct_eq(rec.csrf_token.as_bytes()).into();
        if !ok {
            return Err(ApiError::Forbidden);
        }
    }

    if entry.step_up == StepUp::Required {
        // A step-up counts only for its route, inside the window, and is consumed atomically.
        let expected = format!("{} {}", entry.method, entry.path);
        let Some(step_up_at) = rec.step_up_at else {
            return Err(ApiError::StepUpRequired);
        };
        if !step_up_is_fresh(Some(step_up_at), now) {
            return Err(ApiError::StepUpRequired);
        }
        if rec.step_up_action.as_deref() != Some(expected.as_str()) {
            return Err(ApiError::StepUpRequired);
        }
        let consumed = sessions::consume_step_up(
            &st.db,
            rec.id,
            step_up_at,
            &expected,
            now,
            STEP_UP_WINDOW_SECS,
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
        if !consumed {
            return Err(ApiError::StepUpRequired);
        }
    }

    if elevated {
        if let Some(g) = grant {
            crate::breakglass::record_use(&st.db, g, rec.account_id, method.as_str(), &path, now)
                .await
                .map_err(|_| ApiError::Unavailable)?;
        }
    }
    req.extensions_mut().insert(AuthContext {
        account_id: rec.account_id,
        session_id: rec.id,
        roles,
        mfa_verified: rec.mfa_verified,
        token,
        elevated,
    });
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn step_up_freshness_is_non_future_and_bounded_to_five_minutes() {
        assert!(step_up_is_fresh(Some(1_000), 1_000));
        assert!(step_up_is_fresh(Some(1_000), 1_000 + STEP_UP_WINDOW_SECS));
        assert!(!step_up_is_fresh(Some(999), 1_000 + STEP_UP_WINDOW_SECS));
        assert!(!step_up_is_fresh(Some(1_001), 1_000));
        assert!(!step_up_is_fresh(None, 1_000));
    }

    #[test]
    fn bearer_parsed() {
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc"),
        );
        assert_eq!(credential(&h), Some(Credential::Bearer("abc".into())));
    }

    #[test]
    fn non_bearer_authorization_refused() {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic xyz"));
        assert_eq!(credential(&h), None);
    }

    #[test]
    fn cookie_parsed_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; nirapad_session=tok123; other=1"),
        );
        assert_eq!(credential(&h), Some(Credential::Cookie("tok123".into())));
    }

    #[test]
    fn pending_session_reaches_only_mfa_routes() {
        let mfa = RoutePolicy::find("POST", "/v1/auth/mfa").unwrap();
        let alerts = RoutePolicy::find("POST", "/v1/alerts").unwrap();
        assert!(pending_allowed(mfa));
        assert!(!pending_allowed(alerts));
    }

    #[test]
    fn no_credentials_means_none() {
        assert_eq!(credential(&HeaderMap::new()), None);
    }
}
