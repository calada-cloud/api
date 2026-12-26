use axum::{Extension, Json, extract::State};
use calada_core::domain::{
    organization::{OrganizationDetails, OrganizationMember, OrganizationRole},
    person::Caller,
};
use calada_handlers::{ApiError, ApiErrorResponse, AppState};
use calada_handlers_teams::response::PersonResponse;
use serde::Serialize;
use utoipa::ToSchema;

use crate::{OrganizationPath, identifier, list_organizations::OrganizationRoleSchema};

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OrganizationDetails)]
pub struct OrganizationDetailsResponse {
    id: String,
    name: String,
    #[schema(value_type = Option<OrganizationRoleSchema>, required)]
    role: Option<&'static str>,
    members: Vec<OrganizationMemberResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OrganizationMember)]
pub struct OrganizationMemberResponse {
    person: PersonResponse,
    #[schema(value_type = OrganizationRoleSchema)]
    role: &'static str,
}

impl From<OrganizationMember> for OrganizationMemberResponse {
    fn from(member: OrganizationMember) -> Self {
        Self {
            person: member.person.into(),
            role: member.role.as_str(),
        }
    }
}

impl From<OrganizationDetails> for OrganizationDetailsResponse {
    fn from(details: OrganizationDetails) -> Self {
        Self {
            id: details.organization.id.to_string(),
            name: details.organization.name,
            role: details.role.map(OrganizationRole::as_str),
            members: details.members.into_iter().map(Into::into).collect(),
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{organization}",
    operation_id = "getOrganization",
    tag = crate::TAG,
    params(("organization" = String, Path)),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The organization and its members", body = OrganizationDetailsResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 404, description = "The organization does not exist, or the caller is not in it", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    OrganizationPath { organization }: OrganizationPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<OrganizationDetailsResponse>, ApiError> {
    let organization = identifier(organization).await?;
    let details = state
        .usecase
        .get_organization(&caller, &organization)
        .await?;
    Ok(Json(details.into()))
}
