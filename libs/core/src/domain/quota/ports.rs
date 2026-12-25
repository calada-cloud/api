use calada_common::CoreError;

use super::{Rule, TeamLimits};
use crate::domain::{identifier::Identifier, resources::Resources};

pub trait QuotaRepository: Send {
    /// The other changes of the team wait until the end of the transaction.
    fn lock(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<TeamLimits, CoreError>> + Send;

    /// The sum of the limits of every team. No limit changes until the end of the transaction.
    fn lock_every_limit(&mut self) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    fn limit(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    fn set_limit(
        &mut self,
        team: &Identifier,
        limit: Resources,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn rule(&mut self, team: &Identifier) -> impl Future<Output = Result<Rule, CoreError>> + Send;

    fn set_rule(
        &mut self,
        team: &Identifier,
        rule: Rule,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
