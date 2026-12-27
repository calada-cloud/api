use axum::{Extension, extract::State, http::StatusCode};
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, body::Body, to_the_end};

use crate::{ProjectTeamPath, SetRoleRequest};

#[utoipa::path(
    put,
    path = "/api/v1/projects/{project}/teams/{team}",
    operation_id = "setProjectTeam",
    tag = crate::TAG,
    params(("project" = String, Path), ("team" = String, Path)),
    security(("bearer" = [])),
    request_body = SetRoleRequest,
    responses(
        (status = 204, description = "The team has this role on the project"),
        (status = 400, description = "The role is malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the project give roles on it", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, the caller cannot open it, or the team is not in its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    path: ProjectTeamPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetRoleRequest>,
) -> Result<StatusCode, ApiError> {
    let (project, team) = path.target().await?;
    let role = request.role()?;
    let change = async move {
        let usecase = state.usecase;
        usecase
            .set_project_team(&caller, &project, &team, Some(role))
            .await
    };
    to_the_end(change).await?;
    Ok(StatusCode::NO_CONTENT)
}
