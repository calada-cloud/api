use axum::{Extension, Json, extract::State};
use calada_core::domain::{organization::OrganizationRole, person::Caller, team::Organization};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Serialize;
use utoipa::ToSchema;

use crate::OrganizationsPath;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Organization)]
pub struct OrganizationResponse {
    id: String,
    name: String,
    /// `null` for the infra team, outside its own organizations
    #[schema(value_type = Option<OrganizationRoleSchema>, required)]
    role: Option<&'static str>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OrganizationRole)]
#[allow(dead_code)]
pub enum OrganizationRoleSchema {
    Owner,
    Member,
}

impl From<(Organization, Option<OrganizationRole>)> for OrganizationResponse {
    fn from((organization, role): (Organization, Option<OrganizationRole>)) -> Self {
        Self {
            id: organization.id.to_string(),
            name: organization.name,
            role: role.map(OrganizationRole::as_str),
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations",
    operation_id = "listOrganizations",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The organizations of the caller, sorted by name", body = Items<OrganizationResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: OrganizationsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<OrganizationResponse>>, ApiError> {
    let organizations = state.usecase.list_organizations(&caller).await?;
    Ok(Json(organizations.into_iter().map(Into::into).collect()))
}
