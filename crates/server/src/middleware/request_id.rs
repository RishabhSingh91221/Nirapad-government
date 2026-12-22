//! Correlation id per request, echoed in response.

use axum::{
    http::{header::HeaderName, HeaderValue, Request},
    middleware::Next,
    response::Response,
};
use nirapad_audit_core::new_correlation_id;

pub const REQUEST_ID_HEADER: &str = "x-request-id";

pub async fn inject_request_id<B>(mut req: Request<B>, next: Next<B>) -> Response
where
    B: Send + 'static,
{
    let id = req
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(new_correlation_id);

    req.extensions_mut().insert(RequestId(id.clone()));

    let mut res = next.run(req).await;
    if let Ok(val) = HeaderValue::from_str(&id) {
        res.headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), val);
    }
    res
}

#[derive(Debug, Clone)]
pub struct RequestId(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_id_type() {
        let id = RequestId("abc".into());
        assert_eq!(id.0, "abc");
    }
}
