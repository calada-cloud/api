use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::Caller;
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items};
use serde::Deserialize;

use crate::{identifier, response::RuleResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/rules", rejection(ApiError))]
pub struct RulesPath {
    project: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/projects/{project}/rules",
    operation_id = "listRules",
    tag = crate::RULES_TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "One rule for each kind of service", body = Items<RuleResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller neither has a role on it nor owns its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    RulesPath { project }: RulesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<Items<RuleResponse>>, ApiError> {
    let rule = state
        .usecase
        .get_rule(&caller, &identifier(project)?)
        .await?;
    Ok(Json([rule].into_iter().map(Into::into).collect()))
}
