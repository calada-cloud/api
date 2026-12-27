use std::collections::HashMap;

use calada_common::CoreError;

use super::{ProjectLimits, Rule};
use crate::domain::{identifier::Identifier, resources::Resources};

pub trait QuotaRepository: Send {
    /// The other changes of the project wait until the end of the transaction.
    fn lock(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<ProjectLimits, CoreError>> + Send;

    /// No limit of a project changes until the end of the transaction.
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

    /// The sum of the limits of the projects of the organization, those being created included.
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

    /// The quotas and the rules of the projects of a team.
    fn delete_of_team(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn limit(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<Resources, CoreError>> + Send;

    /// By project.
    fn every_limit(
        &mut self,
    ) -> impl Future<Output = Result<HashMap<Identifier, Resources>, CoreError>> + Send;

    fn set_limit(
        &mut self,
        project: &Identifier,
        limit: Resources,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn rule(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<Rule, CoreError>> + Send;

    fn set_rule(
        &mut self,
        project: &Identifier,
        rule: Rule,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
