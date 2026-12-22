//! API error type. Internal detail is never returned to clients.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("not found")]
    NotFound,
    #[error("conflict")]
    Conflict,
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("rate limited")]
    RateLimited,
    #[error("unprocessable: {0}")]
    Unprocessable(String),
    #[error("internal")]
    Internal,
    #[error("service unavailable")]
    Unavailable,
    #[error("multi-factor authentication required")]
    MfaRequired,
    #[error("fresh verification required")]
    StepUpRequired,
    /// The two-person rule refused the action: the approver is the account that created it.
    #[error("two-person rule")]
    TwoPersonRequired,
    /// An engaged kill switch stop covers the target (global, component, dataset or unit).
    #[error("kill switch engaged")]
    Stopped,
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

impl ApiError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::BadRequest(_) => "bad_request",
            Self::RateLimited => "rate_limited",
            Self::Unprocessable(_) => "unprocessable",
            Self::Internal => "internal",
            Self::Unavailable => "unavailable",
            Self::MfaRequired => "mfa_required",
            Self::StepUpRequired => "step_up_required",
            Self::TwoPersonRequired => "two_person_required",
            Self::Stopped => "kill_switch_engaged",
        }
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::MfaRequired | Self::StepUpRequired | Self::TwoPersonRequired | Self::Stopped => {
                StatusCode::FORBIDDEN
            }
        }
    }

    fn public_detail(&self) -> Option<String> {
        match self {
            Self::BadRequest(d) | Self::Unprocessable(d) => Some(d.clone()),
            _ => None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let body = ErrorBody {
            code: self.code(),
            detail: self.public_detail(),
        };
        (status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_never_leaks_detail() {
        let e = ApiError::Internal;
        assert!(e.public_detail().is_none());
        assert_eq!(e.code(), "internal");
        assert_eq!(e.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn bad_request_exposes_detail() {
        let e = ApiError::BadRequest("missing field".into());
        assert_eq!(e.public_detail().as_deref(), Some("missing field"));
    }
}
