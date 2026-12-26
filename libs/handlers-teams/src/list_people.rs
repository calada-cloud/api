use axum::{
    Extension, Json,
    extract::{Query, State},
    http::Uri,
};
use calada_core::domain::person::{Caller, PeopleSearch};
use calada_handlers::{ApiError, ApiErrorResponse, AppState, Items, body::Problems};

use crate::{PeoplePath, response::PersonResponse};

#[utoipa::path(
    get,
    path = "/api/v1/people",
    operation_id = "listPeople",
    tag = crate::TAG,
    params(("search" = Option<String>, Query, max_length = 100, description = "Part of the name or of the identity, without regard to case or accents")),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The first 50 people, sorted by name", body = Items<PersonResponse>),
        (status = 400, description = "A parameter is unknown or malformed", body = ApiErrorResponse),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
        (status = 403, description = "Only owners of a team or of an organization find people", body = ApiErrorResponse),
        (status = 503, description = "The platform does not answer", body = ApiErrorResponse),
    )
)]
pub async fn handler(
    _: PeoplePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    uri: Uri,
) -> Result<Json<Items<PersonResponse>>, ApiError> {
    let search = search_of(&uri)?;
    let people = state.usecase.list_people(&caller, &search).await?;
    Ok(Json(people.into_iter().map(Into::into).collect()))
}

fn search_of(uri: &Uri) -> Result<PeopleSearch, ApiError> {
    let mut problems = Problems::default();
    let mut search = None;
    match Query::<Vec<(String, String)>>::try_from_uri(uri) {
        Ok(Query(parameters)) => {
            for (name, value) in parameters {
                if name != "search" {
                    problems.check(&name, Err::<(), _>("Unknown parameter."));
                } else if search.is_some() {
                    problems.check(&name, Err::<(), _>("Use it only once."));
                } else {
                    search = problems.check(&name, PeopleSearch::try_from(value));
                }
            }
        }
        Err(error) => {
            problems.check("", Err::<(), _>(error.body_text()));
        }
    }
    problems.into_result()?;
    Ok(search.unwrap_or_default())
}
