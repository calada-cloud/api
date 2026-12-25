use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::WWW_AUTHENTICATE},
    response::{IntoResponse, Response},
};
use calada_auth::AuthError;
use calada_common::CoreError;
use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("Sign in to continue.")]
    Unauthenticated(String),

    #[error("Nothing was found here.")]
    NotFound,

    #[error("The platform does not answer. Try again later.")]
    Unavailable(String),

    #[error("Something went wrong in Calada.")]
    Internal(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unauthenticated,
    NotFound,
    Unavailable,
    Internal,
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct ErrorDetails {}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Error)]
pub struct ApiErrorResponse {
    pub code: ErrorCode,
    pub message: String,
    pub status: u16,
    pub details: ErrorDetails,
}

impl ApiError {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Unauthenticated(_) => ErrorCode::Unauthenticated,
            Self::NotFound => ErrorCode::NotFound,
            Self::Unavailable(_) => ErrorCode::Unavailable,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }
}

impl ErrorCode {
    fn status(self) -> StatusCode {
        match self {
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Unavailable(cause) => Self::Unavailable(cause),
            CoreError::Internal(cause) => Self::Internal(cause),
        }
    }
}

impl From<AuthError> for ApiError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Rejected(cause) => Self::Unauthenticated(cause),
            AuthError::Unavailable(cause) => Self::Unavailable(cause),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.code();
        let status = code.status();
        if status.is_server_error() {
            tracing::error!(error = ?self, "request failed");
        } else if let Self::Unauthenticated(cause) = &self {
            tracing::info!(cause, "sign-in refused");
        }
        let body = ApiErrorResponse {
            code,
            message: self.to_string(),
            status: status.as_u16(),
            details: ErrorDetails::default(),
        };
        let mut response = (status, Json(body)).into_response();
        if code == ErrorCode::Unauthenticated {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cause_of_a_failure_stays_in_the_logs() {
        for error in [
            CoreError::Unavailable("db.internal refused".into()),
            CoreError::Internal("db.internal refused".into()),
        ] {
            let message = ApiError::from(error).to_string();
            assert!(!message.contains("db.internal"), "{message}");
        }
    }
}
