use calada_common::CoreError;
use uuid::Uuid;

use super::{
    Access, Database, DatabasePatch,
    access::{AccessRole, Beneficiary, MOST_ACCESSES},
    ports::{ChangeFailure, Databases},
};
use crate::domain::{
    audit::{
        AuditAction, AuditEntry, AuditOutcome, AuditedBeneficiary, Change, ports::AuditRepository,
    },
    creation::{Decision, ProjectRef, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    project::{Project, ports::ProjectRepository},
    quota::{ports::QuotaRepository, usage::TeamUsage},
    team::may_change_services,
};

const ATTEMPTS: usize = 5;

/// Changes the databases that exist. The lock on the quota of the team is held until the outcome is
/// written, so that two changes never read the same state.
pub struct ServiceChange<'a, P, Q, C, A, D> {
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub databases: &'a D,
}

/// What the audit log will say, whatever the outcome.
struct Attempt<'a> {
    caller: &'a Caller,
    project: &'a Project,
    name: &'a Identifier,
    action: AuditAction,
    beneficiary: Option<AuditedBeneficiary<'a>>,
    changes: Vec<Change>,
}

impl<P, Q, C, A, D> ServiceChange<'_, P, Q, C, A, D>
where
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    D: Databases,
{
    pub async fn update(
        mut self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        patch: &DatabasePatch,
    ) -> Result<Decision<Database>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut attempt = Attempt {
            caller,
            project: &project,
            name,
            action: AuditAction::ServiceUpdate,
            beneficiary: None,
            changes: patch.requested(),
        };
        let result = self.patch(&mut attempt, patch).await;
        self.record(attempt, result).await
    }

    pub async fn delete(
        mut self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut attempt = Attempt {
            caller,
            project: &project,
            name,
            action: AuditAction::ServiceDelete,
            beneficiary: None,
            changes: Vec::new(),
        };
        let result = self.remove(&mut attempt).await;
        self.record(attempt, result).await
    }

    pub async fn recover(
        mut self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
    ) -> Result<Decision<Database>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut attempt = Attempt {
            caller,
            project: &project,
            name,
            action: AuditAction::ServiceRecover,
            beneficiary: None,
            changes: Vec::new(),
        };
        let result = self.bring_back(&mut attempt).await;
        self.record(attempt, result).await
    }

    /// Without a role, the access is removed.
    pub async fn set_access(
        mut self,
        caller: &Caller,
        project: &Identifier,
        name: &Identifier,
        beneficiary: AuditedBeneficiary<'_>,
        role: Option<AccessRole>,
    ) -> Result<Decision<()>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let role = role.map(AccessRole::as_str);
        let mut attempt = Attempt {
            caller,
            project: &project,
            name,
            action: match role {
                Some(_) => AuditAction::AccessGrant,
                None => AuditAction::AccessRevoke,
            },
            beneficiary: Some(beneficiary),
            changes: role
                .map(|role| Change::set("/role", role))
                .into_iter()
                .collect(),
        };
        let result = self
            .replace_access(&mut attempt, beneficiary.beneficiary, role)
            .await;
        self.record(attempt, result).await
    }

    async fn patch(
        &mut self,
        attempt: &mut Attempt<'_>,
        patch: &DatabasePatch,
    ) -> Result<Database, CoreError> {
        let Attempt { project, name, .. } = *attempt;
        may_change_services(attempt.caller, project.role).into_result()?;
        let team = &project.team;
        let limits = self.quotas.lock(&team.id).await?;
        for _ in 0..ATTEMPTS {
            let usage = TeamUsage::read(
                &team.id,
                &mut self.creations,
                &mut self.projects,
                self.databases,
            )
            .await?;
            let current = usage.find(&project.id, name).ok_or(CoreError::NotFound)?;
            attempt.changes = patch.changes(current);
            let resources = patch.resources.unwrap_or(current.resources);
            if resources.storage_mib < current.resources.storage_mib {
                return Err(CoreError::StorageShrink);
            }
            let total = resources.times(patch.copies.unwrap_or(current.copies));
            limits.check(team, usage.total(), current.total(), total)?;
            if let Some(database) = self.try_change(project, current, patch).await? {
                return Ok(database);
            }
        }
        Err(never_stops(name))
    }

    async fn remove(&mut self, attempt: &mut Attempt<'_>) -> Result<(), CoreError> {
        let Attempt { project, name, .. } = *attempt;
        may_change_services(attempt.caller, project.role).into_result()?;
        self.quotas.lock(&project.team.id).await?;
        let current = self.databases.find(project, name).await?;
        attempt.changes = current.ok_or(CoreError::NotFound)?.removal();
        match self.databases.delete(project, name).await? {
            true => Ok(()),
            false => Err(CoreError::NotFound),
        }
    }

    async fn bring_back(&mut self, attempt: &mut Attempt<'_>) -> Result<Database, CoreError> {
        let Attempt { project, name, .. } = *attempt;
        may_change_services(attempt.caller, project.role).into_result()?;
        self.quotas.lock(&project.team.id).await?;
        let recovered = self.databases.recover(project, name).await?;
        let database = recovered.ok_or(CoreError::NotFound)?;
        attempt.changes = database.recovery();
        Ok(database)
    }

    async fn replace_access(
        &mut self,
        attempt: &mut Attempt<'_>,
        beneficiary: &Beneficiary,
        role: Option<&str>,
    ) -> Result<(), CoreError> {
        let Attempt { project, name, .. } = *attempt;
        may_change_services(attempt.caller, project.role).into_result()?;
        self.quotas.lock(&project.team.id).await?;
        for _ in 0..ATTEMPTS {
            let current = self.databases.find(project, name).await?;
            let current = current.ok_or(CoreError::NotFound)?;
            let mut items = current.access.items.clone();
            let found = items.iter().position(|access| access.is_of(beneficiary));
            let before = found.map(|position| items[position].role.clone());
            if before.as_deref() == role {
                attempt.changes.clear();
                return Ok(());
            }
            attempt.changes = vec![Change::between("/role", before.into(), role.into())];
            match (found, role) {
                (Some(position), Some(role)) => role.clone_into(&mut items[position].role),
                (Some(position), None) => drop(items.remove(position)),
                (None, Some(_)) if items.len() >= MOST_ACCESSES => {
                    let problem = format!("A service has at most {MOST_ACCESSES} accesses.");
                    return Err(CoreError::invalid("id", problem));
                }
                (None, Some(role)) => items.push(Access::new(beneficiary, role)),
                (None, None) => {}
            }
            let patch = DatabasePatch {
                access: Some(items),
                ..DatabasePatch::default()
            };
            if self.try_change(project, &current, &patch).await?.is_some() {
                return Ok(());
            }
        }
        Err(never_stops(name))
    }

    /// `None` when `current` is outdated.
    async fn try_change(
        &self,
        project: &Project,
        current: &Database,
        patch: &DatabasePatch,
    ) -> Result<Option<Database>, CoreError> {
        match self.databases.change(project, current, patch).await {
            Ok(database) => Ok(Some(database)),
            Err(ChangeFailure::Outdated) => Ok(None),
            Err(ChangeFailure::Gone) => Err(CoreError::NotFound),
            Err(ChangeFailure::Failed(cause)) => Err(cause),
        }
    }

    async fn record<T>(
        &mut self,
        attempt: Attempt<'_>,
        result: Result<T, CoreError>,
    ) -> Result<Decision<T>, CoreError> {
        let project = attempt.project;
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &attempt.caller.person,
            action: attempt.action,
            outcome: AuditOutcome::of(&result),
            organization: Some(&project.team.organization),
            team: Some(&project.team),
            project: Some(&ProjectRef {
                id: project.id.clone(),
                name: project.name.clone(),
            }),
            database: Some(attempt.name.as_str()),
            beneficiary: attempt.beneficiary,
            member: None,
            changes: &attempt.changes,
        };
        // The platform has already changed: this line remains if the entry cannot be written.
        tracing::info!(
            id = %entry.id, action = entry.action.as_str(), actor = %entry.actor.id,
            project = %project.id, service = %attempt.name, outcome = ?entry.outcome,
            "a service change ended"
        );
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }
}

fn never_stops(name: &Identifier) -> CoreError {
    CoreError::Unavailable(format!("the database {name} never stopped changing"))
}
