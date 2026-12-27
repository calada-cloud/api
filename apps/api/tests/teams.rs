#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{import, teams, with_platform};

#[tokio::test]
async fn a_team_is_seen_by_everybody_in_its_organization() {
    with_platform(async |platform| {
        let organizations = json!([{"id": "autre", "name": "Autre", "teams": [{
            "id": "ailleurs", "name": "Ailleurs", "members": [{"id": "tom", "name": "Tom Nguyen"}],
        }]}]);
        import(&platform.pool, organizations).await;
        for who in ["paul", "samira", "marc"] {
            let (status, body) = platform.get(who, "/teams/produit-web").await;
            assert_eq!(status, StatusCode::OK, "{who}");
            assert_eq!(body["projects"], json!([]));
            assert_eq!(body["members"].as_array().unwrap().len(), 3);
        }
        let (status, body) = platform.get("tom", "/teams/produit-web").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "not_found");
    })
    .await;
}

#[tokio::test]
async fn a_team_only_shows_the_projects_that_the_caller_can_open() {
    with_platform(async |platform| {
        platform.open_projects().await;
        for (who, project) in [("karim", "boutique"), ("samira", "statistiques")] {
            let path = format!("/projects/{project}/teams/donnees");
            let (status, _) = platform.put(who, &path, json!({"role": "viewer"})).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let project = |id, name| json!({"project": {"id": id, "name": name}, "role": "viewer"});
        let boutique = project("boutique", "Boutique");
        let statistiques = project("statistiques", "Statistiques");
        for (who, expected) in [
            ("lea", json!([boutique])),
            ("samira", json!([boutique, statistiques])),
            ("marc", json!([boutique, statistiques])),
        ] {
            let (_, team) = platform.get(who, "/teams/donnees").await;
            assert_eq!(team["projects"], expected, "{who}");
        }
    })
    .await;
}

#[tokio::test]
async fn an_unknown_team_is_not_found() {
    with_platform(async |platform| {
        for path in ["/teams/nothing", "/teams/No_Such"] {
            let (status, body) = platform.get("marc", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["code"], "not_found");
        }
    })
    .await;
}

#[tokio::test]
async fn the_people_of_the_platform_are_not_listed() {
    with_platform(async |platform| {
        for path in ["/people", "/people?search=lea"] {
            let (status, body) = platform.get_unknown("marc", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["code"], Value::from("not_found"));
        }
    })
    .await;
}

#[tokio::test]
async fn the_first_sign_in_is_kept() {
    with_platform(async |platform| {
        let signed_in =
            "SELECT coalesce(max(signed_in_at)::text, '') FROM directory.people WHERE id = 'lea'";
        assert_eq!(platform.text(signed_in).await, "");

        platform.get("lea", "/session").await;
        let first = platform.text(signed_in).await;
        assert_ne!(first, "");

        platform.get_as("lea", "Léa Durand", "/session").await;
        import(&platform.pool, teams()).await;
        assert_eq!(platform.text(signed_in).await, first);
    })
    .await;
}
