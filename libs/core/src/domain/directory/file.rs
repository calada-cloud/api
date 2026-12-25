use std::collections::HashSet;

use serde::Deserialize;
use thiserror::Error;

use super::{Directory, DirectoryTeam};
use crate::domain::{
    identifier::{DisplayName, Identifier},
    person::{Person, PersonId},
    resources::{ResourceKind, Resources},
    team::{Organization, Role, Team},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryFile {
    organizations: Vec<OrganizationEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrganizationEntry {
    id: String,
    name: String,
    teams: Vec<TeamEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamEntry {
    id: String,
    name: String,
    members: Vec<MemberEntry>,
    quota: QuotaEntry,
    #[serde(default)]
    maximum: MaximumEntry,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberEntry {
    id: String,
    name: String,
    role: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QuotaEntry {
    cpu: String,
    memory: String,
    storage: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaximumEntry {
    database: Option<OneResourceEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OneResourceEntry {
    cpu: Option<String>,
    memory: Option<String>,
    storage: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("{place}: {problem}")]
pub struct InvalidDirectory {
    place: String,
    problem: String,
}

fn at<T, E: ToString>(place: &str, result: Result<T, E>) -> Result<T, InvalidDirectory> {
    result.map_err(|problem| InvalidDirectory {
        place: place.to_owned(),
        problem: problem.to_string(),
    })
}

impl TryFrom<DirectoryFile> for Directory {
    type Error = InvalidDirectory;

    fn try_from(file: DirectoryFile) -> Result<Self, Self::Error> {
        let mut organizations = HashSet::new();
        let mut known = HashSet::new();
        let mut teams = Vec::new();
        for entry in file.organizations {
            let place = format!("organization {:?}", entry.id);
            let organization = Organization {
                id: at(&place, Identifier::try_from(entry.id))?,
                name: display_name(&place, entry.name)?,
            };
            if !organizations.insert(organization.id.clone()) {
                return at(&place, Err("it appears twice"));
            }
            for team in entry.teams {
                let place = format!("team {:?}", team.id);
                let team = directory_team(&place, &organization, team)?;
                if !known.insert(team.team.id.clone()) {
                    return at(&place, Err("it appears twice"));
                }
                teams.push(team);
            }
        }
        Ok(Self { teams })
    }
}

fn directory_team(
    place: &str,
    organization: &Organization,
    entry: TeamEntry,
) -> Result<DirectoryTeam, InvalidDirectory> {
    let mut members = Vec::new();
    let mut people = HashSet::new();
    for member in entry.members {
        let place = format!("{place}, member {:?}", member.id);
        let person = Person {
            id: at(&place, PersonId::try_from(member.id))?,
            name: member.name,
        };
        if !people.insert(person.id.clone()) {
            return at(&place, Err("the person appears twice"));
        }
        members.push((person, at(&place, Role::try_from(member.role))?));
    }
    if !members.iter().any(|(_, role)| *role == Role::Owner) {
        return at(place, Err("it needs an owner"));
    }
    let amount = |kind: ResourceKind, quantity: &str| {
        at(&format!("{place}, {}", kind.as_str()), kind.parse(quantity))
    };
    let maximum = match entry.maximum.database {
        None => None,
        Some(entry) => match (entry.cpu, entry.memory, entry.storage) {
            (Some(quantity), None, None) => Some((ResourceKind::Cpu, quantity)),
            (None, Some(quantity), None) => Some((ResourceKind::Memory, quantity)),
            (None, None, Some(quantity)) => Some((ResourceKind::Storage, quantity)),
            _ => {
                let problem = "the maximum of a database is one of cpu, memory or storage";
                return at(place, Err(problem));
            }
        },
    };
    let maximum = maximum
        .map(|(kind, quantity)| Ok((kind, amount(kind, &quantity)?)))
        .transpose()?;
    if maximum.is_some_and(|(_, amount)| amount == 0) {
        return at(place, Err("the maximum of a database cannot be 0"));
    }
    Ok(DirectoryTeam {
        team: Team {
            id: at(place, Identifier::try_from(entry.id))?,
            name: display_name(place, entry.name)?,
            organization: organization.clone(),
        },
        members,
        quota: Resources {
            cpu_millicores: amount(ResourceKind::Cpu, &entry.quota.cpu)?,
            memory_mib: amount(ResourceKind::Memory, &entry.quota.memory)?,
            storage_mib: amount(ResourceKind::Storage, &entry.quota.storage)?,
        },
        database_maximum: maximum,
    })
}

fn display_name(place: &str, name: String) -> Result<String, InvalidDirectory> {
    let name = at(place, DisplayName::try_from(name))?;
    Ok(name.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn team(change: impl FnOnce(&mut Value)) -> Result<Directory, String> {
        let mut team = json!({
            "id": "produit-web",
            "name": "Produit web",
            "members": [
                {"id": "karim", "name": "Karim Haddad", "role": "owner"},
                {"id": "lea", "name": "Léa Martin", "role": "developer"},
            ],
            "quota": {"cpu": "16", "memory": "32Gi", "storage": "500Gi"},
            "maximum": {"database": {"memory": "16Gi"}},
        });
        change(&mut team);
        read(json!([{"id": "exemple", "name": "Exemple", "teams": [team]}]))
    }

    fn read(organizations: Value) -> Result<Directory, String> {
        serde_json::from_value::<DirectoryFile>(json!({ "organizations": organizations }))
            .map_err(|error| error.to_string())
            .and_then(|file| Directory::try_from(file).map_err(|error| error.to_string()))
    }

    #[test]
    fn a_team_has_members_a_quota_and_a_maximum() {
        let directory = team(|_| {}).unwrap();
        let team = &directory.teams[0];
        assert_eq!(team.team.organization.id.as_str(), "exemple");
        assert_eq!(team.members[1].1, Role::Developer);
        assert_eq!(team.quota.memory_mib, 32 * 1024);
        assert_eq!(
            team.database_maximum,
            Some((ResourceKind::Memory, 16 * 1024))
        );
    }

    #[test]
    fn the_maximum_is_optional() {
        let directory = team(|team| {
            team.as_object_mut().unwrap().remove("maximum");
        });
        assert_eq!(directory.unwrap().teams[0].database_maximum, None);
    }

    #[test]
    fn a_mistake_in_the_file_says_where_it_is() {
        for (path, value, expected) in [
            ("/id", json!("Produit"), "team \"Produit\": Use 1 to 63"),
            ("/name", json!("!"), "team \"produit-web\": Use at least"),
            ("/members/0/role", json!("viewer"), "it needs an owner"),
            (
                "/members/0/role",
                json!("admin"),
                "member \"karim\": the role is",
            ),
            ("/members/1/id", json!("karim"), "the person appears twice"),
            ("/members/1/id", json!(""), "a person id has"),
            (
                "/quota/cpu",
                json!("16Gi"),
                "team \"produit-web\", cpu: Use a number",
            ),
            (
                "/quota/memory",
                json!("32"),
                "team \"produit-web\", memory: Use a number",
            ),
            ("/maximum/database", json!({"memory": "0"}), "cannot be 0"),
            ("/maximum/database", json!({"disk": "1Gi"}), "unknown field"),
            ("/maximum", json!({"cache": {}}), "unknown field"),
        ] {
            let error = team(|team| *team.pointer_mut(path).unwrap() = value).unwrap_err();
            assert!(error.contains(expected), "{path}: {error}");
        }
    }

    #[test]
    fn nothing_appears_twice() {
        let empty = json!({"id": "a", "name": "A", "teams": []});
        let error = read(json!([empty, empty])).unwrap_err();
        assert_eq!(error, "organization \"a\": it appears twice");
    }
}
