use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{
    person::Caller,
    quota::{RuleChange, RuleMode},
    resources::ResourceKind,
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems, not_null},
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{identifier, response::RuleResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/projects/{project}/rules/{kind}", rejection(ApiError))]
pub struct RulePath {
    project: String,
    kind: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SetRule)]
pub struct SetRuleRequest {
    /// `free` or `limited`
    mode: String,
    /// Without it, the maximum does not change
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    maximum: Option<MaximumRequest>,
}

/// Exactly one of the three
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MaximumRequest {
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    cpu: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    memory: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    #[schema(nullable = false)]
    storage: Option<String>,
}

impl MaximumRequest {
    fn read(self, problems: &mut Problems) -> Option<(ResourceKind, i64)> {
        let (path, kind, quantity) = match (self.cpu, self.memory, self.storage) {
            (Some(cpu), None, None) => ("/maximum/cpu", ResourceKind::Cpu, cpu),
            (None, Some(memory), None) => ("/maximum/memory", ResourceKind::Memory, memory),
            (None, None, Some(storage)) => ("/maximum/storage", ResourceKind::Storage, storage),
            _ => {
                let problem: Result<_, _> = Err("Use one of cpu, memory and storage.");
                return problems.check("/maximum", problem);
            }
        };
        let amount = match kind.parse(&quantity) {
            Ok(0) => Err("Use more than 0.".to_owned()),
            amount => amount.map_err(|problem| problem.to_string()),
        };
        Some((kind, problems.check(path, amount)?))
    }
}

impl TryFrom<SetRuleRequest> for RuleChange {
    type Error = CoreError;

    fn try_from(request: SetRuleRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let mode = problems.check("/mode", RuleMode::try_from(request.mode.as_str()));
        let maximum = request
            .maximum
            .and_then(|maximum| maximum.read(&mut problems));
        problems.into_result()?;
        let mode = mode.ok_or_else(|| CoreError::Internal("a problem was not reported".into()))?;
        Ok(Self { mode, maximum })
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/projects/{project}/rules/{kind}",
    operation_id = "setRule",
    tag = crate::RULES_TAG,
    params(("project" = String, Path), ("kind" = String, Path)),
    security(("bearer" = [])),
    request_body = SetRuleRequest,
    responses(
        (status = 200, description = "The new rule. The services that exist stay as they are", body = RuleResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the owners of the organization and the infra team change rules", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its organization", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    RulePath { project, kind }: RulePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetRuleRequest>,
) -> Result<Json<RuleResponse>, ApiError> {
    if kind != "database" {
        return Err(CoreError::invalid("kind", "Use database.").into());
    }
    let project = identifier(project)?;
    let change = RuleChange::try_from(request)?;
    let change = async move { state.usecase.set_rule(&caller, &project, change).await };
    Ok(Json(to_the_end(change).await?.into()))
}
