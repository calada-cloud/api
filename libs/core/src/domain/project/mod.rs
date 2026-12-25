pub mod ports;
pub mod service;

use uuid::Uuid;

use super::{
    identifier::{DisplayName, Identifier},
    team::{Role, Team},
};

const RESERVED_NAMES: [&str; 4] = ["default", "calada", "granit", "cnpg-system"];
const RESERVED_PREFIXES: [&str; 3] = ["kube-", "calada-", "granit-"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: Identifier,
    /// Written on the namespace: a namespace of the same name with another value is not ours.
    pub uid: Uuid,
    pub name: String,
    pub team: Team,
    /// `None` for the infra team, outside its own teams
    pub role: Option<Role>,
}

#[derive(Debug, Clone)]
pub struct CreateProject {
    pub team: Identifier,
    pub name: DisplayName,
}

pub fn is_reserved(project: &Identifier) -> bool {
    let id = project.as_str();
    RESERVED_NAMES.contains(&id)
        || RESERVED_PREFIXES
            .iter()
            .any(|prefix| id.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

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
