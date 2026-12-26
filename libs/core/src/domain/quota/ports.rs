use calada_common::CoreError;

use super::{Rule, TeamLimits};
use crate::domain::{identifier::Identifier, resources::Resources};

pub trait QuotaRepository: Send {
    /// The other changes of the team wait until the end of the transaction.
    fn lock(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<TeamLimits, CoreError>> + Send;

    /// No limit of a team changes until the end of the transaction.
    fn lock_every_limit(&mut self) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The other changes in the organization wait until the end of the transaction. `NotFound` when
    /// it was deleted.
    fn lock_organization(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    /// The sum of the limits of every organization. None changes until the end of the transaction.
    fn lock_every_organization_limit(
        &mut self,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    /// The sum of the limits of the teams of the organization, those being created included.
    fn given(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    fn organization_limit(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    fn set_organization_limit(
        &mut self,
        organization: &Identifier,
        limit: Resources,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Gives a new organization a quota of zero.
    fn open_organization(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn delete_organization_limit(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The quota and the rules of a team.
    fn delete_team(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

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
