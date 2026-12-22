//! Passkey registration, listing, revocation and action-bound step-up (PEHCHAAN-KAVACH §4.6).

use axum::{extract::Path, Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use webauthn_rs::prelude::{
    CredentialID, PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Uuid, Webauthn,
};

use crate::authz::enforce::AuthContext;
use crate::authz::policy::{RoutePolicy, StepUp};
use crate::error::ApiError;
use crate::http::auth::AuthState;
use crate::identity::accounts;
use crate::identity::passkeys::{self, PasskeyError};
use crate::identity::sessions;

fn webauthn(st: &AuthState) -> Result<&Webauthn, ApiError> {
    st.webauthn.as_deref().ok_or(ApiError::Unavailable)
}

fn map_err(e: PasskeyError) -> ApiError {
    match e {
        PasskeyError::Db => ApiError::Unavailable,
        PasskeyError::Invalid => ApiError::BadRequest(String::new()),
        PasskeyError::NotFound => ApiError::NotFound,
        PasskeyError::Limit => ApiError::Conflict,
    }
}

#[derive(Deserialize)]
pub struct RegisterFinish {
    pub ceremony: String,
    pub credential: RegisterPublicKeyCredential,
}

#[derive(Deserialize)]
pub struct StepUpStart {
    /// Route the step-up is for, as "METHOD /path/template". Checked against the policy table.
    pub action: String,
}

#[derive(Deserialize)]
pub struct StepUpFinish {
    pub ceremony: String,
    pub credential: PublicKeyCredential,
}

pub async fn register_start(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
) -> Result<Json<Value>, ApiError> {
    let w = webauthn(&st)?;
    let now = st.clock.now_unix();
    let account = accounts::get(&st.db, ctx.account_id)
        .await
        .map_err(|_| ApiError::Unavailable)?
        .ok_or(ApiError::Unauthorized)?;
    let existing: Vec<CredentialID> = passkeys::load_active(&st.db, ctx.account_id)
        .await
        .map_err(map_err)?
        .into_iter()
        .map(|(_, pk)| pk.cred_id().clone())
        .collect();
    let exclude = if existing.is_empty() {
        None
    } else {
        Some(existing)
    };
    let (options, reg) = w
        .start_passkey_registration(
            Uuid::from_u128(ctx.account_id as u128),
            &account.email,
            &account.email,
            exclude,
        )
        .map_err(|_| ApiError::Internal)?;
    let state = serde_json::to_value(&reg).map_err(|_| ApiError::Internal)?;
    let handle = passkeys::save_ceremony(&st.db, ctx.account_id, "register", None, state, now)
        .await
        .map_err(map_err)?;
    Ok(Json(json!({ "ceremony": handle, "options": options })))
}

pub async fn register_finish(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<RegisterFinish>,
) -> Result<Json<Value>, ApiError> {
    let w = webauthn(&st)?;
    let now = st.clock.now_unix();
    let c = passkeys::take_ceremony(&st.db, &body.ceremony, "register", now)
        .await
        .map_err(map_err)?;
    if c.account_id != ctx.account_id {
        return Err(ApiError::Forbidden);
    }
    let reg: PasskeyRegistration =
        serde_json::from_value(c.state).map_err(|_| ApiError::BadRequest(String::new()))?;
    let passkey = w
        .finish_passkey_registration(&body.credential, &reg)
        .map_err(|_| ApiError::BadRequest(String::new()))?;
    passkeys::store(&st.db, ctx.account_id, &passkey, now)
        .await
        .map_err(map_err)?;
    Ok(Json(json!({ "status": "registered" })))
}

pub async fn list(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
) -> Result<Json<Value>, ApiError> {
    let rows = passkeys::list(&st.db, ctx.account_id)
        .await
        .map_err(map_err)?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "credential_id": p.credential_id,
                "created_at": p.created_at,
                "last_used_at": p.last_used_at,
            })
        })
        .collect();
    Ok(Json(json!({ "passkeys": items })))
}

pub async fn revoke(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let now = st.clock.now_unix();
    passkeys::revoke(&st.db, ctx.account_id, id, now)
        .await
        .map_err(map_err)?;
    Ok(Json(json!({ "status": "revoked" })))
}

pub async fn step_up_start(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<StepUpStart>,
) -> Result<Json<Value>, ApiError> {
    let w = webauthn(&st)?;
    let now = st.clock.now_unix();
    let (method, path) = body
        .action
        .split_once(' ')
        .ok_or(ApiError::BadRequest(String::new()))?;
    let entry = RoutePolicy::find(method, path).ok_or(ApiError::BadRequest(String::new()))?;
    if entry.step_up != StepUp::Required {
        return Err(ApiError::BadRequest(String::new()));
    }
    // The bound action is taken from the policy entry, never from the client's spelling.
    let action = format!("{} {}", entry.method, entry.path);
    let keys = passkeys::load_active(&st.db, ctx.account_id)
        .await
        .map_err(map_err)?;
    if keys.is_empty() {
        return Err(ApiError::Conflict);
    }
    let creds: Vec<_> = keys.into_iter().map(|(_, pk)| pk).collect();
    let (options, auth) = w
        .start_passkey_authentication(&creds)
        .map_err(|_| ApiError::Internal)?;
    let state = serde_json::to_value(&auth).map_err(|_| ApiError::Internal)?;
    let handle =
        passkeys::save_ceremony(&st.db, ctx.account_id, "stepup", Some(&action), state, now)
            .await
            .map_err(map_err)?;
    Ok(Json(json!({
        "ceremony": handle,
        "action": action,
        "options": options,
        "window_secs": crate::authz::STEP_UP_WINDOW_SECS,
    })))
}

pub async fn step_up_finish(
    Extension(st): Extension<AuthState>,
    Extension(ctx): Extension<AuthContext>,
    Json(body): Json<StepUpFinish>,
) -> Result<Json<Value>, ApiError> {
    let w = webauthn(&st)?;
    let now = st.clock.now_unix();
    let c = passkeys::take_ceremony(&st.db, &body.ceremony, "stepup", now)
        .await
        .map_err(map_err)?;
    if c.account_id != ctx.account_id {
        return Err(ApiError::Forbidden);
    }
    let action = c.action.ok_or(ApiError::Internal)?;
    let auth: PasskeyAuthentication =
        serde_json::from_value(c.state).map_err(|_| ApiError::Internal)?;
    let result = w
        .finish_passkey_authentication(&body.credential, &auth)
        .map_err(|_| ApiError::Forbidden)?;

    let mut matched = false;
    for (id, mut pk) in passkeys::load_active(&st.db, ctx.account_id)
        .await
        .map_err(map_err)?
    {
        if pk.update_credential(&result).is_some() {
            passkeys::record_use(&st.db, id, &pk, now)
                .await
                .map_err(map_err)?;
            matched = true;
            break;
        }
    }
    if !matched {
        return Err(ApiError::Forbidden);
    }

    sessions::mark_step_up(&st.db, ctx.session_id, now, &action)
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok(Json(json!({ "status": "stepped_up", "action": action })))
}
