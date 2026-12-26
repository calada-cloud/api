use calada_common::CoreError;

use super::{Access, Role, Team, check_owner_remains, may_change_members, ports::TeamRepository};
use crate::domain::{
    audit::{AuditAction, AuditOutcome, Change, MembershipChange, ports::AuditRepository},
    creation::Decision,
    identifier::Identifier,
    organization::{OrganizationRole, ports::OrganizationRepository},
    person::{Caller, Person, PersonId, ports::PersonRepository},
};

pub struct TeamMembership<O, T, P, A> {
    pub organizations: O,
    pub teams: T,
    pub people: P,
    pub audit: A,
}

struct Target {
    team: Team,
    member: Person,
    access: Access,
}

impl<O, T, P, A> TeamMembership<O, T, P, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    P: PersonRepository,
    A: AuditRepository,
{
    pub async fn set_role(
        mut self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        role: Option<Role>,
    ) -> Result<Decision<()>, CoreError> {
        let target = match self.target(caller, team, person).await? {
            Ok(target) => target,
            Err(refusal) => return Ok(Decision::Refused(refusal)),
        };
        let action = match role {
            Some(_) => AuditAction::MemberSet,
            None => AuditAction::MemberRemove,
        };
        let change = MembershipChange {
            actor: &caller.person,
            organization: &target.team.organization,
            member: &target.member,
        };
        let mut changes = role
            .map(|role| Change::set("/role", role.as_str()))
            .into_iter()
            .collect::<Vec<_>>();
        let mut result = target.access.into_result();
        if result.is_ok() {
            self.teams.lock(&target.team.id).await?;
            let current = self.role_of(&target.team.id, person).await?;
            let another_owner = self.teams.has_other_owner(&target.team.id, person).await?;
            result = check_owner_remains(current, role, another_owner);
            changes = role_changes(current.map(Role::as_str), role.map(Role::as_str));
            if result.is_ok() {
                self.write(change, &target.team, current, role).await?;
            }
        }
        let outcome = AuditOutcome::of(&result);
        let entry = change.entry(action, Some(&target.team), outcome, &changes);
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }

    async fn target(
        &mut self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<Result<Target, CoreError>, CoreError> {
        let Some((team, role)) = self.teams.find(team, &caller.person.id).await? else {
            return Ok(Err(CoreError::NotFound));
        };
        let organization_role = self
            .organization_role(&team.organization.id, &caller.person.id)
            .await?;
        let access = may_change_members(caller, role, organization_role);
        if access == Access::Hidden {
            return Ok(Err(CoreError::Hidden));
        }
        let member = match self.people.find(person).await? {
            Some(member) => member,
            None if access == Access::Granted => return Ok(Err(CoreError::NotFound)),
            None => Person {
                id: person.clone(),
                name: person.to_string(),
            },
        };
        Ok(Ok(Target {
            team,
            member,
            access,
        }))
    }

    async fn organization_role(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> Result<Option<OrganizationRole>, CoreError> {
        let found = self.organizations.find(organization, person).await?;
        Ok(found.and_then(|(_, role)| role))
    }

    async fn role_of(
        &mut self,
        team: &Identifier,
        person: &PersonId,
    ) -> Result<Option<Role>, CoreError> {
        let found = self.teams.find(team, person).await?;
        Ok(found.and_then(|(_, role)| role))
    }

    async fn write(
        &mut self,
        change: MembershipChange<'_>,
        team: &Team,
        current: Option<Role>,
        role: Option<Role>,
    ) -> Result<(), CoreError> {
        let person = &change.member.id;
        let Some(role) = role else {
            if current.is_some() {
                self.teams.remove_member(&team.id, person).await?;
            }
            return Ok(());
        };
        join_organization(&mut self.organizations, &mut self.audit, change).await?;
        self.teams.set_member(&team.id, person, role).await
    }
}

pub(crate) async fn join_organization(
    organizations: &mut impl OrganizationRepository,
    audit: &mut impl AuditRepository,
    change: MembershipChange<'_>,
) -> Result<(), CoreError> {
    if organizations
        .join(&change.organization.id, &change.member.id)
        .await?
    {
        let changes = role_changes(None, Some(OrganizationRole::Member.as_str()));
        let action = AuditAction::OrganizationMemberSet;
        let entry = change.entry(action, None, AuditOutcome::Allowed, &changes);
        audit.append(&entry).await?;
    }
    Ok(())
}

pub(crate) fn role_changes(before: Option<&str>, after: Option<&str>) -> Vec<Change> {
    match before == after {
        true => Vec::new(),
        false => vec![Change::between("/role", before.into(), after.into())],
    }
}
