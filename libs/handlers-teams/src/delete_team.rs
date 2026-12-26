use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::{identifier::Identifier, person::Caller};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, errors::not_found, to_the_end};

use crate::TeamPath;

#[utoipa::path(
    delete,
    path = "/api/v1/teams/{team}",
    operation_id = "deleteTeam",
    tag = crate::TAG,
    params(("team" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 204, description = "The team and its projects do not exist any more"),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the organization delete teams", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, or the caller cannot see it", body = ApiErrorResponse),
        (status = 409, description = "A project of the team still has a service, or the data of a deleted one", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    TeamPath { team }: TeamPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    let Ok(team) = Identifier::try_from(team) else {
        return Err(not_found().await);
    };
    let change = async move { state.usecase.delete_team(&caller, &team).await };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
