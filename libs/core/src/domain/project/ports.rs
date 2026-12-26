use calada_common::CoreError;
use uuid::Uuid;

use super::Project;
use crate::domain::{
    creation::{CreationOutcome, PendingCreation},
    identifier::Identifier,
    person::{Caller, PersonId},
};

pub trait ProjectRepository: Send {
    fn list(
        &mut self,
        caller: &Caller,
    ) -> impl Future<Output = Result<Vec<Project>, CoreError>> + Send;

    /// Whether the person can see it is said by its role.
    fn find(
        &mut self,
        project: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<Project>, CoreError>> + Send;

    fn every(&mut self) -> impl Future<Output = Result<Vec<Project>, CoreError>> + Send;

    fn of_team(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<Vec<Project>, CoreError>> + Send;

    fn delete_of_team(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn insert(
        &mut self,
        creation: &PendingCreation,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

/// Where the services of a project run.
pub trait ProjectSpaces: Send + Sync {
    /// Never takes over a space that already exists, unless it carries `uid`.
    fn create(
        &self,
        project: &Identifier,
        uid: Uuid,
    ) -> impl Future<Output = CreationOutcome> + Send;

    /// What became of a creation whose answer was lost.
    fn outcome(
        &self,
        project: &Identifier,
        uid: Uuid,
    ) -> impl Future<Output = Result<CreationOutcome, CoreError>> + Send;
}
