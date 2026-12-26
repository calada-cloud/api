use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::Decision,
    identifier::Identifier,
    organization::ports::OrganizationRepository,
    person::{Caller, PersonId},
    team::{
        Role, TeamDetails, may_list_teams, may_see_team,
        ports::{TeamRepository, TeamSelection},
        service::TeamMembership,
    },
};

impl CaladaUseCase {
    pub async fn set_member(
        &self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        role: Option<Role>,
    ) -> Result<(), CoreError> {
        let changed = self.change_member(caller, team, person, role).await?;
        changed.into_result()
    }

    #[transactional(organization, team, person, audit)]
    async fn change_member(
        &self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        role: Option<Role>,
    ) -> Result<Decision<()>, CoreError> {
        TeamMembership {
            organizations: organization_repository,
            teams: team_repository,
            people: person_repository,
            audit: audit_repository,
        }
        .set_role(caller, team, person, role)
        .await
    }

    #[transactional(team)]
    pub async fn list_teams(&self, caller: &Caller) -> Result<Vec<TeamDetails>, CoreError> {
        may_list_teams(caller).into_result()?;
        team_repository.details(TeamSelection::All).await
    }

    #[transactional(team, organization)]
    pub async fn get_team(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<TeamDetails, CoreError> {
        let person = &caller.person.id;
        let found = team_repository.find(team, person).await?;
        let (team, role) = found.ok_or(CoreError::NotFound)?;
        let organization = organization_repository
            .find(&team.organization.id, person)
            .await?;
        let organization_role = organization.and_then(|(_, role)| role);
        may_see_team(caller, role, organization_role).into_result()?;
        let found = team_repository
            .details(TeamSelection::One(&team.id))
            .await?;
        found.into_iter().next().ok_or(CoreError::NotFound)
    }
}
