pub mod ports;
pub mod reading;

use calada_common::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{
    creation::ProjectRef,
    identifier::Identifier,
    person::Person,
    service::access::Beneficiary,
    team::{Organization, Team},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    ProjectCreate,
    ServiceCreate,
    ServiceUpdate,
    ServiceDelete,
    ServiceRestore,
    ServiceRecover,
    AccessGrant,
    AccessRevoke,
    QuotaUpdate,
    RuleUpdate,
    OrganizationQuotaUpdate,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectCreate => "project.create",
            Self::ServiceCreate => "service.create",
            Self::ServiceUpdate => "service.update",
            Self::ServiceDelete => "service.delete",
            Self::ServiceRestore => "service.restore",
            Self::ServiceRecover => "service.recover",
            Self::AccessGrant => "access.grant",
            Self::AccessRevoke => "access.revoke",
            Self::QuotaUpdate => "quota.update",
            Self::RuleUpdate => "rule.update",
            Self::OrganizationQuotaUpdate => "organization_quota.update",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    Allowed,
    Refused(CoreError),
    Failed(CoreError),
}

impl AuditOutcome {
    pub fn of<T>(result: &Result<T, CoreError>) -> Self {
        match result {
            Ok(_) => Self::Allowed,
            Err(error @ (CoreError::Unavailable(_) | CoreError::Internal(_))) => {
                Self::Failed(error.clone())
            }
            Err(error) => Self::Refused(error.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

impl Change {
    pub fn between(path: &str, before: Value, after: Value) -> Self {
        Self {
            path: path.to_owned(),
            before,
            after,
        }
    }

    pub fn set(path: &str, after: impl Into<Value>) -> Self {
        Self {
            path: path.to_owned(),
            before: Value::Null,
            after: after.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditedBeneficiary<'a> {
    pub beneficiary: &'a Beneficiary,
    /// The name to display
    pub name: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<'a> {
    pub id: Uuid,
    pub actor: &'a Person,
    pub action: AuditAction,
    pub outcome: AuditOutcome,
    pub organization: &'a Organization,
    pub team: Option<&'a Team>,
    /// `None` when the change is about a team
    pub project: Option<&'a ProjectRef>,
    pub database: Option<&'a Identifier>,
    pub beneficiary: Option<AuditedBeneficiary<'a>>,
    pub changes: &'a [Change],
}
