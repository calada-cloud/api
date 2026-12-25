use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    organization::{OrganizationRole, ports::OrganizationRepository},
    person::Caller,
    team::Organization,
};

impl CaladaUseCase {
    #[transactional(organization)]
    pub async fn list_organizations(
        &self,
        caller: &Caller,
    ) -> Result<Vec<(Organization, Option<OrganizationRole>)>, CoreError> {
        organization_repository.list(caller).await
    }
}
