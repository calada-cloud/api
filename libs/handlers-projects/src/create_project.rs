use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{
    identifier::{DisplayName, Identifier},
    person::Caller,
    project::CreateProject,
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems},
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{ProjectsPath, response::ProjectResponse};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = CreateProject)]
pub struct CreateProjectRequest {
    team: String,
    name: String,
}

impl TryFrom<CreateProjectRequest> for CreateProject {
    type Error = CoreError;

    fn try_from(request: CreateProjectRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let team = problems.check("/team", Identifier::try_from(request.team));
        let name = problems.check("/name", DisplayName::try_from(request.name));
        match (team, name) {
            (Some(team), Some(name)) => Ok(Self { team, name }),
            _ => Err(problems.into()),
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/projects",
    operation_id = "createProject",
    tag = crate::TAG,
    security(("bearer" = [])),
    request_body = CreateProjectRequest,
    responses(
        (status = 201, description = "The project, empty", body = ProjectResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the team create projects", body = ApiErrorResponse),
        (status = 404, description = "The team does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "The name is taken or reserved", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: ProjectsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectResponse>), ApiError> {
    let command = CreateProject::try_from(request)?;
    // A client that hangs up must not interrupt a creation half-way.
    let creation =
        tokio::spawn(async move { state.usecase.create_project(&caller, command).await });
    let project = creation
        .await
        .map_err(|error| CoreError::Internal(format!("creating a project: {error}")))??;
    Ok((StatusCode::CREATED, Json(project.into())))
}
