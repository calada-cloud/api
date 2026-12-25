use calada_common::CoreError;

use super::DirectoryTeam;
use crate::domain::identifier::Identifier;

pub trait DirectoryRepository: Send {
    fn replace(
        &mut self,
        team: &DirectoryTeam,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn teams_other_than(
        &mut self,
        teams: &[Identifier],
    ) -> impl Future<Output = Result<Vec<Identifier>, CoreError>> + Send;
}
