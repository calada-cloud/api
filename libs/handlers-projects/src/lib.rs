pub mod create_project;
pub mod list_projects;
pub mod response;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_handlers::AppState;
use serde::Deserialize;

pub const TAG: &str = "projects";

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects")]
pub struct ProjectsPath;

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_projects::handler)
        .typed_post(create_project::handler)
}
