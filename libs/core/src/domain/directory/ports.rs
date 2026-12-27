use calada_common::CoreError;

use super::{DirectoryOrganization, DirectoryProject, DirectoryTeam};
use crate::domain::identifier::{Identified, Identifier, Identifiers};

pub trait DirectoryRepository: Send {
    fn save_organization(
        &mut self,
        organization: &DirectoryOrganization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// To call once the projects have their quota.
    fn save_organization_limit(
        &mut self,
        organization: &DirectoryOrganization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Adds what is missing and updates the rest. Members that are not in `team` stay.
    /// Refuses a team of another organization.
    fn save(&mut self, team: &DirectoryTeam) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// To call once the teams and the members are saved. Refuses a project, a team or a person that the
    /// organization does not have.
    fn save_project(
        &mut self,
        organization: &Identifier,
        project: &DirectoryProject,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

pub trait IdentifierRepository: Send {
    /// Nobody else is given an identifier until the end of the transaction.
    fn lock_identifiers(
        &mut self,
        kind: Identified,
    ) -> impl Future<Output = Result<Identifiers, CoreError>> + Send;
}
