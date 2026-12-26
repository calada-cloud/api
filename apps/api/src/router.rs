use anyhow::Context;
use axum::{Json, Router, http::HeaderValue, middleware, routing::get};
use calada_handlers::{AppState, auth::authenticate, errors, health};
use calada_handlers_audit as audit;
use calada_handlers_catalog as catalog;
use calada_handlers_identity as identity;
use calada_handlers_organizations as organizations;
use calada_handlers_platform as platform;
use calada_handlers_projects as projects;
use calada_handlers_quotas as quotas;
use calada_handlers_services as services;
use calada_handlers_teams as teams;
use tower_http::{
    cors::{AllowHeaders, AllowMethods, CorsLayer},
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;
use utoipa::OpenApi;
use utoipa_scalar::{Scalar, Servable};

use crate::openapi::ApiDoc;

pub fn router(state: AppState, allowed_origins: &[String]) -> anyhow::Result<Router> {
    let origins = allowed_origins
        .iter()
        .map(|origin| {
            HeaderValue::from_str(origin)
                .with_context(|| format!("invalid allowed origin {origin}"))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let signed_in = identity::router()
        .merge(catalog::router())
        .merge(organizations::router())
        .merge(teams::router())
        .merge(projects::router())
        .merge(services::router())
        .merge(quotas::router())
        .merge(platform::router())
        .merge(audit::router())
        .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));

    Ok(Router::new()
        .merge(health::router())
        .nest("/api/v1", signed_in)
        .route(
            "/api-docs/openapi.json",
            get(|| async { Json(ApiDoc::openapi()) }),
        )
        .merge(Scalar::with_url("/docs", ApiDoc::openapi()))
        .fallback(errors::not_found)
        .method_not_allowed_fallback(errors::not_found)
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods(AllowMethods::mirror_request())
                .allow_headers(AllowHeaders::mirror_request()),
        )
        .layer(TraceLayer::new_for_http().on_response(DefaultOnResponse::new().level(Level::INFO)))
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::{
        body::{Body, to_bytes},
        http::{
            Request, StatusCode,
            header::{AUTHORIZATION, WWW_AUTHENTICATE},
        },
    };
    use calada_auth::{
        Authorities, FerrisKeyVerifier, KeyRefresh,
        testing::{AUDIENCE, FakeIssuer},
    };
    use calada_core::{
        CaladaUseCase,
        domain::{
            person::{InfraTeam, PersonId},
            resources::Resources,
        },
        testing::FakeCluster,
    };
    use serde_json::{Value, json};
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use super::*;

    const NO_ISSUER: &str = "http://127.0.0.1:1/realms/calada";

    fn without_a_database(issuer: &str) -> Router {
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy("postgres://nobody@127.0.0.1:1/none")
            .unwrap();
        let marc = PersonId::try_from("marc".to_owned()).unwrap();
        router(
            AppState {
                usecase: CaladaUseCase::new(
                    pool,
                    FakeCluster::default().platform(),
                    InfraTeam::from_iter([marc]),
                    Resources::default(),
                ),
                verifier: FerrisKeyVerifier::new(
                    issuer,
                    AUDIENCE,
                    &Authorities::default(),
                    KeyRefresh::default(),
                )
                .unwrap(),
            },
            &[],
        )
        .unwrap()
    }

    async fn send(app: Router, request: Request<Body>) -> (StatusCode, Value) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let challenge = response.headers().contains_key(WWW_AUTHENTICATE);
        assert_eq!(challenge, status == StatusCode::UNAUTHORIZED);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn get(app: Router, path: &str) -> (StatusCode, Value) {
        send(app, Request::get(path).body(Body::empty()).unwrap()).await
    }

    async fn session(issuer: &str, token: &str) -> (StatusCode, Value) {
        let request = Request::get("/api/v1/session")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        send(without_a_database(issuer), request).await
    }

    #[tokio::test]
    async fn an_unreachable_database_makes_the_api_unavailable_but_alive() {
        let (status, body) = get(without_a_database(NO_ISSUER), "/health/ready").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            json!({
                "code": "unavailable",
                "message": "The platform does not answer. Try again later.",
                "status": 503,
                "details": {},
            })
        );

        let (status, _) = get(without_a_database(NO_ISSUER), "/health/live").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn an_unknown_path_or_method_answers_the_error_of_the_contract() {
        for request in [
            Request::get("/api/v1/nothing"),
            Request::delete("/api/v1/session"),
        ] {
            let request = request.body(Body::empty()).unwrap();
            let (status, body) = send(without_a_database(NO_ISSUER), request).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["code"], "not_found");
            assert_eq!(body["details"], json!({}));
        }
    }

    #[tokio::test]
    async fn without_a_valid_token_nobody_is_signed_in() {
        let expected = json!({
            "code": "unauthenticated",
            "message": "Sign in to continue.",
            "status": 401,
            "details": {},
        });
        let (status, body) = get(without_a_database(NO_ISSUER), "/api/v1/session").await;
        assert_eq!((status, &body), (StatusCode::UNAUTHORIZED, &expected));

        let issuer = FakeIssuer::start().await;
        let mut claims = issuer.claims("lea");
        claims["exp"] = json!(1);
        let (status, body) = session(issuer.issuer(), &issuer.key.sign(&claims)).await;
        assert_eq!((status, &body), (StatusCode::UNAUTHORIZED, &expected));
    }

    #[tokio::test]
    async fn a_silent_ferriskey_is_not_mistaken_for_a_bad_token() {
        let issuer = FakeIssuer::start().await;
        issuer.set_down(true);
        let (status, body) = session(issuer.issuer(), &issuer.token("lea")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "unavailable");
    }
}
