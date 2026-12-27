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
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{ProjectsPath, response::ProjectResponse};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = CreateProject)]
pub struct CreateProjectRequest {
    organization: String,
    name: String,
}

impl TryFrom<CreateProjectRequest> for CreateProject {
    type Error = CoreError;

    fn try_from(request: CreateProjectRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let organization = Identifier::try_from(request.organization);
        let organization = problems.check("/organization", organization);
        let name = problems.check("/name", DisplayName::try_from(request.name));
        match (organization, name) {
            (Some(organization), Some(name)) => Ok(Self { organization, name }),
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
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "The name is taken or reserved, or the organization does not have enough left", body = ApiErrorResponse),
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
    let creation = async move { state.usecase.create_project(&caller, command).await };
    let project = to_the_end(creation).await?;
    Ok((StatusCode::CREATED, Json(project.into())))
}
