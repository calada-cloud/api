use calada_common::CoreError;

use super::{Role, Team};
use crate::domain::{identifier::Identifier, person::PersonId};

pub trait TeamRepository: Send {
    /// Sorted by name.
    fn list(&mut self) -> impl Future<Output = Result<Vec<Team>, CoreError>> + Send;

    fn find(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<(Team, Option<Role>)>, CoreError>> + Send;
}
