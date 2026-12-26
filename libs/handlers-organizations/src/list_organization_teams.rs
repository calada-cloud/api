use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use calada_handlers_teams::response::TeamResponse;

use crate::{OrganizationTeamsPath, identifier};

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{organization}/teams",
    operation_id = "listOrganizationTeams",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The teams, sorted by name", body = Items<TeamResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationTeamsPath { organization }: OrganizationTeamsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<TeamResponse>>, ApiError> {
    let organization = identifier(organization).await?;
    let teams = state
        .usecase
        .list_organization_teams(&caller, &organization)
        .await?;
    Ok(Json(teams.into_iter().map(Into::into).collect()))
}
