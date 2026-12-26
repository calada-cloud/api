pub mod ports;
pub mod service;

use thiserror::Error;

use super::{
    person::{Caller, Person, PersonId},
    team::{Access, Organization},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrganizationRole {
    Owner,
    Member,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizationMember {
    pub person: Person,
    pub role: OrganizationRole,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizationDetails {
    pub organization: Organization,
    pub role: Option<OrganizationRole>,
    pub members: Vec<OrganizationMember>,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("the role is owner or member, not {0:?}")]
pub struct InvalidOrganizationRole(String);

impl OrganizationRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
        }
    }
}

impl TryFrom<String> for OrganizationRole {
    type Error = InvalidOrganizationRole;

    fn try_from(role: String) -> Result<Self, Self::Error> {
        [Self::Owner, Self::Member]
            .into_iter()
            .find(|known| known.as_str() == role)
            .ok_or(InvalidOrganizationRole(role))
    }
}

pub fn may_read_audit(caller: &Caller, role: Option<OrganizationRole>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(OrganizationRole::Owner) => Access::Granted,
        Some(OrganizationRole::Member) => Access::Forbidden,
        None => Access::Hidden,
    }
}

pub fn may_change_members(
    caller: &Caller,
    role: Option<OrganizationRole>,
    target: &PersonId,
) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(OrganizationRole::Owner) if caller.person.id != *target => Access::Granted,
        Some(OrganizationRole::Owner | OrganizationRole::Member) => Access::Forbidden,
        None => Access::Hidden,
    }
}

pub fn may_list_quotas(caller: &Caller) -> Access {
    match caller.infra {
        true => Access::Granted,
        false => Access::Forbidden,
    }
}

pub fn may_change_quota(caller: &Caller, role: Option<OrganizationRole>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(OrganizationRole::Owner | OrganizationRole::Member) => Access::Forbidden,
        None => Access::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::person::InfraTeam;

    fn id(id: &str) -> PersonId {
        PersonId::try_from(id.to_owned()).unwrap()
    }

    #[test]
    fn owners_change_the_members_except_themselves() {
        use OrganizationRole::{Member, Owner};
        for (infra, role, target, expected) in [
            (true, None, "olivia", Access::Granted),
            (false, Some(Owner), "lea", Access::Granted),
            (false, Some(Owner), "olivia", Access::Forbidden),
            (false, Some(Member), "lea", Access::Forbidden),
            (false, None, "lea", Access::Hidden),
        ] {
            let person = Person {
                id: id("olivia"),
                name: "Olivia Roux".into(),
            };
            let team = infra.then(|| person.id.clone());
            let caller = InfraTeam::from_iter(team).identify(person);
            let access = may_change_members(&caller, role, &id(target));
            assert_eq!(access, expected, "{infra} {role:?} {target}");
        }
    }
}
