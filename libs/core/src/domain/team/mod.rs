pub mod ports;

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

pub fn may_list_people(caller: &Caller, owns_a_team_or_an_organization: bool) -> Access {
    match caller.infra || owns_a_team_or_an_organization {
        true => Access::Granted,
        false => Access::Forbidden,
    }
}
