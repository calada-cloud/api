use calada_common::CoreError;

use super::{DirectoryOrganization, DirectoryTeam};

pub trait DirectoryRepository: Send {
    fn save_organization(
        &mut self,
        organization: &DirectoryOrganization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// To call once the teams are saved.
    fn save_organization_limit(
        &mut self,
        organization: &DirectoryOrganization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Adds what is missing and updates the rest. Members that are not in `team` stay.
    fn save(&mut self, team: &DirectoryTeam) -> impl Future<Output = Result<(), CoreError>> + Send;
}
