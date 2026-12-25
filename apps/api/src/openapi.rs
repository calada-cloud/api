use calada_handlers::{ApiErrorResponse, health};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(title = "Calada API"),
    paths(health::live, health::ready),
    components(schemas(ApiErrorResponse)),
    tags((name = health::TAG, description = "Whether the API can serve requests"))
)]
pub struct ApiDoc;
