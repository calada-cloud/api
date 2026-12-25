use calada_common::CoreError;

use super::OrganizationRole;
use crate::domain::{person::Caller, team::Organization};

pub trait OrganizationRepository: Send {
    fn list(
        &mut self,
        caller: &Caller,
    ) -> impl Future<Output = Result<Vec<(Organization, Option<OrganizationRole>)>, CoreError>> + Send;
}
