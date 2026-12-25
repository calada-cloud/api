pub mod ports;

use calada_common::CoreError;
use uuid::Uuid;

use super::{audit::Change, identifier::Identifier, person::Person, team::Team};

/// Written before Kubernetes is asked, and removed with the audit entry once the outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCreation {
    pub id: Uuid,
    pub actor: Person,
    pub team: Team,
    pub project: ProjectRef,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub id: Identifier,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreationOutcome {
    Created,
    Taken,
    NotCreated(CoreError),
    /// The answer was lost: the creation may still happen.
    Unknown(String),
}

/// A refusal is not an error: what was written about it must be committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision<T> {
    Allowed(T),
    Refused(CoreError),
}

impl<T> Decision<T> {
    pub fn into_result(self) -> Result<T, CoreError> {
        match self {
            Self::Allowed(value) => Ok(value),
            Self::Refused(refusal) => Err(refusal),
        }
    }
}
