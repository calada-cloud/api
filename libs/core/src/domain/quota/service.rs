use calada_common::CoreError;
use uuid::Uuid;

use super::{
    OrganizationQuota, Rule, RuleChange, TeamQuota, check_growth, check_usage,
    ports::QuotaRepository, usage::TeamUsage,
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ports::CreationRepository},
    identifier::Identifier,
    organization::{self, ports::OrganizationRepository},
    person::Caller,
    platform::{self, ports::Machines},
    project::ports::ProjectRepository,
    resources::Resources,
    service::{Inventory, ports::Databases},
    team::{Organization, Role, Team, may_change_quotas, ports::TeamRepository},
};

pub async fn team_quotas(
    teams: Vec<Team>,
    quotas: &mut impl QuotaRepository,
    creations: &mut impl CreationRepository,
    projects: &mut impl ProjectRepository,
    databases: &impl Databases,
) -> Result<Vec<TeamQuota>, CoreError> {
    let mut read = Vec::new();
    for team in teams {
        let pending = creations.databases_of(&team.id).await?;
        let limit = quotas.limit(&team.id).await?;
        read.push((team, limit, pending));
    }
    let mut projects = projects.every().await?;
    projects.retain(|project| read.iter().any(|(team, ..)| team.id == project.team.id));
    let mut inventory = databases.inventory(&projects).await?;
    let quotas = read.into_iter().map(|(team, limit, pending)| {
        let is_ours = |project: &Identifier| {
            let mut projects = projects.iter();
            projects.any(|found| found.id == *project && found.team.id == team.id)
        };
        let ours = Inventory {
            databases: inventory
                .databases
                .extract_if(.., |database| is_ours(&database.project))
                .collect(),
            deleted: inventory
                .deleted
                .extract_if(.., |database| is_ours(&database.project))
                .collect(),
        };
        TeamQuota {
            usage: TeamUsage::from_inventory(ours, pending),
            team,
            limit,
        }
    });
    Ok(quotas.collect())
}

pub struct QuotaChange<'a, O, T, P, Q, C, A, K> {
    pub organizations: O,
    pub teams: T,
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub platform: &'a K,
}

impl<O, T, P, Q, C, A, K> QuotaChange<'_, O, T, P, Q, C, A, K>
where
    O: OrganizationRepository,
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
        let result = match self.may_change(caller, &team, role).await? {
            Ok(()) => self.replace_limit(&team, limit, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::QuotaUpdate;
        let organization = &team.organization;
        self.record(caller, organization, Some(&team), action, &changes, result)
            .await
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
        let result = match self.may_change(caller, &team, role).await? {
            Ok(()) => self.replace_rule(&team, change, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::RuleUpdate;
        let organization = &team.organization;
        self.record(caller, organization, Some(&team), action, &changes, result)
            .await
    }

    pub async fn set_organization_limit(
        mut self,
        caller: &Caller,
        organization: &Identifier,
        limit: Resources,
    ) -> Result<Decision<OrganizationQuota>, CoreError> {
        let person = &caller.person.id;
        let Some((organization, role)) = self.organizations.find(organization, person).await?
        else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut changes = limit_changes(None, limit);
        let result = match organization::may_change_quota(caller, role).into_result() {
            Ok(()) => {
                self.replace_organization_limit(&organization, limit, &mut changes)
                    .await
            }
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::OrganizationQuotaUpdate;
        self.record(caller, &organization, None, action, &changes, result)
            .await
    }

    async fn may_change(
        &mut self,
        caller: &Caller,
        team: &Team,
        role: Option<Role>,
    ) -> Result<Result<(), CoreError>, CoreError> {
        let person = &caller.person.id;
        let found = self
            .organizations
            .find(&team.organization.id, person)
            .await?;
        let organization_role = found.and_then(|(_, role)| role);
        Ok(may_change_quotas(caller, role, organization_role).into_result())
    }

    async fn replace_limit(
        &mut self,
        team: &Team,
        limit: Resources,
        changes: &mut Vec<Change>,
    ) -> Result<TeamQuota, CoreError> {
        let organization = &team.organization;
        let shared = self.quotas.lock_organization(&organization.id).await?;
        self.quotas.lock_every_limit().await?;
        let current = self.quotas.lock(&team.id).await?.quota;
        *changes = limit_changes(Some(current), limit);
        let usage = TeamUsage::read(
            &team.id,
            &mut self.creations,
            &mut self.projects,
            self.platform,
        )
        .await?;
        check_usage(current, limit, usage.total(), "The team already uses")?;
        let added = limit.minus(current);
        if added != Resources::default() {
            let given = self.quotas.given(&organization.id).await?;
            let holder = format!("The organization {}", organization.name);
            check_growth(added, shared.minus(given), &holder)?;
        }
        self.quotas.set_limit(&team.id, limit).await?;
        Ok(TeamQuota {
            team: team.clone(),
            limit,
            usage,
        })
    }

    async fn replace_organization_limit(
        &mut self,
        organization: &Organization,
        limit: Resources,
        changes: &mut Vec<Change>,
    ) -> Result<OrganizationQuota, CoreError> {
        let current = self.quotas.lock_organization(&organization.id).await?;
        let every = self.quotas.lock_every_organization_limit().await?;
        *changes = limit_changes(Some(current), limit);
        let given = self.quotas.given(&organization.id).await?;
        let already = "The teams of the organization already received";
        check_usage(current, limit, given, already)?;
        let added = limit.minus(current);
        if added != Resources::default() {
            let capacity = platform::capacity(&self.platform.machines().await?);
            check_growth(added, capacity.minus(every), "The platform")?;
        }
        let mut teams = self.teams.list().await?;
        teams.retain(|team| team.organization.id == organization.id);
        let teams = team_quotas(
            teams,
            &mut self.quotas,
            &mut self.creations,
            &mut self.projects,
            self.platform,
        )
        .await?;
        self.quotas
            .set_organization_limit(&organization.id, limit)
            .await?;
        Ok(OrganizationQuota {
            organization: organization.clone(),
            limit,
            teams,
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
        organization: &Organization,
        team: Option<&Team>,
        action: AuditAction,
        changes: &[Change],
        result: Result<R, CoreError>,
    ) -> Result<Decision<R>, CoreError> {
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action,
            outcome: AuditOutcome::of(&result),
            organization: Some(organization),
            team,
            project: None,
            database: None,
            beneficiary: None,
            member: None,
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
