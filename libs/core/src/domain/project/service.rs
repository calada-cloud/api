use calada_common::{CoreError, TakenBy};
use uuid::Uuid;

use super::{
    CreateProject, is_reserved, may_create,
    ports::{Holder, ProjectRepository},
};
use crate::domain::{
    audit::{AuditOutcome, Change, ports::AuditRepository},
    creation::{
        CreationOutcome, Decision, PendingCreation, ProjectRef, Subject, ports::CreationRepository,
    },
    directory::ports::IdentifierRepository,
    identifier::{DisplayName, Identified, Identifier, Identifiers},
    organization::ports::OrganizationRepository,
    person::Caller,
    quota::{check_growth, ports::QuotaRepository},
    resources::Resources,
    service,
    team::Role,
};

pub struct ReservedProject {
    pub creation: PendingCreation,
    pub role: Option<Role>,
}

pub struct ProjectService<O, Q, C, I, A> {
    pub organizations: O,
    pub quotas: Q,
    pub creations: C,
    pub identifiers: I,
    pub audit: A,
    pub quota: Resources,
}

impl<O, Q, C, I, A> ProjectService<O, Q, C, I, A>
where
    O: OrganizationRepository,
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
        let person = &caller.person.id;
        let found = self.organizations.find(&command.organization, person);
        let Some((organization, role)) = found.await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let mut creation = PendingCreation {
            id: Uuid::now_v7(),
            actor: caller.person.clone(),
            changes: vec![
                Change::set("/organization", organization.id.as_str()),
                Change::set("/name", command.name.as_str()),
            ],
            organization,
            project: ProjectRef {
                id: command.name.identifier().clone(),
                name: command.name.as_str().to_owned(),
            },
            subject: Subject::Project(self.quota),
        };
        let refusal = match may_create(caller, role).into_result() {
            Ok(()) => self.hold(&mut creation, &command.name).await?,
            Err(refusal) => Some(refusal),
        };
        let Some(refusal) = refusal else {
            let role = role.map(|_| Role::Owner);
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
        let organization = &creation.organization;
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

fn claim_project(identifiers: &Identifiers, name: &DisplayName) -> Result<Identifier, CoreError> {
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

pub struct SettlementService<O, P, Q, C, A> {
    pub organizations: O,
    pub projects: P,
    pub quotas: Q,
    pub creations: C,
    pub audit: A,
}

impl<O, P, Q, C, A> SettlementService<O, P, Q, C, A>
where
    O: OrganizationRepository,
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
                    Subject::Project(_) => name_taken(&creation.project.id),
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
        if let (AuditOutcome::Allowed, Subject::Project(quota)) = (&written, &creation.subject) {
            self.open(creation, *quota).await?;
        }
        self.audit.append(&creation.audit_entry(written)).await?;
        Ok(decision)
    }

    async fn open(
        &mut self,
        creation: &PendingCreation,
        quota: Resources,
    ) -> Result<(), CoreError> {
        let project = &creation.project.id;
        let actor = &creation.actor.id;
        self.projects.insert(creation).await?;
        self.quotas.set_limit(project, quota).await?;
        // The person may have left the organization since they asked.
        let organization = &creation.organization.id;
        let member = self.organizations.lock_member(organization, actor).await?;
        if member.is_some() {
            let holder = Holder::Person(actor);
            self.projects
                .set_role(project, holder, Some(Role::Owner))
                .await?;
        }
        Ok(())
    }
}

fn name_taken(project: &Identifier) -> CoreError {
    let message = format!("A project already uses the identifier {project}.");
    CoreError::NameTaken(TakenBy::Project, message)
}
