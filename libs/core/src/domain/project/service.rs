use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{CreateProject, is_reserved, ports::ProjectRepository};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{CreationOutcome, Decision, PendingCreation, ProjectRef, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    team::{Access, Role, may_create_projects, ports::TeamRepository},
};

pub struct ReservedProject {
    pub creation: PendingCreation,
    pub role: Option<Role>,
}

pub struct ProjectService<T, P, C, A> {
    pub teams: T,
    pub projects: P,
    pub creations: C,
    pub audit: A,
}

impl<T, P, C, A> ProjectService<T, P, C, A>
where
    T: TeamRepository,
    P: ProjectRepository,
    C: CreationRepository,
    A: AuditRepository,
{
    /// Decides, and reserves the name. A refusal is written to the audit log in the same transaction.
    pub async fn reserve(
        mut self,
        caller: &Caller,
        command: CreateProject,
    ) -> Result<Decision<ReservedProject>, CoreError> {
        let found = self.teams.find(&command.team, &caller.person.id).await?;
        let Some((team, role)) = found else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let creation = PendingCreation {
            id: Uuid::now_v7(),
            actor: caller.person.clone(),
            changes: vec![
                Change::set("/team", team.id.as_str()),
                Change::set("/name", command.name.as_str()),
            ],
            team,
            project: ProjectRef {
                id: command.name.identifier().clone(),
                name: command.name.as_str().to_owned(),
            },
        };
        let refusal = match may_create_projects(caller, role) {
            Access::Granted => self.reserve_name(&creation).await?,
            Access::Forbidden => Some(CoreError::Forbidden),
            Access::Hidden => Some(CoreError::Hidden),
        };
        let Some(refusal) = refusal else {
            return Ok(Decision::Allowed(ReservedProject { creation, role }));
        };
        let outcome = AuditOutcome::Refused(refusal.clone());
        self.audit.append(&entry(&creation, outcome)).await?;
        Ok(Decision::Refused(refusal))
    }

    async fn reserve_name(
        &mut self,
        creation: &PendingCreation,
    ) -> Result<Option<CoreError>, CoreError> {
        let project = &creation.project.id;
        if is_reserved(project) || !self.creations.insert(creation).await? {
            return Ok(Some(name_taken(project)));
        }
        // Read after the insert, which waits for a creation of the same name that is ending.
        if self.projects.exists(project).await? {
            self.creations.remove(creation.id).await?;
            return Ok(Some(name_taken(project)));
        }
        Ok(None)
    }
}

pub struct SettlementService<P, C, A> {
    pub projects: P,
    pub creations: C,
    pub audit: A,
}

impl<P, C, A> SettlementService<P, C, A>
where
    P: ProjectRepository,
    C: CreationRepository,
    A: AuditRepository,
{
    pub async fn settle(
        mut self,
        creation: &PendingCreation,
        outcome: CreationOutcome,
    ) -> Result<Decision<()>, CoreError> {
        let (written, decision) = match outcome {
            CreationOutcome::Created => (AuditOutcome::Allowed, Decision::Allowed(())),
            CreationOutcome::Taken => {
                let taken = name_taken(&creation.project.id);
                (
                    AuditOutcome::Refused(taken.clone()),
                    Decision::Refused(taken),
                )
            }
            CreationOutcome::NotCreated(cause) => (
                AuditOutcome::Failed(cause.clone()),
                Decision::Refused(cause),
            ),
            CreationOutcome::Unknown(cause) => return Err(CoreError::Unavailable(cause)),
        };
        if !self.creations.remove(creation.id).await? {
            let project = &creation.project.id;
            let cause = format!("the creation of {project} was settled by another process");
            return Err(CoreError::Unavailable(cause));
        }
        if written == AuditOutcome::Allowed {
            self.projects.insert(creation).await?;
        }
        self.audit.append(&entry(creation, written)).await?;
        Ok(decision)
    }
}

fn entry(creation: &PendingCreation, outcome: AuditOutcome) -> AuditEntry<'_> {
    AuditEntry {
        id: creation.id,
        actor: &creation.actor,
        action: AuditAction::ProjectCreate,
        outcome,
        team: &creation.team,
        project: &creation.project,
        changes: &creation.changes,
    }
}

fn name_taken(project: &Identifier) -> CoreError {
    let message = format!("A project already uses the identifier {project}.");
    CoreError::NameTaken(TakenBy::Project, message)
}
