use calada_common::CoreError;

use super::{Team, TeamDetails};
use crate::domain::{
    identifier::Identifier,
    person::{Caller, PersonId},
};

#[derive(Debug, Clone, Copy)]
pub enum TeamSelection<'a> {
    OfOrganization(&'a Identifier),
    One(&'a Identifier),
}

pub trait TeamRepository: Send {
    fn find(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<Option<Team>, CoreError>> + Send;

    /// `NotFound` when the team was deleted.
    fn lock(&mut self, team: &Identifier) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn insert(&mut self, team: &Team) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// With its memberships. Its roles are removed first.
    fn delete(&mut self, team: &Identifier) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn delete_of_organization(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn add_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn remove_member(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The teams of the organization that the person was in.
    fn remove_from_every_team(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Vec<Team>, CoreError>> + Send;

    /// Sorted by name, with their members, and their roles on the projects that the caller can open.
    fn details(
        &mut self,
        selection: TeamSelection<'_>,
        caller: &Caller,
    ) -> impl Future<Output = Result<Vec<TeamDetails>, CoreError>> + Send;
}
