use calada_common::CoreError;
use uuid::Uuid;

use super::{
    OrganizationQuota, ProjectQuota, Rule, RuleChange, check_growth, check_usage,
    ports::QuotaRepository, usage::Usage,
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ProjectRef, ports::CreationRepository},
    identifier::Identifier,
    organization::{self, ports::OrganizationRepository},
    person::Caller,
    platform::{self, ports::Machines},
    project::{Project, ports::ProjectRepository},
    resources::Resources,
    service::{Inventory, ports::Databases},
    team::{Organization, may_change_quotas},
};

pub async fn project_quotas(
    projects: Vec<Project>,
    quotas: &mut impl QuotaRepository,
    creations: &mut impl CreationRepository,
    databases: &impl Databases,
) -> Result<Vec<ProjectQuota>, CoreError> {
    let mut limits = quotas.every_limit().await?;
    let mut pending = creations.every_database().await?;
    let mut inventory = databases.inventory(&projects).await?;
    let quotas = projects.into_iter().filter_map(|project| {
        // Without a limit, the project was deleted since it was read.
        let limit = limits.remove(&project.id)?;
        let ours = Inventory {
            databases: inventory
                .databases
                .extract_if(.., |database| database.project == project.id)
                .collect(),
            deleted: inventory
                .deleted
                .extract_if(.., |database| database.project == project.id)
                .collect(),
        };
        let pending = pending.remove(&project.id).unwrap_or_default();
        Some(ProjectQuota {
            usage: Usage::from_inventory(ours, pending),
            project,
            limit,
        })
    });
    Ok(quotas.collect())
}

pub struct QuotaChange<'a, O, P, Q, C, A, K> {
    pub organizations: O,
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub platform: &'a K,
}

impl<O, P, Q, C, A, K> QuotaChange<'_, O, P, Q, C, A, K>
where
    O: OrganizationRepository,
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    K: Databases + Machines,
{
    pub async fn set_limit(
        mut self,
        caller: &Caller,
        project: &Identifier,
        limit: Resources,
    ) -> Result<Decision<ProjectQuota>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut changes = limit_changes(None, limit);
        let result = match self.may_change(caller, &project).await? {
            Ok(()) => self.replace_limit(&project, limit, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::QuotaUpdate;
        let organization = &project.team.organization;
        self.record(
            caller,
            organization,
            Some(&project),
            action,
            &changes,
            result,
        )
        .await
    }

    pub async fn set_rule(
        mut self,
        caller: &Caller,
        project: &Identifier,
        change: RuleChange,
    ) -> Result<Decision<Rule>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut changes = change.requested();
        let result = match self.may_change(caller, &project).await? {
            Ok(()) => self.replace_rule(&project, change, &mut changes).await,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::RuleUpdate;
        let organization = &project.team.organization;
        self.record(
            caller,
            organization,
            Some(&project),
            action,
            &changes,
            result,
        )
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
        project: &Project,
    ) -> Result<Result<(), CoreError>, CoreError> {
        let person = &caller.person.id;
        let found = self
            .organizations
            .find(&project.team.organization.id, person)
            .await?;
        let organization_role = found.and_then(|(_, role)| role);
        Ok(may_change_quotas(caller, project.role, organization_role).into_result())
    }

    async fn replace_limit(
        &mut self,
        project: &Project,
        limit: Resources,
        changes: &mut Vec<Change>,
    ) -> Result<ProjectQuota, CoreError> {
        let organization = &project.team.organization;
        let shared = self.quotas.lock_organization(&organization.id).await?;
        self.quotas.lock_every_limit().await?;
        let current = self.quotas.lock(&project.id).await?.quota;
        *changes = limit_changes(Some(current), limit);
        let usage = Usage::read(project, &mut self.creations, self.platform).await?;
        check_usage(current, limit, usage.total(), "The project already uses")?;
        let added = limit.minus(current);
        if added != Resources::default() {
            let given = self.quotas.given(&organization.id).await?;
            let holder = format!("The organization {}", organization.name);
            check_growth(added, shared.minus(given), &holder)?;
        }
        self.quotas.set_limit(&project.id, limit).await?;
        Ok(ProjectQuota {
            project: project.clone(),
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
        let already = "The projects of the organization already received";
        check_usage(current, limit, given, already)?;
        let added = limit.minus(current);
        if added != Resources::default() {
            let capacity = platform::capacity(&self.platform.machines().await?);
            check_growth(added, capacity.minus(every), "The platform")?;
        }
        let mut projects = self.projects.every().await?;
        projects.retain(|project| project.team.organization.id == organization.id);
        let projects = project_quotas(
            projects,
            &mut self.quotas,
            &mut self.creations,
            self.platform,
        )
        .await?;
        self.quotas
            .set_organization_limit(&organization.id, limit)
            .await?;
        Ok(OrganizationQuota {
            organization: organization.clone(),
            limit,
            given,
            projects,
        })
    }

    async fn replace_rule(
        &mut self,
        project: &Project,
        change: RuleChange,
        changes: &mut Vec<Change>,
    ) -> Result<Rule, CoreError> {
        self.quotas.lock(&project.id).await?;
        let current = self.quotas.rule(&project.id).await?;
        let rule = change.applied_to(current);
        *changes = current.changes_to(rule);
        self.quotas.set_rule(&project.id, rule).await?;
        Ok(rule)
    }

    async fn record<R>(
        &mut self,
        caller: &Caller,
        organization: &Organization,
        project: Option<&Project>,
        action: AuditAction,
        changes: &[Change],
        result: Result<R, CoreError>,
    ) -> Result<Decision<R>, CoreError> {
        let project = project.map(|project| ProjectRef {
            id: project.id.clone(),
            name: project.name.clone(),
        });
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action,
            outcome: AuditOutcome::of(&result),
            organization: Some(organization),
            team: None,
            project: project.as_ref(),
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
