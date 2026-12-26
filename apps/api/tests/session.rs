#![allow(clippy::unwrap_used)]

mod support;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use calada_api::router::router;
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
    testing::{FakeCluster, with_database},
};
use calada_handlers::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::contract;
use tower::ServiceExt;

fn api(pool: &PgPool, issuer: &FakeIssuer) -> Router {
    let marc = PersonId::try_from("marc".to_owned()).unwrap();
    let verifier = FerrisKeyVerifier::new(
        issuer.issuer(),
        AUDIENCE,
        &Authorities::default(),
        KeyRefresh::default(),
    );
    let state = AppState {
        usecase: CaladaUseCase::new(
            pool.clone(),
            FakeCluster::default().platform(),
            InfraTeam::from_iter([marc]),
            Resources::default(),
        ),
        verifier: verifier.unwrap(),
    };
    router(state, &[]).unwrap()
}

async fn session(api: &Router, token: &str) -> (StatusCode, Value) {
    let request = Request::get("/api/v1/session")
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body = serde_json::from_slice(&body).unwrap();
    contract::check(&Method::GET, "/session", status, &body);
    (status, body)
}

async fn people(pool: &PgPool) -> Vec<(String, String)> {
    let sql = "SELECT id, name FROM directory.people ORDER BY id";
    sqlx::query_as(sql).fetch_all(pool).await.unwrap()
}

#[tokio::test]
async fn the_session_tells_who_is_signed_in() {
    with_database(async |pool| {
        let issuer = FakeIssuer::start().await;
        let api = api(&pool, &issuer);
        for (subject, infra) in [("lea", false), ("marc", true)] {
            let answer = session(&api, &issuer.token(subject)).await;
            let person = json!({"id": subject, "name": "Léa Martin"});
            assert_eq!(
                answer,
                (StatusCode::OK, json!({"person": person, "infra": infra}))
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_person_is_known_after_their_first_request() {
    with_database(async |pool| {
        let issuer = FakeIssuer::start().await;
        let api = api(&pool, &issuer);
        let mut expired = issuer.claims("tom");
        expired["exp"] = json!(1);
        session(&api, &issuer.key.sign(&expired)).await;
        assert_eq!(people(&pool).await, []);

        for _ in 0..2 {
            session(&api, &issuer.token("lea")).await;
        }
        assert_eq!(people(&pool).await, [("lea".into(), "Léa Martin".into())]);

        let mut married = issuer.claims("lea");
        married["family_name"] = json!("Girard");
        session(&api, &issuer.key.sign(&married)).await;
        assert_eq!(people(&pool).await, [("lea".into(), "Léa Girard".into())]);
    })
    .await;
}

#[tokio::test]
async fn nobody_signs_in_without_a_database() {
    with_database(async |pool| {
        let issuer = FakeIssuer::start().await;
        let api = api(&pool, &issuer);
        pool.close().await;
        let (status, body) = session(&api, &issuer.token("lea")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "unavailable");
    })
    .await;
}

#[test]
#[should_panic(expected = "is a required property")]
fn an_answer_that_leaves_the_contract_is_noticed() {
    let body = json!({"person": {"id": "lea", "name": "Léa Martin"}});
    contract::check(&Method::GET, "/session", StatusCode::OK, &body);
}
