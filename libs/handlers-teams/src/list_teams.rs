use axum::{Extension, Json, extract::State};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};

use crate::{TeamsPath, response::TeamResponse};

#[utoipa::path(
    get,
    path = "/api/v1/teams",
    operation_id = "listTeams",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The teams, sorted by name", body = Items<TeamResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the infra team lists every team", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: TeamsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<TeamResponse>>, ApiError> {
    let teams = state.usecase.list_teams(&caller).await?;
    Ok(Json(teams.into_iter().map(Into::into).collect()))
}
