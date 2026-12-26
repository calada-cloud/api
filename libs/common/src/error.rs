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

    #[error("{message}")]
    QuotaExceeded {
        message: String,
        shortage: Box<QuotaShortage>,
    },

    #[error("{message}")]
    MaximumExceeded {
        message: String,
        maximum: OneResource,
        requested: OneResource,
    },

    #[error("{message}")]
    LimitBelowUsage {
        message: String,
        used: Box<ResourcesTotal>,
    },

    #[error("{message}")]
    CapacityExceeded {
        message: String,
        shortage: Box<CapacityShortage>,
    },

    #[error("storage cannot shrink")]
    StorageShrink,

    #[error("a team always has an owner")]
    LastOwner,

    #[error("{0}")]
    NotEmpty(String),

    #[error("{0}")]
    BackupMissing(String),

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
    QuotaExceeded,
    MaximumExceeded,
    StorageShrink,
    BackupMissing,
    LimitBelowUsage,
    CapacityExceeded,
    LastOwner,
    NotEmpty,
    Internal,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TakenBy {
    Project,
    Service,
    DeletedService,
    Team,
    Organization,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub quota: Option<QuotaShortage>,
    /// The most a service can use, all copies included
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub maximum: Option<OneResource>,
    /// What the service would use, all copies included
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub requested: Option<OneResource>,
    /// What the team uses, or what the teams of the organization received
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub used: Option<ResourcesTotal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub capacity: Option<CapacityShortage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct CapacityShortage {
    /// What the organization has not given to any team yet, or the platform to any organization
    pub available: ResourcesTotal,
    pub requested: ResourcesTotal,
    pub missing: ResourcesTotal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct QuotaShortage {
    pub limit: ResourcesTotal,
    pub used: ResourcesTotal,
    pub requested: ResourcesTotal,
    pub missing: ResourcesTotal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ResourcesTotal {
    pub cpu: String,
    pub memory: String,
    pub storage: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OneResource {
    Cpu(String),
    Memory(String),
    Storage(String),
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
            Self::QuotaExceeded { .. } => ErrorCode::QuotaExceeded,
            Self::MaximumExceeded { .. } => ErrorCode::MaximumExceeded,
            Self::StorageShrink => ErrorCode::StorageShrink,
            Self::BackupMissing(_) => ErrorCode::BackupMissing,
            Self::LimitBelowUsage { .. } => ErrorCode::LimitBelowUsage,
            Self::CapacityExceeded { .. } => ErrorCode::CapacityExceeded,
            Self::LastOwner => ErrorCode::LastOwner,
            Self::NotEmpty(_) => ErrorCode::NotEmpty,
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
            Self::NameTaken(_, message)
            | Self::QuotaExceeded { message, .. }
            | Self::MaximumExceeded { message, .. }
            | Self::LimitBelowUsage { message, .. }
            | Self::CapacityExceeded { message, .. }
            | Self::NotEmpty(message)
            | Self::BackupMissing(message) => message.clone().into(),
            Self::StorageShrink => "Storage can grow but never shrink.".into(),
            Self::LastOwner => "A team always has an owner.".into(),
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
            Self::QuotaExceeded { shortage, .. } => ErrorDetails {
                quota: Some(shortage.as_ref().clone()),
                ..ErrorDetails::default()
            },
            Self::MaximumExceeded {
                maximum, requested, ..
            } => ErrorDetails {
                maximum: Some(maximum.clone()),
                requested: Some(requested.clone()),
                ..ErrorDetails::default()
            },
            Self::LimitBelowUsage { used, .. } => ErrorDetails {
                used: Some(used.as_ref().clone()),
                ..ErrorDetails::default()
            },
            Self::CapacityExceeded { shortage, .. } => ErrorDetails {
                capacity: Some(shortage.as_ref().clone()),
                ..ErrorDetails::default()
            },
            _ => ErrorDetails::default(),
        }
    }
}
