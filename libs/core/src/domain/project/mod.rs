pub mod lifecycle;
pub mod ports;
pub mod roles;
pub mod service;

use uuid::Uuid;

use super::{
    creation::ProjectRef,
    identifier::{DisplayName, Identifier},
    organization::OrganizationRole,
    person::{Caller, Person},
    team::{Access, Organization, Role, Team},
};

const RESERVED_NAMES: [&str; 4] = ["default", "calada", "granit", "cnpg-system"];
const RESERVED_PREFIXES: [&str; 3] = ["kube-", "calada-", "granit-"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: Identifier,
    /// Written on the namespace: a namespace of the same name with another value is not ours.
    pub uid: Uuid,
    pub name: String,
    pub organization: Organization,
    /// The highest one. `None` for the infra team, on a project they have no role on
    pub role: Option<Role>,
}

impl Project {
    pub fn reference(&self) -> ProjectRef {
        ProjectRef {
            id: self.id.clone(),
            name: self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDetails {
    pub project: Project,
    pub teams: Vec<(Team, Role)>,
    pub people: Vec<(Person, Role)>,
}

#[derive(Debug, Clone)]
pub struct CreateProject {
    pub organization: Identifier,
    pub name: DisplayName,
}

pub fn is_reserved(project: &Identifier) -> bool {
    let id = project.as_str();
    RESERVED_NAMES.contains(&id)
        || RESERVED_PREFIXES
            .iter()
            .any(|prefix| id.starts_with(prefix))
}

pub fn may_create(caller: &Caller, role: Option<OrganizationRole>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(OrganizationRole::Owner | OrganizationRole::Member) => Access::Granted,
        None => Access::Hidden,
    }
}

/// Who has a role on it, and whether it exists.
pub fn may_manage(caller: &Caller, role: Option<Role>) -> Access {
    match role {
        _ if caller.infra => Access::Granted,
        Some(Role::Owner) => Access::Granted,
        Some(Role::Developer | Role::Viewer) => Access::Forbidden,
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
    fn every_member_of_an_organization_creates_projects() {
        for (infra, role, expected) in [
            (true, None, Access::Granted),
            (false, Some(OrganizationRole::Owner), Access::Granted),
            (false, Some(OrganizationRole::Member), Access::Granted),
            (false, None, Access::Hidden),
        ] {
            assert_eq!(
                may_create(&caller(infra), role),
                expected,
                "{infra} {role:?}"
            );
        }
    }

    #[test]
    fn only_owners_and_the_infra_team_manage_a_project() {
        for (infra, role, expected) in [
            (true, None, Access::Granted),
            (true, Some(Role::Viewer), Access::Granted),
            (false, Some(Role::Owner), Access::Granted),
            (false, Some(Role::Developer), Access::Forbidden),
            (false, Some(Role::Viewer), Access::Forbidden),
            (false, None, Access::Hidden),
        ] {
            assert_eq!(
                may_manage(&caller(infra), role),
                expected,
                "{infra} {role:?}"
            );
        }
    }

    #[test]
    fn the_names_of_the_platform_are_reserved() {
        for (id, reserved) in [
            ("default", true),
            ("kube-system", true),
            ("kube-boutique", true),
            ("calada", true),
            ("calada-system", true),
            ("granit", true),
            ("cnpg-system", true),
            ("boutique", false),
            ("kube", false),
            ("caladan", false),
            ("defaults", false),
        ] {
            let id = Identifier::try_from(id.to_owned()).unwrap();
            assert_eq!(is_reserved(&id), reserved, "{id}");
        }
    }
}
