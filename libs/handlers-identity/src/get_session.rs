use axum::{Extension, Json};
use axum_extra::routing::TypedPath;
use calada_core::domain::person::{Caller, Person};
use calada_handlers::ApiErrorResponse;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath, Deserialize)]
#[typed_path("/session")]
pub struct SessionPath;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Session)]
pub struct SessionResponse {
    person: PersonResponse,
    infra: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Person)]
pub struct PersonResponse {
    id: String,
    name: String,
}

impl From<Person> for PersonResponse {
    fn from(person: Person) -> Self {
        Self {
            id: person.id.to_string(),
            name: person.name,
        }
    }
}

impl From<Caller> for SessionResponse {
    fn from(caller: Caller) -> Self {
        Self {
            person: caller.person.into(),
            infra: caller.infra,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/session",
    operation_id = "getSession",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The person who is signed in", body = SessionResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 503, description = "FerrisKey does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: SessionPath,
    Extension(caller): Extension<Caller>,
) -> Json<SessionResponse> {
    Json(caller.into())
}
