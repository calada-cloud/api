pub mod list_organizations;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_handlers::AppState;
use serde::Deserialize;

pub const TAG: &str = "organizations";

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations")]
pub struct OrganizationsPath;

pub fn router() -> Router<AppState> {
    Router::new().typed_get(list_organizations::handler)
}
