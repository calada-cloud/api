use calada_common::CoreError;

use super::DirectoryTeam;

pub trait DirectoryRepository: Send {
    /// Adds what is missing and updates the rest. Members that are not in `team` stay.
    fn save(&mut self, team: &DirectoryTeam) -> impl Future<Output = Result<(), CoreError>> + Send;
}
