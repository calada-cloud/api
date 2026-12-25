use calada_common::CoreError;
use uuid::Uuid;

use super::{
    Database, DatabasePatch,
    ports::{ChangeFailure, Databases},
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ProjectRef, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    project::{Project, ports::ProjectRepository},
    quota::{ports::QuotaRepository, usage::TeamUsage},
    team::{Access, may_change_services},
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
        let mut changes = patch.requested();
        let result = match may_change_services(caller, project.role) {
            Access::Granted => self.patch(&project, name, patch, &mut changes).await,
            Access::Forbidden => Err(CoreError::Forbidden),
            Access::Hidden => Err(CoreError::Hidden),
        };
        let action = AuditAction::ServiceUpdate;
        self.record(caller, &project, name, action, &changes, &result)
            .await?;
        Ok(Decision::from(result))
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
        let mut changes = Vec::new();
        let result = match may_change_services(caller, project.role) {
            Access::Granted => self.remove(&project, name, &mut changes).await,
            Access::Forbidden => Err(CoreError::Forbidden),
            Access::Hidden => Err(CoreError::Hidden),
        };
        let action = AuditAction::ServiceDelete;
        self.record(caller, &project, name, action, &changes, &result)
            .await?;
        Ok(Decision::from(result))
    }

    async fn patch(
        &mut self,
        project: &Project,
        name: &Identifier,
        patch: &DatabasePatch,
        changes: &mut Vec<Change>,
    ) -> Result<Database, CoreError> {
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
            *changes = patch.changes(current);
            let resources = patch.resources.unwrap_or(current.resources);
            if resources.storage_mib < current.resources.storage_mib {
                return Err(CoreError::StorageShrink);
            }
            let total = resources.times(patch.copies.unwrap_or(current.copies));
            limits.check(team, usage.total(), current.total(), total)?;
            match self.databases.change(project, current, patch).await {
                Err(ChangeFailure::Outdated) => {}
                Err(ChangeFailure::Gone) => return Err(CoreError::NotFound),
                Err(ChangeFailure::Failed(cause)) => return Err(cause),
                Ok(database) => return Ok(database),
            }
        }
        let cause = format!("the database {name} never stopped changing");
        Err(CoreError::Unavailable(cause))
    }

    async fn remove(
        &mut self,
        project: &Project,
        name: &Identifier,
        changes: &mut Vec<Change>,
    ) -> Result<(), CoreError> {
        self.quotas.lock(&project.team.id).await?;
        let current = self.databases.find(project, name).await?;
        *changes = current.ok_or(CoreError::NotFound)?.removal();
        match self.databases.delete(project, name).await? {
            true => Ok(()),
            false => Err(CoreError::NotFound),
        }
    }

    async fn record<T>(
        &mut self,
        caller: &Caller,
        project: &Project,
        name: &Identifier,
        action: AuditAction,
        changes: &[Change],
        result: &Result<T, CoreError>,
    ) -> Result<(), CoreError> {
        let id = Uuid::now_v7();
        let entry = AuditEntry {
            id,
            actor: &caller.person,
            action,
            outcome: AuditOutcome::of(result),
            team: &project.team,
            project: &ProjectRef {
                id: project.id.clone(),
                name: project.name.clone(),
            },
            database: Some(name),
            changes,
        };
        // The platform has already changed: this line remains if the entry cannot be written.
        tracing::info!(
            %id, action = action.as_str(), actor = %caller.person.id, project = %project.id,
            service = %name, outcome = ?entry.outcome, "a service change ended"
        );
        self.audit.append(&entry).await
    }
}
