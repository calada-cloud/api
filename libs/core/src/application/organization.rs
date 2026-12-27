use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::Decision,
    identifier::{DisplayName, Identifier},
    organization::{
        OrganizationDetails, OrganizationRole, lifecycle::OrganizationLifecycle,
        ports::OrganizationRepository, service::OrganizationMembership,
    },
    person::{Caller, PersonId},
    team::{
        Organization, TeamDetails, may_see_organization,
        ports::{TeamRepository, TeamSelection},
    },
};

impl CaladaUseCase {
    pub async fn create_organization(
        &self,
        caller: &Caller,
        name: &DisplayName,
    ) -> Result<OrganizationDetails, CoreError> {
        self.found_organization(caller, name).await?.into_result()
    }

    pub async fn rename_organization(
        &self,
        caller: &Caller,
        organization: &Identifier,
        name: &DisplayName,
    ) -> Result<OrganizationDetails, CoreError> {
        let renamed = self.replace_organization_name(caller, organization, name);
        renamed.await?.into_result()
    }

    pub async fn delete_organization(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<(), CoreError> {
        let removed = self.remove_organization(caller, organization);
        removed.await?.into_result()
    }

    #[transactional(organization, team, project, quota, creation, directory, audit)]
    async fn found_organization(
        &self,
        caller: &Caller,
        name: &DisplayName,
    ) -> Result<Decision<OrganizationDetails>, CoreError> {
        OrganizationLifecycle {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            identifiers: directory_repository,
            audit: audit_repository,
        }
        .create(caller, name)
        .await
    }

    #[transactional(organization, team, project, quota, creation, directory, audit)]
    async fn replace_organization_name(
        &self,
        caller: &Caller,
        organization: &Identifier,
        name: &DisplayName,
    ) -> Result<Decision<OrganizationDetails>, CoreError> {
        OrganizationLifecycle {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            identifiers: directory_repository,
            audit: audit_repository,
        }
        .rename(caller, organization, name)
        .await
    }

    #[transactional(organization, team, project, quota, creation, directory, audit)]
    async fn remove_organization(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        OrganizationLifecycle {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            identifiers: directory_repository,
            audit: audit_repository,
        }
        .delete(caller, organization)
        .await
    }

    pub async fn set_organization_member(
        &self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
        role: OrganizationRole,
    ) -> Result<(), CoreError> {
        let changed = self.change_organization_member(caller, organization, person, role);
        changed.await?.into_result()
    }

    pub async fn remove_organization_member(
        &self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<(), CoreError> {
        let removed = self.drop_organization_member(caller, organization, person);
        removed.await?.into_result()
    }

    #[transactional(organization, team, person, project, audit)]
    async fn change_organization_member(
        &self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
        role: OrganizationRole,
    ) -> Result<Decision<()>, CoreError> {
        OrganizationMembership {
            organizations: organization_repository,
            teams: team_repository,
            people: person_repository,
            projects: project_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .set_role(caller, organization, person, role)
        .await
    }

    #[transactional(organization, team, person, project, audit)]
    async fn drop_organization_member(
        &self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Decision<()>, CoreError> {
        OrganizationMembership {
            organizations: organization_repository,
            teams: team_repository,
            people: person_repository,
            projects: project_repository,
            audit: audit_repository,
            databases: &self.platform,
        }
        .remove(caller, organization, person)
        .await
    }

    #[transactional(organization)]
    pub async fn list_organizations(
        &self,
        caller: &Caller,
    ) -> Result<Vec<(Organization, Option<OrganizationRole>)>, CoreError> {
        organization_repository.list(caller).await
    }

    #[transactional(organization)]
    pub async fn get_organization(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<OrganizationDetails, CoreError> {
        let found = organization_repository
            .find(organization, &caller.person.id)
            .await?;
        let (organization, role) = found.ok_or(CoreError::NotFound)?;
        may_see_organization(caller, role).into_result()?;
        let members = organization_repository.members(&organization.id).await?;
        Ok(OrganizationDetails {
            organization,
            role,
            members,
        })
    }

    #[transactional(organization, team)]
    pub async fn list_organization_teams(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<Vec<TeamDetails>, CoreError> {
        let found = organization_repository
            .find(organization, &caller.person.id)
            .await?;
        let (organization, role) = found.ok_or(CoreError::NotFound)?;
        may_see_organization(caller, role).into_result()?;
        team_repository
            .details(TeamSelection::OfOrganization(&organization.id), caller)
            .await
    }
}
