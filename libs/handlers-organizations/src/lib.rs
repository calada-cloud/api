pub mod create_organization;
pub mod delete_organization;
pub mod get_organization;
pub mod list_organization_teams;
pub mod list_organizations;
pub mod remove_organization_member;
pub mod rename_organization;
pub mod set_organization_member;

use axum::Router;
use axum_extra::routing::{RouterExt, TypedPath};
use calada_core::domain::{identifier::Identifier, person::PersonId};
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

#[derive(TypedPath, Deserialize)]
#[typed_path("/organizations/{organization}/members/{person}", rejection(ApiError))]
pub struct OrganizationMemberPath {
    organization: String,
    person: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .typed_get(list_organizations::handler)
        .typed_post(create_organization::handler)
        .typed_patch(rename_organization::handler)
        .typed_delete(delete_organization::handler)
        .typed_get(get_organization::handler)
        .typed_get(list_organization_teams::handler)
        .typed_put(set_organization_member::handler)
        .typed_delete(remove_organization_member::handler)
}

impl OrganizationMemberPath {
    async fn target(self) -> Result<(Identifier, PersonId), ApiError> {
        let organization = identifier(self.organization).await?;
        match PersonId::try_from(self.person) {
            Ok(person) => Ok((organization, person)),
            Err(_) => Err(not_found().await),
        }
    }
}

async fn identifier(organization: String) -> Result<Identifier, ApiError> {
    match Identifier::try_from(organization) {
        Ok(organization) => Ok(organization),
        Err(_) => Err(not_found().await),
    }
}
