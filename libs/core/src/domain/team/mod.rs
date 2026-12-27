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
pub struct TeamDetails {
    pub team: Team,
    pub members: Vec<Person>,
    pub projects: Vec<(ProjectRef, Role)>,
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

pub fn may_change_quotas(
    caller: &Caller,
    role: Option<Role>,
    organization_role: Option<OrganizationRole>,
) -> Access {
    match (role, organization_role) {
        _ if caller.infra => Access::Granted,
        (_, Some(OrganizationRole::Owner)) => Access::Granted,
        (Some(_), _) => Access::Forbidden,
        (None, _) => Access::Hidden,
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
    fn owners_and_developers_change_services() {
        for (infra, role, expected) in [
            (true, None, Access::Granted),
            (false, Some(Role::Owner), Access::Granted),
            (false, Some(Role::Developer), Access::Granted),
            (false, Some(Role::Viewer), Access::Forbidden),
            (false, None, Access::Hidden),
        ] {
            let access = may_change_services(&caller(infra), role);
            assert_eq!(access, expected, "{infra} {role:?}");
        }
    }

    #[test]
    fn only_owners_of_the_organization_and_the_infra_team_change_quotas() {
        use OrganizationRole as Org;
        for (infra, role, organization_role, expected) in [
            (true, None, None, Access::Granted),
            (false, Some(Role::Owner), Some(Org::Owner), Access::Granted),
            (
                false,
                Some(Role::Owner),
                Some(Org::Member),
                Access::Forbidden,
            ),
            (false, None, Some(Org::Member), Access::Hidden),
            (false, None, None, Access::Hidden),
        ] {
            let access = may_change_quotas(&caller(infra), role, organization_role);
            assert_eq!(access, expected, "{infra} {role:?} {organization_role:?}");
        }
    }
}
