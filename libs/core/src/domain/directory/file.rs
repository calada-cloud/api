use std::collections::HashSet;

use serde::Deserialize;
use thiserror::Error;

use super::{Directory, DirectoryOrganization, DirectoryProject, DirectoryTeam};
use crate::domain::{
    identifier::{DisplayName, Identifier},
    organization::OrganizationRole,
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
    #[serde(default)]
    projects: Vec<ProjectEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamEntry {
    id: String,
    name: String,
    members: Vec<PersonEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PersonEntry {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectEntry {
    id: String,
    quota: Option<QuotaEntry>,
    #[serde(default)]
    maximum: MaximumEntry,
    #[serde(default)]
    teams: Vec<RoleEntry>,
    #[serde(default)]
    people: Vec<RoleEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleEntry {
    id: String,
    role: String,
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
                teams.push(team);
            }
            let mut ours = Vec::new();
            for project in entry.projects {
                let place = format!("project {:?}", project.id);
                let project = directory_project(&place, project)?;
                if !projects.insert(project.id.clone()) {
                    return at(&place, Err("it appears twice"));
                }
                given = given.plus(project.quota.unwrap_or_default());
                ours.push(project);
            }
            if let Some(quota) = quota {
                check_shared(&place, quota, given)?;
            }
            organizations.push(DirectoryOrganization {
                organization,
                members,
                quota,
                projects: ours,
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

fn members_of(
    place: &str,
    entries: Vec<MemberEntry>,
) -> Result<Vec<(Person, OrganizationRole)>, InvalidDirectory> {
    let mut members = Vec::new();
    let mut people = HashSet::new();
    for member in entries {
        let role_place = format!("{place}, member {:?}", member.id);
        let person = person(place, &mut people, member.id, member.name)?;
        let role = at(&role_place, OrganizationRole::try_from(member.role))?;
        members.push((person, role));
    }
    Ok(members)
}

fn directory_team(
    place: &str,
    organization: &Organization,
    entry: TeamEntry,
) -> Result<DirectoryTeam, InvalidDirectory> {
    let mut members = Vec::new();
    let mut people = HashSet::new();
    for member in entry.members {
        members.push(person(place, &mut people, member.id, member.name)?);
    }
    Ok(DirectoryTeam {
        team: Team {
            id: at(place, Identifier::try_from(entry.id))?,
            name: display_name(place, entry.name)?,
            organization: organization.clone(),
        },
        members,
    })
}

/// Refuses someone who is already in `known`.
fn person(
    place: &str,
    known: &mut HashSet<PersonId>,
    id: String,
    name: String,
) -> Result<Person, InvalidDirectory> {
    let place = format!("{place}, member {id:?}");
    let id = at(&place, PersonId::try_from(id))?;
    if !known.insert(id.clone()) {
        return at(&place, Err("the person appears twice"));
    }
    Ok(Person { id, name })
}

fn roles_of<T>(
    place: &str,
    kind: &str,
    entries: Vec<RoleEntry>,
) -> Result<Vec<(T, Role)>, InvalidDirectory>
where
    T: TryFrom<String> + PartialEq,
    T::Error: ToString,
{
    let mut roles = Vec::<(T, Role)>::new();
    for entry in entries {
        let place = format!("{place}, {kind} {:?}", entry.id);
        let id = at(&place, T::try_from(entry.id))?;
        if roles.iter().any(|(known, _)| *known == id) {
            return at(&place, Err("it appears twice"));
        }
        roles.push((id, at(&place, Role::try_from(entry.role))?));
    }
    Ok(roles)
}

fn directory_project(
    place: &str,
    entry: ProjectEntry,
) -> Result<DirectoryProject, InvalidDirectory> {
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
        quota: entry
            .quota
            .map(|quota| resources(place, &quota))
            .transpose()?,
        database_maximum: maximum,
        teams: roles_of(place, "team", entry.teams)?,
        people: roles_of(place, "person", entry.people)?,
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

    fn example(change: impl FnOnce(&mut Value)) -> Result<Directory, String> {
        let mut organization = json!({
            "id": "exemple",
            "name": "Exemple",
            "teams": [{
                "id": "produit-web",
                "name": "Produit web",
                "members": [
                    {"id": "karim", "name": "Karim Haddad"},
                    {"id": "lea", "name": "Léa Martin"},
                ],
            }],
            "projects": [{
                "id": "boutique",
                "quota": {"cpu": "16", "memory": "32Gi", "storage": "500Gi"},
                "maximum": {"database": {"memory": "16Gi"}},
                "teams": [{"id": "produit-web", "role": "viewer"}],
                "people": [{"id": "karim", "role": "owner"}, {"id": "lea", "role": "developer"}],
            }],
        });
        change(&mut organization);
        read(json!([organization]))
    }

    fn read(organizations: Value) -> Result<Directory, String> {
        serde_json::from_value::<DirectoryFile>(json!({ "organizations": organizations }))
            .map_err(|error| error.to_string())
            .and_then(|file| Directory::try_from(file).map_err(|error| error.to_string()))
    }

    #[test]
    fn a_project_has_a_quota_a_maximum_and_roles() {
        let directory = example(|_| {}).unwrap();
        let team = &directory.teams[0];
        assert_eq!(team.team.organization.id.as_str(), "exemple");
        assert_eq!(team.members[1].id.as_str(), "lea");
        let project = &directory.organizations[0].projects[0];
        assert_eq!(project.id.as_str(), "boutique");
        assert_eq!(project.quota.unwrap().memory_mib, 32 * 1024);
        assert_eq!(
            project.database_maximum,
            Some((ResourceKind::Memory, 16 * 1024))
        );
        assert_eq!(project.teams, [(team.team.id.clone(), Role::Viewer)]);
        let people = project.people.iter();
        assert_eq!(
            people
                .map(|(id, role)| (id.as_str(), *role))
                .collect::<Vec<_>>(),
            [("karim", Role::Owner), ("lea", Role::Developer)]
        );
    }

    #[test]
    fn a_project_only_needs_its_identifier_and_an_organization_needs_no_project() {
        let directory = example(|file| file["projects"] = json!([{"id": "boutique"}])).unwrap();
        let project = &directory.organizations[0].projects[0];
        assert_eq!((project.quota, project.database_maximum), (None, None));
        assert!(project.teams.is_empty() && project.people.is_empty());
        let directory = example(|file| {
            file.as_object_mut().unwrap().remove("projects");
        });
        assert_eq!(directory.unwrap().organizations[0].projects, []);
    }

    #[test]
    fn a_mistake_in_the_file_says_where_it_is() {
        for (path, value, expected) in [
            (
                "/teams/0/id",
                json!("Produit"),
                "team \"Produit\": Use 1 to 63",
            ),
            (
                "/projects/0/id",
                json!("Boutique"),
                "project \"Boutique\": Use 1 to 63",
            ),
            (
                "/teams/0/name",
                json!("!"),
                "team \"produit-web\": Use at least",
            ),
            (
                "/teams/0/members/0",
                json!({"id": "karim", "name": "Karim", "role": "owner"}),
                "unknown field `role`",
            ),
            (
                "/teams/0/members/1/id",
                json!("karim"),
                "the person appears twice",
            ),
            ("/teams/0/members/1/id", json!(""), "a person id has"),
            (
                "/projects/0/people/0/role",
                json!("admin"),
                "project \"boutique\", person \"karim\": the role is",
            ),
            (
                "/projects/0/people/1/id",
                json!("karim"),
                "project \"boutique\", person \"karim\": it appears twice",
            ),
            (
                "/projects/0/teams/0/id",
                json!("Produit"),
                "project \"boutique\", team \"Produit\": Use 1 to 63",
            ),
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
            let error = example(|file| *file.pointer_mut(path).unwrap() = value).unwrap_err();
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
                "teams": [],
                "projects": [
                    {"id": "b", "quota": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"}},
                    {"id": "c", "quota": {"cpu": "1", "memory": "0", "storage": "0"}},
                ],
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
        for (list, expected) in [
            ("teams", "team \"produit-web\": it appears twice"),
            ("projects", "project \"boutique\": it appears twice"),
        ] {
            let error = example(|file| {
                let first = file[list][0].clone();
                file[list].as_array_mut().unwrap().push(first);
            });
            assert_eq!(error.unwrap_err(), expected);
        }
    }
}
