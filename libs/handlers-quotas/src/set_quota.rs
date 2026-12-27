use axum::{Extension, Json, extract::State};
use calada_common::CoreError;
use calada_core::domain::{
    person::Caller,
    resources::{ResourceKind, Resources},
};
use calada_handlers::{
    ApiError, ApiErrorResponse, AppState,
    body::{Body, Problems},
    to_the_end,
};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{QuotaPath, identifier, response::QuotaResponse};

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SetQuota)]
pub struct SetQuotaRequest {
    pub(crate) limit: LimitRequest,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ResourcesTotal)]
pub struct LimitRequest {
    cpu: String,
    memory: String,
    storage: String,
}

impl TryFrom<LimitRequest> for Resources {
    type Error = CoreError;

    fn try_from(limit: LimitRequest) -> Result<Self, Self::Error> {
        let mut problems = Problems::default();
        let cpu = problems.check("/limit/cpu", ResourceKind::Cpu.parse(&limit.cpu));
        let memory = problems.check("/limit/memory", ResourceKind::Memory.parse(&limit.memory));
        let storage = problems.check(
            "/limit/storage",
            ResourceKind::Storage.parse(&limit.storage),
        );
        problems.into_result()?;
        let limit = || {
            Some(Self {
                cpu_millicores: cpu?,
                memory_mib: memory?,
                storage_mib: storage?,
            })
        };
        limit().ok_or_else(|| CoreError::Internal("a problem was not reported".into()))
    }
}

#[utoipa::path(
    put,
    path = "/api/v1/projects/{project}/quota",
    operation_id = "setQuota",
    tag = crate::TAG,
    params(("project" = String, Path)),
    security(("bearer" = [])),
    request_body = SetQuotaRequest,
    responses(
        (status = 200, description = "The new quota", body = QuotaResponse),
        (status = 400, description = "A field is missing, unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only the owners of the organization and the infra team change quotas", body = ApiErrorResponse),
        (status = 404, description = "The project does not exist, or the caller is not in its organization", body = ApiErrorResponse),
        (status = 409, description = "The project uses more, or the organization has not enough left", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    QuotaPath { project }: QuotaPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Body(request): Body<SetQuotaRequest>,
) -> Result<Json<QuotaResponse>, ApiError> {
    let project = identifier(project)?;
    let limit = Resources::try_from(request.limit)?;
    let change = async move { state.usecase.set_quota(&caller, &project, limit).await };
    Ok(Json(to_the_end(change).await?.into()))
}
