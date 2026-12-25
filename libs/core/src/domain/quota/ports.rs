use calada_common::CoreError;

use super::TeamLimits;
use crate::domain::identifier::Identifier;

pub trait QuotaRepository: Send {
    /// The other creations of the team wait until the end of the transaction.
    fn lock(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<TeamLimits, CoreError>> + Send;
}
