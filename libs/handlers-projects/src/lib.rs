pub mod create_project;
pub mod delete_project;
pub mod get_project;
pub mod list_projects;
pub mod remove_project_person;
pub mod remove_project_team;
pub mod response;
pub mod set_project_person;
pub mod set_project_team;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_common::CoreError;
use calada_core::domain::{identifier::Identifier, person::PersonId, team::Role};
use calada_handlers::{ApiError, AppState, errors::not_found};
use serde::Deserialize;
use utoipa::ToSchema;

pub const TAG: &str = "projects";

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects")]
pub struct ProjectsPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}", rejection(ApiError))]
pub struct ProjectPath {
    project: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/people/{person}", rejection(ApiError))]
pub struct ProjectPersonPath {
    project: String,
    person: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/teams/{team}", rejection(ApiError))]
pub struct ProjectTeamPath {
    project: String,
    team: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SetRole)]
pub struct SetRoleRequest {
    role: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_projects::handler)
        .typed_post(create_project::handler)
        .typed_get(get_project::handler)
        .typed_delete(delete_project::handler)
        .typed_put(set_project_person::handler)
        .typed_delete(remove_project_person::handler)
        .typed_put(set_project_team::handler)
        .typed_delete(remove_project_team::handler)
}

impl SetRoleRequest {
    fn role(self) -> Result<Role, CoreError> {
        Role::try_from(self.role)
            .map_err(|problem| CoreError::invalid("/role", problem.to_string()))
    }
}

impl ProjectPersonPath {
    async fn target(self) -> Result<(Identifier, PersonId), ApiError> {
        let project = Identifier::try_from(self.project);
        match (project, PersonId::try_from(self.person)) {
            (Ok(project), Ok(person)) => Ok((project, person)),
            _ => Err(not_found().await),
        }
    }
}

impl ProjectTeamPath {
    async fn target(self) -> Result<(Identifier, Identifier), ApiError> {
        let project = Identifier::try_from(self.project);
        match (project, Identifier::try_from(self.team)) {
            (Ok(project), Ok(team)) => Ok((project, team)),
            _ => Err(not_found().await),
        }
    }
}
