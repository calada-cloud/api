use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    identifier::Identifier,
    organization::{OrganizationDetails, OrganizationRole, ports::OrganizationRepository},
    person::Caller,
    team::{
        Organization, TeamDetails, may_see_organization,
        ports::{TeamRepository, TeamSelection},
    },
};

impl CaladaUseCase {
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
            .details(TeamSelection::OfOrganization(&organization.id))
            .await
    }
}
