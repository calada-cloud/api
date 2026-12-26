pub mod create_team;
pub mod delete_team;
pub mod get_team;
pub mod list_people;
pub mod list_teams;
pub mod remove_member;
pub mod response;
pub mod set_member;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_core::domain::{identifier::Identifier, person::PersonId};
use calada_handlers::{ApiError, AppState, errors::not_found};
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
#[typed_path("/teams/{team}/members/{person}", rejection(ApiError))]
pub struct MemberPath {
    team: String,
    person: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/people")]
pub struct PeoplePath;

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_teams::handler)
        .typed_post(create_team::handler)
        .typed_delete(delete_team::handler)
        .typed_get(get_team::handler)
        .typed_get(list_people::handler)
        .typed_put(set_member::handler)
        .typed_delete(remove_member::handler)
}

impl MemberPath {
    async fn target(self) -> Result<(Identifier, PersonId), ApiError> {
        let team = Identifier::try_from(self.team);
        match (team, PersonId::try_from(self.person)) {
            (Ok(team), Ok(person)) => Ok((team, person)),
            _ => Err(not_found().await),
        }
    }
}
