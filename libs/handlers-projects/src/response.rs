use calada_core::domain::{project::Project, team::Role};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Project)]
pub struct ProjectResponse {
    id: String,
    name: String,
    team: ReferenceResponse,
    organization: ReferenceResponse,
    /// `null` for the infra team, outside its own teams
    #[schema(value_type = Option<RoleSchema>, required)]
    role: Option<&'static str>,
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
        let organization = project.team.organization;
        Self {
            id: project.id.to_string(),
            name: project.name,
            team: ReferenceResponse {
                id: project.team.id.to_string(),
                name: project.team.name,
            },
            organization: ReferenceResponse {
                id: organization.id.to_string(),
                name: organization.name,
            },
            role: project.role.map(Role::as_str),
        }
    }
}
