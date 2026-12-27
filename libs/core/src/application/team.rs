use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::Decision,
    identifier::Identifier,
    organization::ports::OrganizationRepository,
    person::{Caller, PersonId},
    team::{
        TeamDetails,
        lifecycle::{CreateTeam, TeamLifecycle},
        may_see_organization,
        ports::{TeamRepository, TeamSelection},
        service::{Membership, TeamMembership},
    },
};

impl CaladaUseCase {
    pub async fn create_team(
        &self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<TeamDetails, CoreError> {
        self.found_team(caller, command).await?.into_result()
    }

    pub async fn delete_team(&self, caller: &Caller, team: &Identifier) -> Result<(), CoreError> {
        self.remove_team(caller, team).await?.into_result()
    }

    pub async fn set_member(
        &self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        membership: Membership,
    ) -> Result<(), CoreError> {
        let changed = self.change_member(caller, team, person, membership).await?;
        changed.into_result()
    }

    #[transactional(organization, team, project, quota, directory, audit)]
    async fn found_team(
        &self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<Decision<TeamDetails>, CoreError> {
        TeamLifecycle {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            identifiers: directory_repository,
            audit: audit_repository,
        }
        .create(caller, command)
        .await
    }

    #[transactional(organization, team, project, quota, directory, audit)]
    async fn remove_team(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        TeamLifecycle {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            identifiers: directory_repository,
            audit: audit_repository,
        }
        .delete(caller, team)
        .await
    }

    #[transactional(organization, team, person, audit)]
    async fn change_member(
        &self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        membership: Membership,
    ) -> Result<Decision<()>, CoreError> {
        TeamMembership {
            organizations: organization_repository,
            teams: team_repository,
            people: person_repository,
            audit: audit_repository,
        }
        .set(caller, team, person, membership)
        .await
    }

    #[transactional(team, organization)]
    pub async fn get_team(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<TeamDetails, CoreError> {
        let team = team_repository
            .find(team)
            .await?
            .ok_or(CoreError::NotFound)?;
        let organization = organization_repository
            .find(&team.organization.id, &caller.person.id)
            .await?;
        let role = organization.and_then(|(_, role)| role);
        may_see_organization(caller, role).into_result()?;
        let found = team_repository
            .details(TeamSelection::One(&team.id), caller)
            .await?;
        found.into_iter().next().ok_or(CoreError::NotFound)
    }
}
