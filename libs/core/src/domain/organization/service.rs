use calada_common::CoreError;
use uuid::Uuid;

use super::{OrganizationRole, may_change_members, ports::OrganizationRepository};
use crate::domain::{
    audit::{
        AuditAction, AuditEntry, AuditOutcome, AuditedBeneficiary, Change, MembershipChange,
        ports::AuditRepository,
    },
    creation::Decision,
    identifier::Identifier,
    person::{Caller, Person, PersonId, ports::PersonRepository},
    project::{
        Project,
        ports::{Holder, ProjectRepository},
    },
    service::{
        Database, DatabasePatch,
        access::{Beneficiary, BeneficiaryKind},
        ports::{ChangeFailure, Databases},
    },
    team::{Access, Organization, ports::TeamRepository, service::role_changes},
};

const ATTEMPTS: usize = 5;

pub struct OrganizationMembership<'a, O, T, P, R, A, D> {
    pub organizations: O,
    pub teams: T,
    pub people: P,
    pub projects: R,
    pub audit: A,
    pub databases: &'a D,
}

struct Target {
    organization: Organization,
    member: Person,
    access: Access,
}

struct Departure<'a> {
    change: MembershipChange<'a>,
    beneficiary: Beneficiary,
}

impl<O, T, P, R, A, D> OrganizationMembership<'_, O, T, P, R, A, D>
where
    O: OrganizationRepository,
    T: TeamRepository,
    P: PersonRepository,
    R: ProjectRepository,
    A: AuditRepository,
    D: Databases,
{
    pub async fn set_role(
        mut self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
        role: OrganizationRole,
    ) -> Result<Decision<()>, CoreError> {
        let target = match self.target(caller, organization, person).await? {
            Ok(target) => target,
            Err(refusal) => return Ok(Decision::Refused(refusal)),
        };
        let mut changes = vec![Change::set("/role", role.as_str())];
        let result = target.access.into_result();
        if result.is_ok() {
            let organization = &target.organization.id;
            let current = self.organizations.lock_member(organization, person).await?;
            let before = current.map(OrganizationRole::as_str);
            if current.is_none() {
                return Ok(Decision::Refused(CoreError::NotFound));
            }
            changes = role_changes(before, Some(role.as_str()));
            self.organizations
                .set_member(organization, person, role)
                .await?;
        }
        let change = MembershipChange {
            actor: &caller.person,
            organization: &target.organization,
            member: &target.member,
        };
        let action = AuditAction::OrganizationMemberSet;
        let entry = change.entry(action, None, AuditOutcome::of(&result), &changes);
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    pub async fn remove(
        mut self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Decision<()>, CoreError> {
        let target = match self.target(caller, organization, person).await? {
            Ok(target) => target,
            Err(refusal) => return Ok(Decision::Refused(refusal)),
        };
        let beneficiary = Beneficiary::new(BeneficiaryKind::User, person.to_string())
            .map_err(|problem| CoreError::Internal(problem.to_string()))?;
        let departure = Departure {
            change: MembershipChange {
                actor: &caller.person,
                organization: &target.organization,
                member: &target.member,
            },
            beneficiary,
        };
        let mut changes = Vec::new();
        let result = match target.access.into_result() {
            Ok(()) => self.leave(&departure, &mut changes).await?,
            Err(refusal) => Err(refusal),
        };
        let action = AuditAction::OrganizationMemberRemove;
        let outcome = AuditOutcome::of(&result);
        let entry = departure.change.entry(action, None, outcome, &changes);
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    async fn target(
        &mut self,
        caller: &Caller,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Result<Target, CoreError>, CoreError> {
        let found = self
            .organizations
            .find(organization, &caller.person.id)
            .await?;
        let Some((organization, role)) = found else {
            return Ok(Err(CoreError::NotFound));
        };
        let access = may_change_members(caller, role, person);
        let member = self.people.named(person).await?;
        Ok(Ok(Target {
            organization,
            member,
            access,
        }))
    }

    async fn leave(
        &mut self,
        departure: &Departure<'_>,
        changes: &mut Vec<Change>,
    ) -> Result<Result<(), CoreError>, CoreError> {
        let organization = &departure.change.organization.id;
        let person = &departure.change.member.id;
        let current = self.organizations.lock_member(organization, person).await?;
        let mut projects = self.projects.every().await?;
        projects.retain(|project| project.organization.id == *organization);
        if let Err(cause) = self.revoke_accesses(departure, &projects).await? {
            return Ok(Err(cause));
        }
        let teams = self.teams.remove_from_every_team(organization, person);
        for team in teams.await? {
            let action = AuditAction::MemberRemove;
            let entry = departure
                .change
                .entry(action, Some(&team), AuditOutcome::Allowed, &[]);
            self.audit.append(&entry).await?;
        }
        let roles = self
            .projects
            .remove_roles(organization, Holder::Person(person));
        for (project, role) in roles.await? {
            let changes = role_changes(Some(role.as_str()), None);
            let action = AuditAction::ProjectRoleRemove;
            let entry = AuditEntry {
                project: Some(&project),
                ..departure
                    .change
                    .entry(action, None, AuditOutcome::Allowed, &changes)
            };
            self.audit.append(&entry).await?;
        }
        if current.is_some() {
            self.organizations
                .remove_member(organization, person)
                .await?;
        }
        *changes = role_changes(current.map(OrganizationRole::as_str), None);
        Ok(Ok(()))
    }

    async fn revoke_accesses(
        &mut self,
        departure: &Departure<'_>,
        projects: &[Project],
    ) -> Result<Result<(), CoreError>, CoreError> {
        for _ in 0..ATTEMPTS {
            let databases = match self.databases.list(projects).await {
                Ok(databases) => databases,
                Err(cause) => return Ok(Err(cause)),
            };
            let mut outdated = false;
            for database in &databases {
                let Some((patch, role)) = without(database, &departure.beneficiary) else {
                    continue;
                };
                let Some(project) = projects.iter().find(|found| found.id == database.project)
                else {
                    continue;
                };
                let result = match self.databases.change(project, database, &patch).await {
                    Ok(_) => Ok(()),
                    Err(ChangeFailure::Outdated) => {
                        outdated = true;
                        continue;
                    }
                    Err(ChangeFailure::Gone) => continue,
                    Err(ChangeFailure::Failed(cause)) => Err(cause),
                };
                self.record_revocation(departure, project, &database.name, role, &result)
                    .await?;
                if result.is_err() {
                    return Ok(result);
                }
            }
            if !outdated {
                return Ok(Ok(()));
            }
        }
        let cause = "a database never stopped changing".to_owned();
        Ok(Err(CoreError::Unavailable(cause)))
    }

    async fn record_revocation(
        &mut self,
        departure: &Departure<'_>,
        project: &Project,
        database: &str,
        role: &str,
        result: &Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let member = departure.change.member;
        let changes = role_changes(Some(role), None);
        let entry = AuditEntry {
            id: Uuid::now_v7(),
            actor: departure.change.actor,
            action: AuditAction::AccessRevoke,
            outcome: AuditOutcome::of(result),
            organization: Some(&project.organization),
            team: None,
            project: Some(&project.reference()),
            database: Some(database),
            beneficiary: Some(AuditedBeneficiary {
                beneficiary: &departure.beneficiary,
                name: &member.name,
            }),
            member: None,
            changes: &changes,
        };
        tracing::info!(
            id = %entry.id, action = entry.action.as_str(), actor = %entry.actor.id,
            project = %project.id, service = %database, outcome = ?entry.outcome,
            "a service change ended"
        );
        self.audit.append(&entry).await
    }
}

fn without<'a>(
    database: &'a Database,
    beneficiary: &Beneficiary,
) -> Option<(DatabasePatch, &'a str)> {
    let items = &database.access.items;
    let role = &items.iter().find(|access| access.is_of(beneficiary))?.role;
    let kept = items.iter().filter(|access| !access.is_of(beneficiary));
    let patch = DatabasePatch {
        access: Some(kept.cloned().collect()),
        ..DatabasePatch::default()
    };
    Some((patch, role))
}
