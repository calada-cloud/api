use std::collections::HashSet;

use serde::Deserialize;
use thiserror::Error;

use super::{Directory, DirectoryOrganization, DirectoryProject, DirectoryTeam};
use crate::domain::{
    identifier::{DisplayName, Identifier},
    person::{Person, PersonId},
    resources::{RESOURCE_KINDS, ResourceKind, Resources},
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
    #[serde(default)]
    members: Vec<MemberEntry>,
    quota: Option<QuotaEntry>,
    teams: Vec<TeamEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamEntry {
    id: String,
    name: String,
    members: Vec<MemberEntry>,
    #[serde(default)]
    projects: Vec<ProjectEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectEntry {
    id: String,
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
        let mut organizations = Vec::new();
        let mut seen = HashSet::new();
        let mut known = HashSet::new();
        let mut projects = HashSet::new();
        let mut teams = Vec::new();
        for entry in file.organizations {
            let place = format!("organization {:?}", entry.id);
            let organization = Organization {
                id: at(&place, Identifier::try_from(entry.id))?,
                name: display_name(&place, entry.name)?,
            };
            if !seen.insert(organization.id.clone()) {
                return at(&place, Err("it appears twice"));
            }
            let members = members_of(&place, entry.members)?;
            let quota = entry.quota.map(|quota| resources(&place, &quota));
            let quota = quota.transpose()?;
            let mut given = Resources::default();
            for team in entry.teams {
                let place = format!("team {:?}", team.id);
                let team = directory_team(&place, &organization, team)?;
                if !known.insert(team.team.id.clone()) {
                    return at(&place, Err("it appears twice"));
                }
                for project in &team.projects {
                    if !projects.insert(project.id.clone()) {
                        let place = format!("project {:?}", project.id.as_str());
                        return at(&place, Err("it appears twice"));
                    }
                    given = given.plus(project.quota);
                }
                teams.push(team);
            }
            if let Some(quota) = quota {
                check_shared(&place, quota, given)?;
            }
            organizations.push(DirectoryOrganization {
                organization,
                members,
                quota,
            });
        }
        Ok(Self {
            organizations,
            teams,
        })
    }
}

fn check_shared(place: &str, quota: Resources, given: Resources) -> Result<(), InvalidDirectory> {
    let missing = given.minus(quota);
    let mut kinds = RESOURCE_KINDS.into_iter();
    let Some(kind) = kinds.find(|kind| missing.get(*kind) > 0) else {
        return Ok(());
    };
    let (amount, name) = (kind.format(given.get(kind)), kind.as_str());
    let problem = format!("its projects receive {amount} of {name}, more than its quota");
    at(place, Err(problem))
}

fn resources(place: &str, quota: &QuotaEntry) -> Result<Resources, InvalidDirectory> {
    let amount = |kind: ResourceKind, quantity: &str| {
        at(&format!("{place}, {}", kind.as_str()), kind.parse(quantity))
    };
    Ok(Resources {
        cpu_millicores: amount(ResourceKind::Cpu, &quota.cpu)?,
        memory_mib: amount(ResourceKind::Memory, &quota.memory)?,
        storage_mib: amount(ResourceKind::Storage, &quota.storage)?,
    })
}

fn members_of<R>(
    place: &str,
    entries: Vec<MemberEntry>,
) -> Result<Vec<(Person, R)>, InvalidDirectory>
where
    R: TryFrom<String>,
    R::Error: ToString,
{
    let mut members = Vec::new();
    let mut people = HashSet::new();
    for member in entries {
        let place = format!("{place}, member {:?}", member.id);
        let person = Person {
            id: at(&place, PersonId::try_from(member.id))?,
            name: member.name,
        };
        if !people.insert(person.id.clone()) {
            return at(&place, Err("the person appears twice"));
        }
        members.push((person, at(&place, R::try_from(member.role))?));
    }
    Ok(members)
}

fn directory_team(
    place: &str,
    organization: &Organization,
    entry: TeamEntry,
) -> Result<DirectoryTeam, InvalidDirectory> {
    let members = members_of::<Role>(place, entry.members)?;
    if !members.iter().any(|(_, role)| *role == Role::Owner) {
        return at(place, Err("it needs an owner"));
    }
    let projects = entry.projects.into_iter().map(directory_project);
    Ok(DirectoryTeam {
        team: Team {
            id: at(place, Identifier::try_from(entry.id))?,
            name: display_name(place, entry.name)?,
            organization: organization.clone(),
        },
        members,
        projects: projects.collect::<Result<_, _>>()?,
    })
}

fn directory_project(entry: ProjectEntry) -> Result<DirectoryProject, InvalidDirectory> {
    let place = &format!("project {:?}", entry.id);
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
    Ok(DirectoryProject {
        id: at(place, Identifier::try_from(entry.id))?,
        quota: resources(place, &entry.quota)?,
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
    use crate::domain::organization::OrganizationRole;

    fn team(change: impl FnOnce(&mut Value)) -> Result<Directory, String> {
        let mut team = json!({
            "id": "produit-web",
            "name": "Produit web",
            "members": [
                {"id": "karim", "name": "Karim Haddad", "role": "owner"},
                {"id": "lea", "name": "Léa Martin", "role": "developer"},
            ],
            "projects": [{
                "id": "boutique",
                "quota": {"cpu": "16", "memory": "32Gi", "storage": "500Gi"},
                "maximum": {"database": {"memory": "16Gi"}},
            }],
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
    fn a_team_has_members_and_projects_with_a_quota_and_a_maximum() {
        let directory = team(|_| {}).unwrap();
        let team = &directory.teams[0];
        assert_eq!(team.team.organization.id.as_str(), "exemple");
        assert_eq!(team.members[1].1, Role::Developer);
        let project = &team.projects[0];
        assert_eq!(project.id.as_str(), "boutique");
        assert_eq!(project.quota.memory_mib, 32 * 1024);
        assert_eq!(
            project.database_maximum,
            Some((ResourceKind::Memory, 16 * 1024))
        );
    }

    #[test]
    fn the_maximum_and_the_projects_are_optional() {
        let directory = team(|team| {
            let project = team["projects"][0].as_object_mut();
            project.unwrap().remove("maximum");
        });
        let projects = &directory.unwrap().teams[0].projects;
        assert_eq!(projects[0].database_maximum, None);
        let directory = team(|team| {
            team.as_object_mut().unwrap().remove("projects");
        });
        assert_eq!(directory.unwrap().teams[0].projects, []);
    }

    #[test]
    fn a_mistake_in_the_file_says_where_it_is() {
        for (path, value, expected) in [
            ("/id", json!("Produit"), "team \"Produit\": Use 1 to 63"),
            (
                "/projects/0/id",
                json!("Boutique"),
                "project \"Boutique\": Use 1 to 63",
            ),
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
                "/projects/0/quota/cpu",
                json!("16Gi"),
                "project \"boutique\", cpu: Use a number",
            ),
            (
                "/projects/0/quota/memory",
                json!("32"),
                "project \"boutique\", memory: Use a number",
            ),
            (
                "/projects/0/maximum/database",
                json!({"memory": "0"}),
                "cannot be 0",
            ),
            (
                "/projects/0/maximum/database",
                json!({"disk": "1Gi"}),
                "unknown field",
            ),
            ("/projects/0/maximum", json!({"cache": {}}), "unknown field"),
        ] {
            let error = team(|team| *team.pointer_mut(path).unwrap() = value).unwrap_err();
            assert!(error.contains(expected), "{path}: {error}");
        }
    }

    fn organization(members: Value) -> Result<Directory, String> {
        read(json!([{"id": "exemple", "name": "Exemple", "members": members, "teams": []}]))
    }

    #[test]
    fn an_organization_has_members_with_a_role() {
        let directory = organization(json!([
            {"id": "karim", "name": "Karim Haddad", "role": "owner"},
            {"id": "lea", "name": "Léa Martin", "role": "member"},
        ]))
        .unwrap();
        let found = &directory.organizations[0];
        assert_eq!(found.organization.id.as_str(), "exemple");
        let roles = found
            .members
            .iter()
            .map(|(person, role)| (person.id.as_str(), *role))
            .collect::<Vec<_>>();
        assert_eq!(
            roles,
            [
                ("karim", OrganizationRole::Owner),
                ("lea", OrganizationRole::Member)
            ]
        );
    }

    #[test]
    fn the_members_of_an_organization_are_optional() {
        let directory = read(json!([{"id": "a", "name": "A", "teams": []}])).unwrap();
        assert_eq!(directory.organizations[0].members, []);
    }

    #[test]
    fn an_organization_role_is_owner_or_member() {
        let error = organization(json!([{"id": "lea", "name": "Léa", "role": "developer"}]));
        assert_eq!(
            error.unwrap_err(),
            "organization \"exemple\", member \"lea\": the role is owner or member, not \"developer\""
        );
    }

    #[test]
    fn a_person_is_once_in_an_organization() {
        let lea = json!({"id": "lea", "name": "Léa", "role": "member"});
        let error = organization(json!([lea, lea])).unwrap_err();
        assert_eq!(
            error,
            "organization \"exemple\", member \"lea\": the person appears twice"
        );
    }

    #[test]
    fn the_quota_of_an_organization_covers_what_its_projects_receive() {
        let file = |cpu: &str| {
            read(json!([{
                "id": "exemple", "name": "Exemple",
                "quota": {"cpu": cpu, "memory": "1Gi", "storage": "1Gi"},
                "teams": [{
                    "id": "a", "name": "A",
                    "members": [{"id": "lea", "name": "Léa", "role": "owner"}],
                    "projects": [
                        {"id": "b", "quota": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"}},
                        {"id": "c", "quota": {"cpu": "1", "memory": "0", "storage": "0"}},
                    ],
                }],
            }]))
        };
        let quota = file("2").unwrap().organizations[0].quota;
        assert_eq!(quota.map(|quota| quota.cpu_millicores), Some(2000));
        assert_eq!(
            file("1").unwrap_err(),
            "organization \"exemple\": its projects receive 2 of cpu, more than its quota"
        );
    }

    #[test]
    fn nothing_appears_twice() {
        let empty = json!({"id": "a", "name": "A", "teams": []});
        let error = read(json!([empty, empty])).unwrap_err();
        assert_eq!(error, "organization \"a\": it appears twice");
        let error = team(|team| {
            let project = team["projects"][0].clone();
            team["projects"].as_array_mut().unwrap().push(project);
        });
        assert_eq!(error.unwrap_err(), "project \"boutique\": it appears twice");
    }
}
