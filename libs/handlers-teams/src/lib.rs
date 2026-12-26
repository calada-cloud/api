pub mod get_team;
pub mod list_people;
pub mod list_teams;
pub mod response;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_handlers::{ApiError, AppState};
use serde::Deserialize;

pub const TAG: &str = "teams";

#[derive(TypedPath, Deserialize)]
#[typed_path("/teams")]
pub struct TeamsPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/teams/{team}", rejection(ApiError))]
pub struct TeamPath {
    team: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/people")]
pub struct PeoplePath;

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_teams::handler)
        .typed_get(get_team::handler)
        .typed_get(list_people::handler)
}
