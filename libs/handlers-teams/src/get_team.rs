use axum::{Extension, Json, extract::State};
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, errors::not_found};

use crate::{TeamPath, response::TeamResponse};

#[utoipa::path(
    get,
    path = "/api/v1/teams/{team}",
    operation_id = "getTeam",
    tag = crate::TAG,
    params(("team" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The team, its projects and its members", body = TeamResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, or the caller cannot see it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    TeamPath { team }: TeamPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TeamResponse>, ApiError> {
    let Ok(team) = Identifier::try_from(team) else {
        return Err(not_found().await);
    };
    let details = state.usecase.get_team(&caller, &team).await?;
    Ok(Json(details.into()))
}
