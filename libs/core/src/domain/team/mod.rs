pub mod lifecycle;
pub mod ports;
pub mod service;

use calada_common::CoreError;
use thiserror::Error;

use super::{
    creation::ProjectRef,
    identifier::Identifier,
    organization::OrganizationRole,
    person::{Caller, Person},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organization {
    pub id: Identifier,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    pub id: Identifier,
    pub name: String,
    pub organization: Organization,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub person: Person,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamDetails {
    pub team: Team,
    pub projects: Vec<ProjectRef>,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Developer,
    Viewer,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("the role is owner, developer or viewer, not {0:?}")]
pub struct InvalidRole(String);

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Developer => "developer",
            Self::Viewer => "viewer",
        }
    }
}

impl TryFrom<String> for Role {
    type Error = InvalidRole;

    fn try_from(role: String) -> Result<Self, Self::Error> {
        [Self::Owner, Self::Developer, Self::Viewer]
            .into_iter()
            .find(|known| known.as_str() == role)
            .ok_or(InvalidRole(role))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Granted,
    Forbidden,
    Hidden,
}

impl Access {
    pub fn into_result(self) -> Result<(), CoreError> {
        match self {
            Self::Granted => Ok(()),
            Self::Forbidden => Err(CoreError::Forbidden),
            Self::Hidden => Err(CoreError::Hidden),
        }
    }
}

pub fn may_create_projects(caller: &Caller, role: Option<Role>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(Role::Owner) => Access::Granted,
        Some(Role::Developer | Role::Viewer) => Access::Forbidden,
        None => Access::Hidden,
    }
}

pub fn may_change_quotas(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    match (role, organization_role) {
        _ if caller.infra => Access::Granted,
        (_, Some(OrganizationRole::Owner)) => Access::Granted,
        (Some(_), _) | (None, Some(OrganizationRole::Member)) => Access::Forbidden,
        (None, None) => Access::Hidden,
    }
}

pub fn may_delete_team(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    match (role, organization_role) {
        _ if caller.infra => Access::Granted,
        (_, Some(OrganizationRole::Owner)) => Access::Granted,
        (Some(_), _) | (None, Some(OrganizationRole::Member)) => Access::Forbidden,
        (None, None) => Access::Hidden,
    }
}

pub fn may_change_members(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    match (role, organization_role) {
        _ if caller.infra => Access::Granted,
        (Some(Role::Owner), _) | (_, Some(OrganizationRole::Owner)) => Access::Granted,
        (Some(_), _) | (None, Some(OrganizationRole::Member)) => Access::Forbidden,
        (None, None) => Access::Hidden,
    }
}

pub fn check_owner_remains(
    current: Option<Role>,
    next: Option<Role>,
    another_owner: bool,
) -> Result<(), CoreError> {
    let steps_down = current == Some(Role::Owner) && next != Some(Role::Owner);
    match steps_down && !another_owner {
        true => Err(CoreError::LastOwner),
        false => Ok(()),
    }
}

pub fn may_change_services(caller: &Caller, role: Option<Role>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(Role::Owner | Role::Developer) => Access::Granted,
        Some(Role::Viewer) => Access::Forbidden,
        None => Access::Hidden,
    }
}

pub fn may_see_organization(caller: &Caller, role: Option<OrganizationRole>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(OrganizationRole::Owner | OrganizationRole::Member) => Access::Granted,
        None => Access::Hidden,
    }
}

pub fn may_list_teams(caller: &Caller) -> Access {
    match caller.infra {
        true => Access::Granted,
        false => Access::Forbidden,
    }
}

pub fn may_see_team(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    match (role, organization_role) {
        _ if caller.infra => Access::Granted,
        (Some(_), _) | (None, Some(OrganizationRole::Owner)) => Access::Granted,
        (None, Some(OrganizationRole::Member) | None) => Access::Hidden,
    }
}

pub fn may_see_quotas(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    may_see_team(caller, role, organization_role)
}

pub fn may_list_people(caller: &Caller, owns_a_team_or_an_organization: bool) -> Access {
    match caller.infra || owns_a_team_or_an_organization {
        true => Access::Granted,
        false => Access::Forbidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::person::{InfraTeam, PersonId};

    fn caller(infra: bool) -> Caller {
        let person = Person {
            id: PersonId::try_from("karim".to_owned()).unwrap(),
            name: "Karim Haddad".into(),
        };
        let team = infra.then(|| person.id.clone());
        InfraTeam::from_iter(team).identify(person)
    }

    #[test]
    fn only_owners_and_the_infra_team_change_members() {
        use OrganizationRole as Org;
        for (infra, role, organization_role, expected) in [
            (true, None, None, Access::Granted),
            (false, Some(Role::Owner), Some(Org::Member), Access::Granted),
            (false, None, Some(Org::Owner), Access::Granted),
            (false, Some(Role::Viewer), Some(Org::Owner), Access::Granted),
            (
                false,
                Some(Role::Developer),
                Some(Org::Member),
                Access::Forbidden,
            ),
            (false, Some(Role::Viewer), None, Access::Forbidden),
            (false, None, Some(Org::Member), Access::Forbidden),
            (false, None, None, Access::Hidden),
        ] {
            let access = may_change_members(&caller(infra), role, organization_role);
            assert_eq!(access, expected, "{infra} {role:?} {organization_role:?}");
        }
    }

    #[test]
    fn only_owners_of_the_organization_and_the_infra_team_delete_a_team() {
        use OrganizationRole as Org;
        for (infra, role, organization_role, expected) in [
            (true, None, None, Access::Granted),
            (false, None, Some(Org::Owner), Access::Granted),
            (
                false,
                Some(Role::Owner),
                Some(Org::Member),
                Access::Forbidden,
            ),
            (false, Some(Role::Viewer), None, Access::Forbidden),
            (false, None, Some(Org::Member), Access::Forbidden),
            (false, None, None, Access::Hidden),
        ] {
            let access = may_delete_team(&caller(infra), role, organization_role);
            assert_eq!(access, expected, "{infra} {role:?} {organization_role:?}");
        }
    }

    #[test]
    fn the_last_owner_neither_leaves_nor_steps_down() {
        let owner = Some(Role::Owner);
        for next in [None, Some(Role::Developer), Some(Role::Viewer)] {
            assert_eq!(
                check_owner_remains(owner, next, false),
                Err(CoreError::LastOwner)
            );
            assert_eq!(check_owner_remains(owner, next, true), Ok(()));
        }
        assert_eq!(check_owner_remains(owner, owner, false), Ok(()));
        assert_eq!(check_owner_remains(Some(Role::Viewer), None, false), Ok(()));
        assert_eq!(check_owner_remains(None, None, false), Ok(()));
    }
}
