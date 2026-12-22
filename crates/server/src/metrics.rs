//! Prometheus text exposition (spec G42).
//!
//! Request counts are kept in memory for this process, labelled by method, route template and
//! status. The queue figures are read from PostgreSQL when Prometheus scrapes.
//!
//! Access decision: `GET /metrics` needs an authenticated session with the Admin or Auditor role.
//! Phase 0 has no separate internal listener (see docs/BUILD-LOG.md, reply 6 item 4), so the
//! endpoint is never served to an anonymous caller. Responses refused by the authorization gate are
//! counted too, under the route template they were refused for (`record_refusal`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Mutex;

use axum::{
    extract::MatchedPath,
    http::{header, Request},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::db::Db;
use crate::error::ApiError;
use crate::http::auth::AuthState;

type Key = (String, String, u16);

static REQUESTS: Mutex<BTreeMap<Key, u64>> = Mutex::new(BTreeMap::new());

/// Counts each response that reached a route, by method, route template and status. Attach with
/// `route_layer`, so the matched route template is known.
pub async fn track<B>(req: Request<B>, next: Next<B>) -> Response {
    let method = req.method().to_string();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_string(), |m| m.as_str().to_string());
    let response = next.run(req).await;
    let status = response.status().as_u16();
    if let Ok(mut counts) = REQUESTS.lock() {
        *counts.entry((method, route, status)).or_insert(0) += 1;
    }
    response
}

/// Counts a response refused by the authorization gate, under the route template it was refused for.
pub fn record_refusal(method: &str, route: &str, status: u16) {
    if let Ok(mut counts) = REQUESTS.lock() {
        *counts
            .entry((method.to_string(), route.to_string(), status))
            .or_insert(0) += 1;
    }
}

/// Escapes a label value: backslash, double quote and newline.
fn label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Queue depth and dead letters from the outbox, and shadow notifications recorded.
async fn queue_counts(db: &Db) -> Result<(i64, i64, i64, i64, i64), ApiError> {
    let c = db.get().await.map_err(|_| ApiError::Unavailable)?;
    let row = c
        .query_one(
            "SELECT count(*) FILTER (WHERE completed_at IS NULL AND dead_lettered_at IS NULL),
                    count(*) FILTER (WHERE dead_lettered_at IS NOT NULL),
                    count(*) FILTER (WHERE topic = 'notification.shadow'),
                    COALESCE(EXTRACT(EPOCH FROM (now() - COALESCE(min(created_at) FILTER (WHERE completed_at IS NULL AND dead_lettered_at IS NULL), now())))::bigint, 0)
               FROM outbox_events",
            &[],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    let login_failures = c
        .query_one(
            "SELECT count(*) FROM login_attempts
             WHERE success = false AND attempted_at > now() - interval '15 minutes'",
            &[],
        )
        .await
        .map_err(|_| ApiError::Unavailable)?;
    Ok((row.get(0), row.get(1), row.get(2), row.get(3), login_failures.get(0)))
}

/// Renders the exposition text. Pure over its inputs, so the format can be tested directly.
pub fn render(
    requests: &BTreeMap<Key, u64>,
    pending: i64,
    dead: i64,
    shadow_notifications: i64,
    oldest_pending_age_seconds: i64,
    login_failures_15m: i64,
) -> String {
    let mut out = String::new();
    out.push_str(
        "# HELP nirapad_http_requests_total Responses by method, route template and status.\n",
    );
    out.push_str("# TYPE nirapad_http_requests_total counter\n");
    for ((method, route, status), n) in requests {
        // Writing to a String cannot fail; the result is ignored on purpose.
        let _ = writeln!(
            out,
            "nirapad_http_requests_total{{method=\"{}\",route=\"{}\",status=\"{status}\"}} {n}",
            label(method),
            label(route)
        );
    }
    out.push_str("# HELP nirapad_outbox_pending Outbox events waiting to be handled.\n");
    out.push_str("# TYPE nirapad_outbox_pending gauge\n");
    let _ = writeln!(out, "nirapad_outbox_pending {pending}");
    out.push_str("# HELP nirapad_outbox_dead_letters Outbox events that failed too often.\n");
    out.push_str("# TYPE nirapad_outbox_dead_letters gauge\n");
    let _ = writeln!(out, "nirapad_outbox_dead_letters {dead}");
    out.push_str("# HELP nirapad_shadow_notifications_recorded Notifications recorded to the shadow topic.\n");
    out.push_str("# TYPE nirapad_shadow_notifications_recorded gauge\n");
    let _ = writeln!(
        out,
        "nirapad_shadow_notifications_recorded {shadow_notifications}"
    );
    out.push_str("# HELP nirapad_outbox_oldest_age_seconds Age of the oldest pending outbox event.\n");
    out.push_str("# TYPE nirapad_outbox_oldest_age_seconds gauge\n");
    let _ = writeln!(
        out,
        "nirapad_outbox_oldest_age_seconds {oldest_pending_age_seconds}"
    );
    out.push_str("# HELP nirapad_login_failures_total Failed login attempts in the last 15 minutes.\n");
    out.push_str("# TYPE nirapad_login_failures_total gauge\n");
    let _ = writeln!(out, "nirapad_login_failures_total {login_failures_15m}");
    out
}

/// GET /metrics
pub async fn scrape(
    axum::Extension(auth): axum::Extension<AuthState>,
) -> Result<Response, ApiError> {
    let (pending, dead, shadow, oldest_age, login_failures) = queue_counts(&auth.db).await?;
    let snapshot = REQUESTS.lock().map_err(|_| ApiError::Unavailable)?.clone();
    let body = render(
        &snapshot,
        pending,
        dead,
        shadow,
        oldest_age,
        login_failures,
    );
    Ok((
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposition_lists_each_series_with_its_labels() {
        let mut requests = BTreeMap::new();
        requests.insert(("GET".to_string(), "/metrics".to_string(), 200), 3);
        requests.insert(("POST".to_string(), "/v1/x/:id".to_string(), 403), 1);
        let text = render(&requests, 2, 0, 5, 900, 7);
        assert!(text.contains(
            "nirapad_http_requests_total{method=\"GET\",route=\"/metrics\",status=\"200\"} 3"
        ));
        assert!(text.contains("nirapad_outbox_pending 2"));
        assert!(text.contains("nirapad_shadow_notifications_recorded 5"));
        assert!(text.contains("# TYPE nirapad_outbox_pending gauge"));
    }

    #[test]
    fn label_values_are_escaped() {
        assert_eq!(label("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}
