use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    identifier::Identifier,
    organization::ports::OrganizationRepository,
    person::Caller,
    team::{
        TeamDetails, may_list_teams, may_see_team,
        ports::{TeamRepository, TeamSelection},
    },
};

impl CaladaUseCase {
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
