use calada_common::CoreError;

use super::ports::TeamRepository;
use crate::domain::{
    audit::{AuditAction, AuditOutcome, Change, MembershipChange, ports::AuditRepository},
    creation::Decision,
    identifier::Identifier,
    organization::{may_manage_teams, ports::OrganizationRepository},
    person::{Caller, PersonId, ports::PersonRepository},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Membership {
    In,
    Out,
}

pub struct TeamMembership<O, T, P, A> {
    pub organizations: O,
    pub teams: T,
    pub people: P,
    pub audit: A,
}

impl<O, T, P, A> TeamMembership<O, T, P, A>
where
    O: OrganizationRepository,
    T: TeamRepository,
    P: PersonRepository,
    A: AuditRepository,
{
    pub async fn set(
        mut self,
        caller: &Caller,
        team: &Identifier,
        person: &PersonId,
        membership: Membership,
    ) -> Result<Decision<()>, CoreError> {
        let Some(team) = self.teams.find(team).await? else {
            return Ok(Decision::Refused(CoreError::NotFound));
        };
        let organization = &team.organization;
        let found = self.organizations.find(&organization.id, &caller.person.id);
        let role = found.await?.and_then(|(_, role)| role);
        let result = may_manage_teams(caller, role).into_result();
        if result.is_ok() {
            self.teams.lock(&team.id).await?;
            let joined = self.organizations.lock_member(&organization.id, person);
            match (membership, joined.await?) {
                (Membership::In, Some(_)) => self.teams.add_member(&team.id, person).await?,
                (Membership::In, None) => return Ok(Decision::Refused(CoreError::NotFound)),
                (Membership::Out, _) => self.teams.remove_member(&team.id, person).await?,
            }
        }
        let change = MembershipChange {
            actor: &caller.person,
            organization,
            member: &self.people.named(person).await?,
        };
        let action = match membership {
            Membership::In => AuditAction::MemberSet,
            Membership::Out => AuditAction::MemberRemove,
        };
        let entry = change.entry(action, Some(&team), AuditOutcome::of(&result), &[]);
        self.audit.append(&entry).await?;
        Ok(Decision::from(result))
    }
}

pub(crate) fn role_changes(before: Option<&str>, after: Option<&str>) -> Vec<Change> {
    match before == after {
        true => Vec::new(),
        false => vec![Change::between("/role", before.into(), after.into())],
    }
}
