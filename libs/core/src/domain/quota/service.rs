use calada_common::CoreError;
use uuid::Uuid;

use super::{
    Rule, RuleChange, TeamQuota, check_growth, check_usage, ports::QuotaRepository,
    usage::TeamUsage,
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    platform::{self, ports::Machines},
    project::ports::ProjectRepository,
    resources::Resources,
    service::ports::Databases,
    team::{Team, may_change_quotas, ports::TeamRepository},
};

pub struct QuotaChange<'a, T, P, Q, C, A, K> {
    pub teams: T,
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub platform: &'a K,
}

impl<T, P, Q, C, A, K> QuotaChange<'_, T, P, Q, C, A, K>
where
    T: TeamRepository,
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    K: Databases + Machines,
{
    pub async fn set_limit(
        mut self,
        caller: &Caller,
        team: &Identifier,
        limit: Resources,
    ) -> Result<Decision<TeamQuota>, CoreError> {
        let Some((team, role)) = self.teams.find(team, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut changes = limit_changes(None, limit);
        let result = match may_change_quotas(caller, role).into_result() {
            Ok(()) => self.replace_limit(&team, limit, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::QuotaUpdate;
        self.record(caller, &team, action, &changes, result).await
    }

    pub async fn set_rule(
        mut self,
        caller: &Caller,
        team: &Identifier,
        change: RuleChange,
    ) -> Result<Decision<Rule>, CoreError> {
        let Some((team, role)) = self.teams.find(team, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut changes = change.requested();
        let result = match may_change_quotas(caller, role).into_result() {
            Ok(()) => self.replace_rule(&team, change, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::RuleUpdate;
        self.record(caller, &team, action, &changes, result).await
    }

    async fn replace_limit(
        &mut self,
        team: &Team,
        limit: Resources,
        changes: &mut Vec<Change>,
    ) -> Result<TeamQuota, CoreError> {
        let given = self.quotas.lock_every_limit().await?;
        let current = self.quotas.lock(&team.id).await?.quota;
        *changes = limit_changes(Some(current), limit);
        let usage = TeamUsage::read(
            &team.id,
            &mut self.creations,
            &mut self.projects,
            self.platform,
        )
        .await?;
        check_usage(current, limit, usage.total())?;
        let added = limit.minus(current);
        if added != Resources::default() {
            let capacity = platform::capacity(&self.platform.machines().await?);
            check_growth(added, capacity.minus(given))?;
        }
        self.quotas.set_limit(&team.id, limit).await?;
        Ok(TeamQuota {
            team: team.clone(),
            limit,
            usage,
        })
    }

    async fn replace_rule(
        &mut self,
        team: &Team,
        change: RuleChange,
        changes: &mut Vec<Change>,
    ) -> Result<Rule, CoreError> {
        self.quotas.lock(&team.id).await?;
        let current = self.quotas.rule(&team.id).await?;
        let rule = change.applied_to(current);
        *changes = current.changes_to(rule);
        self.quotas.set_rule(&team.id, rule).await?;
        Ok(rule)
    }

    async fn record<R>(
        &mut self,
        caller: &Caller,
        team: &Team,
        action: AuditAction,
        changes: &[Change],
        result: Result<R, CoreError>,
    ) -> Result<Decision<R>, CoreError> {
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action,
            outcome: AuditOutcome::of(&result),
            team,
            project: None,
            database: None,
            beneficiary: None,
            changes,
        };
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }
}

/// Everything that is asked for when the current limit is not known, or else only what differs.
fn limit_changes(current: Option<Resources>, limit: Resources) -> Vec<Change> {
    let paths = ["/limit/cpu", "/limit/memory", "/limit/storage"];
    let after = limit.formatted();
    let before = current.map(Resources::formatted);
    let mut changes = Vec::new();
    for (index, (path, after)) in paths.into_iter().zip(after).enumerate() {
        let before = before.as_ref().map(|amounts| amounts[index].as_str());
        if before != Some(after.as_str()) {
            changes.push(Change::between(path, before.into(), after.into()));
        }
    }
    changes
}
