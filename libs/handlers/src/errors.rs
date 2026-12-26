use axum::{
    Json,
    extract::rejection::PathRejection,
    http::{HeaderValue, StatusCode, header::WWW_AUTHENTICATE},
    response::{IntoResponse, Response},
};
use calada_auth::AuthError;
use calada_common::{CoreError, ErrorCode, ErrorDetails};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug)]
pub enum ApiError {
    Unauthenticated(String),
    Core(CoreError),
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Error)]
pub struct ApiErrorResponse {
    pub code: ErrorCode,
    pub message: String,
    pub status: u16,
    pub details: ErrorDetails,
}

fn status_of(code: ErrorCode) -> StatusCode {
    match code {
        ErrorCode::InvalidRequest => StatusCode::BAD_REQUEST,
        ErrorCode::Unauthenticated => StatusCode::UNAUTHORIZED,
        ErrorCode::Forbidden => StatusCode::FORBIDDEN,
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::NameTaken
        | ErrorCode::QuotaExceeded
        | ErrorCode::MaximumExceeded
        | ErrorCode::StorageShrink
        | ErrorCode::BackupMissing
        | ErrorCode::LimitBelowUsage
        | ErrorCode::CapacityExceeded
        | ErrorCode::LastOwner
        | ErrorCode::NotEmpty => StatusCode::CONFLICT,
        ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        ErrorCode::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

/// A path that is not well formed leads nowhere.
impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        Self::Core(CoreError::NotFound)
    }
}

impl From<AuthError> for ApiError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::Rejected(cause) => Self::Unauthenticated(cause),
            AuthError::Unavailable(cause) => Self::Core(CoreError::Unavailable(cause)),
        }
    }
}

impl From<&ApiError> for ApiErrorResponse {
    fn from(error: &ApiError) -> Self {
        let (code, message, details) = match error {
            ApiError::Unauthenticated(_) => (
                ErrorCode::Unauthenticated,
                "Sign in to continue.".into(),
                ErrorDetails::default(),
            ),
            ApiError::Core(error) => (error.code(), error.public_message(), error.details()),
        };
        Self {
            code,
            message: message.into_owned(),
            status: status_of(code).as_u16(),
            details,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorResponse::from(&self);
        let status = status_of(body.code);
        match &self {
            Self::Unauthenticated(cause) => tracing::info!(cause, "sign-in refused"),
            Self::Core(cause) if status.is_server_error() => {
                tracing::error!(%cause, "request failed");
            }
            Self::Core(_) => {}
        }
        let mut response = (status, Json(body)).into_response();
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

pub async fn not_found() -> ApiError {
    ApiError::Core(CoreError::NotFound)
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
            let body = ApiErrorResponse::from(&ApiError::from(error));
            assert!(!body.message.contains("db.internal"), "{body:?}");
        }
    }

    #[test]
    fn a_hidden_resource_answers_exactly_like_a_missing_one() {
        let [hidden, missing] = [CoreError::Hidden, CoreError::NotFound]
            .map(|error| ApiErrorResponse::from(&ApiError::from(error)));
        assert_eq!(format!("{hidden:?}"), format!("{missing:?}"));
    }
}
