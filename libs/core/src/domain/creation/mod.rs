pub mod ports;

use calada_common::CoreError;
use uuid::Uuid;

use super::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change},
    identifier::Identifier,
    person::Person,
    resources::Resources,
    team::Team,
};

/// Written before Kubernetes is asked, and removed with the audit entry once the outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCreation {
    pub id: Uuid,
    pub actor: Person,
    pub team: Team,
    pub project: ProjectRef,
    pub subject: Subject,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// With the quota it starts with
    Project(Resources),
    /// With its first project
    Team(Founding),
    Database(PendingDatabase),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Founding {
    pub owner: Person,
    pub quota: Resources,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDatabase {
    pub name: Identifier,
    /// All copies included
    pub total: Resources,
    pub restored: bool,
}

impl PendingCreation {
    pub fn action(&self) -> AuditAction {
        match &self.subject {
            Subject::Project(_) => AuditAction::ProjectCreate,
            Subject::Team(_) => AuditAction::TeamCreate,
            Subject::Database(database) if database.restored => AuditAction::ServiceRestore,
            Subject::Database(_) => AuditAction::ServiceCreate,
        }
    }

    pub fn audit_entry(&self, outcome: AuditOutcome) -> AuditEntry<'_> {
        let (team, project, database) = match &self.subject {
            Subject::Project(_) => (Some(&self.team), Some(&self.project), None),
            Subject::Team(_) => {
                let created = outcome == AuditOutcome::Allowed;
                (created.then_some(&self.team), None, None)
            }
            Subject::Database(database) => (
                Some(&self.team),
                Some(&self.project),
                Some(database.name.as_str()),
            ),
        };
        AuditEntry {
            id: self.id,
            actor: &self.actor,
            action: self.action(),
            outcome,
            organization: Some(&self.team.organization),
            team,
            project,
            database,
            beneficiary: None,
            member: None,
            changes: &self.changes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub id: Identifier,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreationOutcome<T = ()> {
    Created(T),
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

impl<T> From<Result<T, CoreError>> for Decision<T> {
    fn from(result: Result<T, CoreError>) -> Self {
        match result {
            Ok(value) => Self::Allowed(value),
            Err(refusal) => Self::Refused(refusal),
        }
    }
}

impl<T> Decision<T> {
    pub fn into_result(self) -> Result<T, CoreError> {
        match self {
            Self::Allowed(value) => Ok(value),
            Self::Refused(refusal) => Err(refusal),
        }
    }
}

impl<T> CreationOutcome<T> {
    /// Separates what was created from what became of the creation.
    pub fn split(self) -> (CreationOutcome, Option<T>) {
        match self {
            Self::Created(created) => (CreationOutcome::Created(()), Some(created)),
            Self::Taken => (CreationOutcome::Taken, None),
            Self::NotCreated(cause) => (CreationOutcome::NotCreated(cause), None),
            Self::Unknown(cause) => (CreationOutcome::Unknown(cause), None),
        }
    }
}
