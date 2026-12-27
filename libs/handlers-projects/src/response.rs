use calada_core::domain::{
    project::{Project, ProjectDetails},
    team::Role,
};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Project)]
pub struct ProjectResponse {
    id: String,
    name: String,
    organization: ReferenceResponse,
    /// The highest one. `null` for the infra team, on a project they have no role on
    #[schema(value_type = Option<RoleSchema>, required)]
    role: Option<&'static str>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ProjectDetails)]
pub struct ProjectDetailsResponse {
    #[serde(flatten)]
    project: ProjectResponse,
    teams: Vec<TeamRoleResponse>,
    /// Without those who only have a role through a team or as owners of the organization
    people: Vec<PersonRoleResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = TeamRole)]
pub struct TeamRoleResponse {
    team: ReferenceResponse,
    #[schema(value_type = RoleSchema)]
    role: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = PersonRole)]
pub struct PersonRoleResponse {
    person: ReferenceResponse,
    #[schema(value_type = RoleSchema)]
    role: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Reference)]
pub struct ReferenceResponse {
    id: String,
    name: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = Role)]
#[allow(dead_code)]
pub enum RoleSchema {
    Owner,
    Developer,
    Viewer,
}

impl From<Project> for ProjectResponse {
    fn from(project: Project) -> Self {
        Self {
            id: project.id.to_string(),
            name: project.name,
            organization: ReferenceResponse {
                id: project.organization.id.to_string(),
                name: project.organization.name,
            },
            role: project.role.map(Role::as_str),
        }
    }
}

impl From<ProjectDetails> for ProjectDetailsResponse {
    fn from(details: ProjectDetails) -> Self {
        let teams = details.teams.into_iter().map(|(team, role)| {
            let team = ReferenceResponse {
                id: team.id.to_string(),
                name: team.name,
            };
            TeamRoleResponse {
                team,
                role: role.as_str(),
            }
        });
        let people = details.people.into_iter().map(|(person, role)| {
            let person = ReferenceResponse {
                id: person.id.to_string(),
                name: person.name,
            };
            PersonRoleResponse {
                person,
                role: role.as_str(),
            }
        });
        Self {
            teams: teams.collect(),
            people: people.collect(),
            project: details.project.into(),
        }
    }
}
