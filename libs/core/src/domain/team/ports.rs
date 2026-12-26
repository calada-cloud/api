use calada_common::CoreError;

use super::{Role, Team, TeamDetails};
use crate::domain::{identifier::Identifier, person::PersonId};

#[derive(Debug, Clone, Copy)]
pub enum TeamSelection<'a> {
    All,
    OfOrganization(&'a Identifier),
    One(&'a Identifier),
}

pub trait TeamRepository: Send {
    /// Sorted by name.
    fn list(&mut self) -> impl Future<Output = Result<Vec<Team>, CoreError>> + Send;

    fn find(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<(Team, Option<Role>)>, CoreError>> + Send;

    /// `NotFound` when the team was deleted.
    fn lock(&mut self, team: &Identifier) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn insert(&mut self, team: &Team) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// With its memberships. Its projects and its quota are deleted first.
    fn delete(&mut self, team: &Identifier) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn has_other_owner(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn set_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
        role: Role,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn remove_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// With their projects and members, sorted by name.
    fn details(
        &mut self,
        selection: TeamSelection<'_>,
    ) -> impl Future<Output = Result<Vec<TeamDetails>, CoreError>> + Send;
}
