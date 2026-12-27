use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::{Decision, PendingCreation, Subject},
    identifier::Identifier,
    organization::ports::OrganizationRepository,
    person::{Caller, PersonId},
    project::ports::ProjectSpaces,
    team::{
        Member, Role, TeamDetails,
        lifecycle::{CreateTeam, TeamCreation, TeamDeletion},
        may_list_teams, may_see_team,
        ports::{TeamRepository, TeamSelection},
        service::TeamMembership,
    },
};

impl CaladaUseCase {
    pub async fn create_team(
        &self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<TeamDetails, CoreError> {
        let creation = self.reserve_team(caller, command).await?.into_result()?;
        let project = &creation.project.id;
        let outcome = ProjectSpaces::create(&self.platform, project, creation.id).await;
        self.settle(&creation, outcome).await?.into_result()?;
        founded(creation)
    }

    pub async fn delete_team(&self, caller: &Caller, team: &Identifier) -> Result<(), CoreError> {
        self.remove_team(caller, team).await?.into_result()
    }

    #[transactional(organization, person, quota, creation, directory, audit)]
    async fn reserve_team(
        &self,
        caller: &Caller,
        command: CreateTeam,
    ) -> Result<Decision<PendingCreation>, CoreError> {
        TeamCreation {
            organizations: organization_repository,
            people: person_repository,
            quotas: quota_repository,
            creations: creation_repository,
            identifiers: directory_repository,
            audit: audit_repository,
            quota: self.project_quota,
        }
        .reserve(caller, command)
        .await
    }

    #[transactional(organization, team, project, quota, creation, audit)]
    async fn remove_team(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        TeamDeletion {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .delete(caller, team)
        .await
    }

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

fn founded(creation: PendingCreation) -> Result<TeamDetails, CoreError> {
    let Subject::Team(founding) = creation.subject else {
        let id = creation.id;
        return Err(CoreError::Internal(format!(
            "{id} is not the creation of a team"
        )));
    };
    Ok(TeamDetails {
        team: creation.team,
        projects: vec![creation.project],
        members: vec![Member {
            person: founding.owner,
            role: Role::Owner,
        }],
    })
}
