use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{Backup, CreateDatabase, RestoreFrom, name_taken, ports::Databases};
use crate::domain::{
    audit::{AuditOutcome, ports::AuditRepository},
    creation::{
        Decision, PendingCreation, PendingDatabase, ProjectRef, Subject, ports::CreationRepository,
    },
    identifier::Identifier,
    person::Caller,
    project::{Project, ports::ProjectRepository},
    quota::{ports::QuotaRepository, usage::TeamUsage},
    resources::Resources,
    team::may_change_services,
};

pub struct ReservedDatabase {
    pub creation: PendingCreation,
    pub project: Project,
}

pub struct ServiceCreation<'a, P, Q, C, A, D> {
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
    pub databases: &'a D,
}

impl<P, Q, C, A, D> ServiceCreation<'_, P, Q, C, A, D>
where
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
    D: Databases,
{
    /// Decides, and reserves the name and the resources. A refusal is written to the audit log in
    /// the same transaction.
    pub async fn reserve(
        mut self,
        caller: &Caller,
        project: &Identifier,
        command: &CreateDatabase,
    ) -> Result<Decision<ReservedDatabase>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let creation = PendingCreation {
            id: Uuid::now_v7(),
            actor: caller.person.clone(),
            team: project.team.clone(),
            project: ProjectRef {
                id: project.id.clone(),
                name: project.name.clone(),
            },
            subject: Subject::Database(PendingDatabase {
                name: command.name.clone(),
                total: command.total(),
                restored: command.restore_from.is_some(),
            }),
            changes: command.changes(),
        };
        let decision = match may_change_services(caller, project.role).into_result() {
            Ok(()) => self.reserve_resources(&project, command, &creation).await,
            refusal => refusal,
        };
        let Err(error) = decision else {
            return Ok(Decision::Allowed(ReservedDatabase { creation, project }));
        };
        let outcome = AuditOutcome::of(&Err::<(), _>(error.clone()));
        self.audit.append(&creation.audit_entry(outcome)).await?;
        Ok(Decision::Refused(error))
    }

    async fn reserve_resources(
        &mut self,
        project: &Project,
        command: &CreateDatabase,
        creation: &PendingCreation,
    ) -> Result<(), CoreError> {
        let team = &project.team;
        let limits = self.quotas.lock(&team.id).await?;
        let usage = TeamUsage::read(
            &team.id,
            &mut self.creations,
            &mut self.projects,
            self.databases,
        )
        .await?;
        if let Some(source) = &command.restore_from {
            may_be_copied(&usage, &project.id, source, &command.version)?;
        }
        let name = &command.name;
        if usage.find(&project.id, name).is_some() || usage.is_pending(&project.id, name) {
            return Err(name_taken(name));
        }
        if usage.find_deleted(&project.id, name).is_some() {
            let message = format!("A deleted service still uses the name {name}.");
            return Err(CoreError::NameTaken(TakenBy::DeletedService, message));
        }
        limits.check(team, usage.total(), Resources::default(), command.total())?;
        if !self.creations.insert(creation).await? {
            return Err(name_taken(&command.name));
        }
        Ok(())
    }
}

fn may_be_copied(
    usage: &TeamUsage,
    project: &Identifier,
    restore: &RestoreFrom,
    version: &str,
) -> Result<(), CoreError> {
    let name = &restore.name;
    let source = usage.find(project, name).ok_or(CoreError::NotFound)?;
    if source.version != version {
        let problem = format!(
            "A copy has the version of its source: use \"{}\".",
            source.version
        );
        return Err(CoreError::invalid("/version", problem));
    }
    match (&source.backup, restore.at) {
        (Backup::Confirmed(_), None) => Ok(()),
        (Backup::Confirmed(last), Some(at)) if *last <= at => Ok(()),
        (_, Some(_)) => Err(CoreError::BackupMissing(format!(
            "{name} has no confirmed backup at or before this time."
        ))),
        (_, None) => Err(CoreError::BackupMissing(format!(
            "{name} has no confirmed backup."
        ))),
    }
}
