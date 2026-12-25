use std::borrow::Cow;

use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    #[error("invalid request: {0:?}")]
    InvalidRequest(Vec<FieldProblem>),

    #[error("forbidden")]
    Forbidden,

    #[error("not found")]
    NotFound,

    /// It exists, but the caller must not know: answered as `NotFound`, audited as `Forbidden`.
    #[error("hidden from the caller")]
    Hidden,

    #[error("name taken by a {0:?}: {1}")]
    NameTaken(TakenBy, String),

    #[error("unavailable: {0}")]
    Unavailable(String),

    #[error("internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    Unauthenticated,
    Forbidden,
    NotFound,
    NameTaken,
    Internal,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TakenBy {
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct FieldProblem {
    /// JSON Pointer to the field in the request body, or the name of the parameter
    pub path: String,
    pub problem: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub fields: Option<Vec<FieldProblem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub taken_by: Option<TakenBy>,
}

impl CoreError {
    pub fn invalid(path: impl Into<String>, problem: impl Into<String>) -> Self {
        Self::InvalidRequest(vec![FieldProblem {
            path: path.into(),
            problem: problem.into(),
        }])
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidRequest(_) => ErrorCode::InvalidRequest,
            Self::Forbidden => ErrorCode::Forbidden,
            Self::NotFound | Self::Hidden => ErrorCode::NotFound,
            Self::NameTaken(..) => ErrorCode::NameTaken,
            Self::Unavailable(_) => ErrorCode::Unavailable,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }

    pub fn audited_code(&self) -> ErrorCode {
        match self {
            Self::Hidden => ErrorCode::Forbidden,
            other => other.code(),
        }
    }

    pub fn public_message(&self) -> Cow<'static, str> {
        match self {
            Self::InvalidRequest(_) => "The request is not valid.".into(),
            Self::Forbidden => "Your role does not allow this action.".into(),
            Self::NotFound | Self::Hidden => "Nothing was found here.".into(),
            Self::NameTaken(_, message) => message.clone().into(),
            Self::Unavailable(_) => "The platform does not answer. Try again later.".into(),
            Self::Internal(_) => "Something went wrong in Calada.".into(),
        }
    }

    pub fn details(&self) -> ErrorDetails {
        match self {
            Self::InvalidRequest(fields) => ErrorDetails {
                fields: Some(fields.clone()),
                ..ErrorDetails::default()
            },
            Self::NameTaken(by, _) => ErrorDetails {
                taken_by: Some(*by),
                ..ErrorDetails::default()
            },
            _ => ErrorDetails::default(),
        }
    }
}
