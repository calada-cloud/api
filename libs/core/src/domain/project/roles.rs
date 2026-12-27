use calada_common::CoreError;
use uuid::Uuid;

use super::{
    Project, may_manage,
    ports::{Holder, ProjectRepository},
};
use crate::domain::{
    audit::{AuditAction, AuditEntry, AuditOutcome, Change, ports::AuditRepository},
    creation::{Decision, ProjectRef},
    identifier::Identifier,
    organization::ports::OrganizationRepository,
    person::{Caller, Person, PersonId, ports::PersonRepository},
    team::{Organization, Role, Team, ports::TeamRepository, service::role_changes},
};

pub struct ProjectRoles<O, T, P, R, A> {
    pub organizations: O,
    pub teams: T,
    pub people: P,
    pub projects: R,
    pub audit: A,
}

impl<O, T, P, R, A> ProjectRoles<O, T, P, R, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    P: PersonRepository,
    R: ProjectRepository,
    A: AuditRepository,
{
    /// Without a role, the one of the person is removed.
    pub async fn set_person(
        mut self,
        caller: &Caller,
        project: &Identifier,
        person: &PersonId,
        role: Option<Role>,
    ) -> Result<Decision<()>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let member = self.people.named(person).await?;
        if let Err(refusal) = may_manage(caller, project.role).into_result() {
            let change = RoleChange::new(caller, &project, None, Some(&member), role);
            return self.refuse(change, refusal).await;
        }
        self.projects.lock(&project.id).await?;
        let organization = &project.organization.id;
        // Always in the same order: two owners may change each other's role on two projects at once.
        let mut both = [&caller.person.id, person];
        both.sort();
        let mut joined = None;
        for id in both {
            let locked = self.organizations.lock_member(organization, id).await?;
            if id == person {
                joined = locked;
            }
        }
        let change = RoleChange::new(caller, &project, None, Some(&member), role);
        if let Err(refusal) = self.still_manages(caller, &project.id).await? {
            return self.refuse(change, refusal).await;
        }
        if role.is_some() && joined.is_none() {
            return Ok(Decision::Refused(CoreError::NotFound));
        }
        self.replace(change, Holder::Person(person)).await
    }

    /// Without a role, the one of the team is removed.
    pub async fn set_team(
        mut self,
        caller: &Caller,
        project: &Identifier,
        team: &Identifier,
        role: Option<Role>,
    ) -> Result<Decision<()>, CoreError> {
        let Some(project) = self.projects.find(project, &caller.person.id).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let found = self.teams.find(team).await?;
        let found = found.filter(|team| team.organization == project.organization);
        if let Err(refusal) = may_manage(caller, project.role).into_result() {
            let change = RoleChange::new(caller, &project, found.as_ref(), None, role);
            return self.refuse(change, refusal).await;
        }
        let Some(team) = found else {
            return Ok(match role {
                Some(_) => Decision::Refused(CoreError::NotFound),
                None => Decision::Allowed(()),
            });
        };
        self.projects.lock(&project.id).await?;
        self.teams.lock(&team.id).await?;
        let organization = &project.organization.id;
        self.organizations
            .lock_member(organization, &caller.person.id)
            .await?;
        let change = RoleChange::new(caller, &project, Some(&team), None, role);
        if let Err(refusal) = self.still_manages(caller, &project.id).await? {
            return self.refuse(change, refusal).await;
        }
        self.replace(change, Holder::Team(&team.id)).await
    }

    /// Reads the role of the caller again, once the project and their membership are locked: it may have
    /// been removed in the meantime.
    async fn still_manages(
        &mut self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Result<(), CoreError>, CoreError> {
        self.projects.lock_team_roles(project).await?;
        let found = self.projects.find(project, &caller.person.id).await?;
        let role = found.and_then(|project| project.role);
        Ok(may_manage(caller, role).into_result())
    }

    async fn replace(
        &mut self,
        change: RoleChange<'_>,
        holder: Holder<'_>,
    ) -> Result<Decision<()>, CoreError> {
        let project = &change.project.id;
        let before = self.projects.set_role(project, holder, change.role).await?;
        let changes = role_changes(before.map(Role::as_str), change.role.map(Role::as_str));
        let entry = change.entry(AuditOutcome::Allowed, &changes);
        self.audit.append(&entry).await?;
        Ok(Decision::Allowed(()))
    }

    async fn refuse(
        &mut self,
        change: RoleChange<'_>,
        refusal: CoreError,
    ) -> Result<Decision<()>, CoreError> {
        let changes = role_changes(None, change.role.map(Role::as_str));
        let entry = change.entry(AuditOutcome::Refused(refusal.clone()), &changes);
        self.audit.append(&entry).await?;
        Ok(Decision::Refused(refusal))
    }
}

struct RoleChange<'a> {
    actor: &'a Person,
    organization: &'a Organization,
    project: ProjectRef,
    team: Option<&'a Team>,
    member: Option<&'a Person>,
    role: Option<Role>,
}

impl<'a> RoleChange<'a> {
    fn new(
        caller: &'a Caller,
        project: &'a Project,
        team: Option<&'a Team>,
        member: Option<&'a Person>,
        role: Option<Role>,
    ) -> Self {
        Self {
            actor: &caller.person,
            organization: &project.organization,
            project: project.reference(),
            team,
            member,
            role,
        }
    }

    fn entry<'b>(&'b self, outcome: AuditOutcome, changes: &'b [Change]) -> AuditEntry<'b> {
        AuditEntry {
            id: Uuid::now_v7(),
            actor: self.actor,
            action: match self.role {
                Some(_) => AuditAction::ProjectRoleSet,
                None => AuditAction::ProjectRoleRemove,
            },
            outcome,
            organization: Some(self.organization),
            team: self.team,
            project: Some(&self.project),
            database: None,
            beneficiary: None,
            member: self.member,
            changes,
        }
    }
}
