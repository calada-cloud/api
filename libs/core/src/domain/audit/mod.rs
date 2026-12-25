pub mod ports;

use calada_common::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{creation::ProjectRef, identifier::Identifier, person::Person, team::Team};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    ProjectCreate,
    ServiceCreate,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectCreate => "project.create",
            Self::ServiceCreate => "service.create",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    Allowed,
    Refused(CoreError),
    Failed(CoreError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

impl Change {
    pub fn set(path: &str, after: impl Into<Value>) -> Self {
        Self {
            path: path.to_owned(),
            before: Value::Null,
            after: after.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<'a> {
    pub id: Uuid,
    pub actor: &'a Person,
    pub action: AuditAction,
    pub outcome: AuditOutcome,
    pub team: &'a Team,
    pub project: &'a ProjectRef,
    pub database: Option<&'a Identifier>,
    pub changes: &'a [Change],
}
