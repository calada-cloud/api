pub mod get_organization;
pub mod list_organization_teams;
pub mod list_organizations;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_core::domain::identifier::Identifier;
use calada_handlers::{ApiError, AppState, errors::not_found};
use serde::Deserialize;

pub const TAG: &str = "organizations";

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations")]
pub struct OrganizationsPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}", rejection(ApiError))]
pub struct OrganizationPath {
    organization: String,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}/teams", rejection(ApiError))]
pub struct OrganizationTeamsPath {
    organization: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_organizations::handler)
        .typed_get(get_organization::handler)
        .typed_get(list_organization_teams::handler)
}

async fn identifier(organization: String) -> Result<Identifier, ApiError> {
    match Identifier::try_from(organization) {
        Ok(organization) => Ok(organization),
        Err(_) => Err(not_found().await),
    }
}
