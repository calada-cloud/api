use calada_handlers::{ApiErrorResponse, health};
use calada_handlers_identity::{self as identity, get_session};
use utoipa::{
    Modify, OpenApi,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};

#[derive(OpenApi)]
#[openapi(
    info(title = "Calada API"),
    paths(health::live, health::ready, get_session::handler),
    components(schemas(ApiErrorResponse)),
    modifiers(&Security),
    tags(
        (name = health::TAG, description = "Whether the API can serve requests"),
        (name = identity::TAG, description = "The person who is signed in"),
    )
)]
pub struct ApiDoc;

struct Security;

impl Modify for Security {
    fn modify(&self, document: &mut utoipa::openapi::OpenApi) {
        let bearer = HttpBuilder::new()
            .scheme(HttpAuthScheme::Bearer)
            .bearer_format("JWT")
            .build();
        document
            .components
            .get_or_insert_default()
            .add_security_scheme("bearer", SecurityScheme::Http(bearer));
    }
}
