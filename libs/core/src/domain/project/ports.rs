use calada_common::CoreError;
use uuid::Uuid;

use super::Project;
use crate::domain::{
    creation::{CreationOutcome, PendingCreation, ProjectRef},
    identifier::Identifier,
    person::{Caller, Person, PersonId},
    team::{Role, Team},
};

#[derive(Debug, Clone, Copy)]
pub enum Holder<'a> {
    Person(&'a PersonId),
    Team(&'a Identifier),
}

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

    /// `NotFound` when the project was deleted.
    fn lock(&mut self, project: &Identifier) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The roles of the teams on the project stay until the end of the transaction.
    fn lock_team_roles(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// With the roles on it. Its quota is deleted first.
    fn delete(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Who has a role of their own on the project, sorted by name.
    fn teams(
        &mut self,
        project: &Project,
    ) -> impl Future<Output = Result<Vec<(Team, Role)>, CoreError>> + Send;

    fn people(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<Vec<(Person, Role)>, CoreError>> + Send;

    /// Gives the role, or removes it without one. Returns the role that was held before.
    fn set_role(
        &mut self,
        project: &Identifier,
        holder: Holder<'_>,
        role: Option<Role>,
    ) -> impl Future<Output = Result<Option<Role>, CoreError>> + Send;

    /// Removes every role held on the projects of the organization, and returns them.
    fn remove_roles(
        &mut self,
        organization: &Identifier,
        holder: Holder<'_>,
    ) -> impl Future<Output = Result<Vec<(ProjectRef, Role)>, CoreError>> + Send;

    /// Whether the organization has one.
    fn exists_in(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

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
