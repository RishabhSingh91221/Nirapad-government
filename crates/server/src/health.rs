//! Liveness and readiness probes.

use axum::{http::StatusCode, Json};
use serde::Serialize;

#[derive(Serialize)]
pub struct HealthBody {
    pub status: &'static str,
    pub mode: &'static str,
}

pub async fn live() -> (StatusCode, Json<HealthBody>) {
    (
        StatusCode::OK,
        Json(HealthBody {
            status: "ok",
            mode: "phase0-shadow",
        }),
    )
}

/// Readiness checks database connectivity when a pool is configured.
/// In Stage 1 without a live pool, reports ready only if DATABASE_URL is set.
pub async fn ready() -> (StatusCode, Json<HealthBody>) {
    let database_ok = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.is_empty() => {
            match tokio_postgres::connect(&url, tokio_postgres::NoTls).await {
                Ok((client, connection)) => {
                    let connection = tokio::spawn(async move {
                        let _ = connection.await;
                    });
                    let ping = client.query_one("SELECT 1", &[]).await;
                    connection.abort();
                    ping.is_ok()
                }
                Err(_) => false,
            }
        }
        _ => false,
    };

    if database_ok {
        (
            StatusCode::OK,
            Json(HealthBody {
                status: "ready",
                mode: "phase0-shadow",
            }),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthBody {
                status: "not_ready",
                mode: "phase0-shadow",
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn live_always_ok() {
        let (status, body) = live().await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.0.status, "ok");
        assert_eq!(body.0.mode, "phase0-shadow");
    }
}
