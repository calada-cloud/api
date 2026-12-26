use axum::{Extension, Json, extract::State, http::StatusCode};
use calada_common::CoreError;
use calada_core::domain::{
    identifier::{DisplayName, Identifier},
    person::{Caller, PersonId},
    team::lifecycle::CreateTeam,
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems},
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{TeamsPath, response::TeamResponse};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = CreateTeam)]
pub struct CreateTeamRequest {
    name: String,
    organization: NewTeamOrganization,
    project: NewTeamProject,
    owner: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewTeamOrganization {
    id: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewTeamProject {
    name: String,
}

impl TryFrom<CreateTeamRequest> for CreateTeam {
    type Error = CoreError;

    fn try_from(request: CreateTeamRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let name = problems.check("/name", DisplayName::try_from(request.name));
        let organization = Identifier::try_from(request.organization.id);
        let organization = problems.check("/organization/id", organization);
        let project = DisplayName::try_from(request.project.name);
        let project = problems.check("/project/name", project);
        let owner = problems.check("/owner", PersonId::try_from(request.owner));
        match (name, organization, project, owner) {
            (Some(name), Some(organization), Some(project), Some(owner)) => Ok(Self {
                organization,
                name,
                project,
                owner,
            }),
            _ => Err(problems.into()),
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/teams",
    operation_id = "createTeam",
    tag = crate::TAG,
    security(("bearer" = [])),
    request_body = CreateTeamRequest,
    responses(
        (status = 201, description = "The team", body = TeamResponse),
        (status = 400, description = "A field is missing, unknown or malformed, or the owner does not exist", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of the organization create teams", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 409, description = "A name is taken, or the organization does not have enough left", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: TeamsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<CreateTeamRequest>,
) -> Result<(StatusCode, Json<TeamResponse>), ApiError> {
    let command = CreateTeam::try_from(request)?;
    let creation = async move { state.usecase.create_team(&caller, command).await };
    let team = to_the_end(creation).await?;
    Ok((StatusCode::CREATED, Json(team.into())))
}
