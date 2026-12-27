use calada_common::CoreError;
use uuid::Uuid;

use super::{Project, may_manage, ports::ProjectRepository};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, ports::AuditRepository},
    creation::{Decision, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    quota::ports::QuotaRepository,
    service::ports::Databases,
};

pub struct ProjectDeletion<'a, P, Q, C, A, D> {
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub databases: &'a D,
}

impl<P, Q, C, A, D> ProjectDeletion<'_, P, Q, C, A, D>
where
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    D: Databases,
{
    pub async fn delete(
        mut self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Decision<()>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let result = match may_manage(caller, project.role).into_result() {
            Ok(()) => self.remove(&project).await,
            Err(refusal) => Err(refusal),
        };
        if result == Err(CoreError::NotFound) {
            return Ok(Decision::Refused(CoreError::NotFound));
        }
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: &caller.person,
            action: AuditAction::ProjectDelete,
            outcome: AuditOutcome::of(&result),
            organization: Some(&project.organization),
            team: None,
            project: Some(&project.reference()),
            database: None,
            beneficiary: None,
            member: None,
            changes: &[],
        };
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    async fn remove(&mut self, project: &Project) -> Result<(), CoreError> {
        let organization = &project.organization.id;
        self.quotas.lock_organization(organization).await?;
        // No service can be reserved any more: once none is pending, the inventory is complete.
        self.quotas.lock(&project.id).await?;
        self.projects.lock(&project.id).await?;
        let pending = self.creations.databases_of(&project.id).await?;
        let inventory = self
            .databases
            .inventory(std::slice::from_ref(project))
            .await?;
        let empty =
            pending.is_empty() && inventory.databases.is_empty() && inventory.deleted.is_empty();
        if !empty {
            let message = "This project still has a service.";
            return Err(CoreError::NotEmpty(message.to_owned()));
        }
        self.quotas.delete(&project.id).await?;
        self.projects.delete(&project.id).await
    }
}
