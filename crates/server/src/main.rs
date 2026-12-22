//! NIRAPAD API server entry point.

use std::net::SocketAddr;
use std::sync::Arc;

use nirapad_server::app::{self, AppState};
use nirapad_server::authz::Role;
use nirapad_server::clock::SystemClock;
use nirapad_server::config::Config;
use nirapad_server::db;
use nirapad_server::identity::accounts;
use nirapad_server::identity::totp::TotpKey;
use tracing_subscriber::EnvFilter;

/// Creates the first administrator from explicit environment variables, only when no account
/// exists. There is no default or demo account. The administrator must then enrol TOTP.
/// Passkey relying party from WEBAUTHN_RP_ID and WEBAUTHN_ORIGIN. Production refuses to start
/// without them; development runs with passkey routes unavailable.
fn webauthn_config(production: bool) -> Option<webauthn_rs::prelude::Webauthn> {
    let rp_id = std::env::var("WEBAUTHN_RP_ID")
        .ok()
        .filter(|v| !v.is_empty());
    let origin = std::env::var("WEBAUTHN_ORIGIN")
        .ok()
        .filter(|v| !v.is_empty());
    match (rp_id, origin) {
        (Some(id), Some(o)) => match nirapad_server::identity::passkeys::build(&id, &o) {
            Ok(w) => Some(w),
            Err(_) => {
                eprintln!("NIRAPAD: WEBAUTHN_RP_ID / WEBAUTHN_ORIGIN are invalid");
                std::process::exit(1);
            }
        },
        _ if production => {
            eprintln!("NIRAPAD: WEBAUTHN_RP_ID and WEBAUTHN_ORIGIN are required in production");
            std::process::exit(1);
        }
        _ => {
            eprintln!("NIRAPAD: passkeys disabled (WEBAUTHN_RP_ID / WEBAUTHN_ORIGIN not set)");
            None
        }
    }
}

async fn bootstrap_admin(state: &AppState) {
    let (Ok(email), Ok(pass)) = (
        std::env::var("NIRAPAD_BOOTSTRAP_EMAIL"),
        std::env::var("NIRAPAD_BOOTSTRAP_PASSWORD"),
    ) else {
        return;
    };
    match accounts::count(&state.auth.db).await {
        Ok(0) => {}
        Ok(_) => return,
        Err(_) => {
            eprintln!("NIRAPAD: cannot read accounts for bootstrap");
            std::process::exit(1);
        }
    }
    match accounts::create(&state.auth.db, &email, &pass, &[Role::Admin]).await {
        Ok(_) => tracing::info!("bootstrap administrator created"),
        Err(e) => {
            eprintln!("NIRAPAD: bootstrap administrator refused: {e}");
            std::process::exit(1);
        }
    }
}

fn totp_key(environment_is_production: bool) -> Option<TotpKey> {
    match std::env::var("TOTP_ENCRYPTION_KEY") {
        Ok(k) => match TotpKey::from_base64(&k) {
            Ok(key) => Some(key),
            Err(e) => {
                eprintln!("NIRAPAD: TOTP_ENCRYPTION_KEY is invalid: {e}");
                std::process::exit(1);
            }
        },
        Err(_) if environment_is_production => {
            eprintln!("NIRAPAD: TOTP_ENCRYPTION_KEY is required in production");
            std::process::exit(1);
        }
        Err(_) => {
            tracing::warn!("TOTP_ENCRYPTION_KEY is not set: MFA enrolment is unavailable");
            None
        }
    }
}

/// `LOGIN_LIMIT_KEY` keys the stored account digests of sign-in attempts (defect L9). It is
/// required in production because a changing key resets the per-account window.
fn login_limit_key(environment_is_production: bool) -> Option<Vec<u8>> {
    match std::env::var("LOGIN_LIMIT_KEY") {
        Ok(k) if k.len() >= nirapad_server::identity::limits::MIN_KEY_BYTES => Some(k.into_bytes()),
        Ok(_) => {
            eprintln!(
                "NIRAPAD: LOGIN_LIMIT_KEY must be at least {} bytes",
                nirapad_server::identity::limits::MIN_KEY_BYTES
            );
            std::process::exit(1);
        }
        Err(_) if environment_is_production => {
            eprintln!("NIRAPAD: LOGIN_LIMIT_KEY is required in production");
            std::process::exit(1);
        }
        Err(_) => {
            tracing::warn!("LOGIN_LIMIT_KEY is not set: sign-in limits use a per-process key");
            None
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("NIRAPAD: configuration error: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(env = ?cfg.environment, listen = %cfg.listen_addr, "nirapad-server starting (Phase 0 shadow)");

    let pool = match db::pool(&cfg.database_url, 16) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("NIRAPAD: database configuration error: {e}");
            std::process::exit(1);
        }
    };
    let key = totp_key(cfg.environment.is_production());
    let mut state = AppState::with_options(
        pool,
        Arc::new(SystemClock),
        cfg.session_ttl_secs,
        cfg.trusted_proxies.clone(),
        key,
    );
    if let Some(k) = login_limit_key(cfg.environment.is_production()) {
        state.auth = state.auth.clone().with_login_key(k);
    }
    if let Some(w) = webauthn_config(cfg.environment.is_production()) {
        state.auth = state.auth.clone().with_webauthn(w);
    }
    bootstrap_admin(&state).await;

    let addr: SocketAddr = cfg.listen_addr.parse().unwrap_or_else(|e| {
        eprintln!("NIRAPAD: invalid LISTEN_ADDR: {e}");
        std::process::exit(1);
    });
    let router = app::build_router_with_state(state);
    tracing::info!("listening on {}", addr);
    axum::Server::bind(&addr)
        .serve(router.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap_or_else(|e| {
            eprintln!("NIRAPAD: server error: {e}");
            std::process::exit(1);
        });
}
