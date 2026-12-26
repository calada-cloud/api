use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{CreateProject, is_reserved, ports::ProjectRepository};
use crate::domain::{
    audit::{AuditOutcome, Change, MembershipChange, ports::AuditRepository},
    creation::{
        CreationOutcome, Decision, Founding, PendingCreation, ProjectRef, Subject,
        ports::CreationRepository,
    },
    directory::ports::IdentifierRepository,
    identifier::{DisplayName, Identified, Identifier, Identifiers},
    organization::ports::OrganizationRepository,
    person::Caller,
    quota::{check_growth, ports::QuotaRepository},
    resources::Resources,
    service,
    team::{Access, Role, may_create_projects, ports::TeamRepository, service::join_organization},
};

pub struct ReservedProject {
    pub creation: PendingCreation,
    pub role: Option<Role>,
}

pub struct ProjectService<T, Q, C, I, A> {
    pub teams: T,
    pub quotas: Q,
    pub creations: C,
    pub identifiers: I,
    pub audit: A,
    pub quota: Resources,
}

impl<T, Q, C, I, A> ProjectService<T, Q, C, I, A>
where
    T: TeamRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    I: IdentifierRepository,
    A: AuditRepository,
{
    /// Decides, and reserves the name and the quota. A refusal is written to the audit log in the same transaction.
    pub async fn reserve(
        mut self,
        caller: &Caller,
        command: CreateProject,
    ) -> Result<Decision<ReservedProject>, CoreError> {
        let found = self.teams.find(&command.team, &caller.person.id).await?;
        let Some((team, role)) = found else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut creation = PendingCreation {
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
            subject: Subject::Project(self.quota),
        };
        let refusal = match may_create_projects(caller, role) {
            Access::Granted => self.hold(&mut creation, &command.name).await?,
            Access::Forbidden => Some(CoreError::Forbidden),
            Access::Hidden => Some(CoreError::Hidden),
        };
        let Some(refusal) = refusal else {
            return Ok(Decision::Allowed(ReservedProject { creation, role }));
        };
        let outcome = AuditOutcome::Refused(refusal.clone());
        self.audit.append(&creation.audit_entry(outcome)).await?;
        Ok(Decision::Refused(refusal))
    }

    async fn hold(
        &mut self,
        creation: &mut PendingCreation,
        name: &DisplayName,
    ) -> Result<Option<CoreError>, CoreError> {
        let organization = &creation.team.organization;
        let shared = self.quotas.lock_organization(&organization.id).await?;
        let identifiers = self
            .identifiers
            .lock_identifiers(Identified::Project)
            .await?;
        creation.project.id = match claim_project(&identifiers, name) {
            Ok(project) => project,
            Err(refusal) => return Ok(Some(refusal)),
        };
        let given = self.quotas.given(&organization.id).await?;
        let holder = format!("The organization {}", organization.name);
        if let Err(refusal) = check_growth(self.quota, shared.minus(given), &holder) {
            return Ok(Some(refusal));
        }
        if !self.creations.insert(creation).await? {
            return Ok(Some(name_taken(&creation.project.id)));
        }
        Ok(None)
    }
}

pub(crate) fn claim_project(
    identifiers: &Identifiers,
    name: &DisplayName,
) -> Result<Identifier, CoreError> {
    let wanted = name.identifier();
    if is_reserved(wanted) || identifiers.is_taken(Identified::Project, name, None) {
        return Err(name_taken(wanted));
    }
    let project = identifiers.first_unused(name);
    match is_reserved(&project) {
        true => Err(name_taken(&project)),
        false => Ok(project),
    }
}

pub struct SettlementService<O, T, P, Q, C, A> {
    pub organizations: O,
    pub teams: T,
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
}

impl<O, T, P, Q, C, A> SettlementService<O, T, P, Q, C, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    P: ProjectRepository,
    Q: QuotaRepository,
    C: CreationRepository,
    A: AuditRepository,
{
    pub async fn settle(
        mut self,
        creation: &PendingCreation,
        outcome: CreationOutcome,
    ) -> Result<Decision<()>, CoreError> {
        let (written, decision) = match outcome {
            CreationOutcome::Created(()) => (AuditOutcome::Allowed, Decision::Allowed(())),
            CreationOutcome::Taken => {
                let taken = match &creation.subject {
                    Subject::Project(_) | Subject::Team(_) => name_taken(&creation.project.id),
                    Subject::Database(database) => service::name_taken(&database.name),
                };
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
            self.write(creation).await?;
        }
        self.audit.append(&creation.audit_entry(written)).await?;
        Ok(decision)
    }

    async fn write(&mut self, creation: &PendingCreation) -> Result<(), CoreError> {
        match &creation.subject {
            Subject::Project(quota) => self.open(creation, *quota).await,
            Subject::Team(founding) => self.found(creation, founding).await,
            Subject::Database(_) => Ok(()),
        }
    }

    async fn found(
        &mut self,
        creation: &PendingCreation,
        founding: &Founding,
    ) -> Result<(), CoreError> {
        let team = &creation.team;
        let owner = &founding.owner.id;
        self.teams.insert(team).await?;
        let change = MembershipChange {
            actor: &creation.actor,
            organization: &team.organization,
            member: &founding.owner,
        };
        join_organization(&mut self.organizations, &mut self.audit, change).await?;
        self.teams.set_member(&team.id, owner, Role::Owner).await?;
        self.open(creation, founding.quota).await
    }

    async fn open(
        &mut self,
        creation: &PendingCreation,
        quota: Resources,
    ) -> Result<(), CoreError> {
        self.projects.insert(creation).await?;
        self.quotas.set_limit(&creation.project.id, quota).await
    }
}

fn name_taken(project: &Identifier) -> CoreError {
    let message = format!("A project already uses the identifier {project}.");
    CoreError::NameTaken(TakenBy::Project, message)
}
