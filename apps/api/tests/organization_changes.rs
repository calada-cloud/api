#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const EXEMPLE: &str = "/organizations/exemple";
const LABO: &str = "/organizations/exemple-labo";

async fn with_an_owner(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let mut organizations = teams();
        organizations[0]["members"] =
            json!([{"id": "olivia", "name": "Olivia Roux", "role": "owner"}]);
        import(&platform.pool, organizations).await;
        test(platform).await;
    })
    .await;
}

fn named(name: &str) -> Value {
    json!({ "name": name })
}

async fn create(platform: &Platform, who: &str, name: &str) -> (StatusCode, Value) {
    platform.post(who, "/organizations", named(name)).await
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'changes', changes,
                   'error', error->>'code')
               FROM audit.entries WHERE action = $1 ORDER BY at, id";
    let query = sqlx::query_scalar(sql).bind(action);
    query.fetch_all(&platform.pool).await.unwrap()
}

fn entry(actor: &str, outcome: &str, organization: Value, changes: Value, error: Value) -> Value {
    json!({
        "actor": actor, "outcome": outcome, "organization": organization, "team": null,
        "changes": changes, "error": error,
    })
}

fn name_change(before: Value, after: &str) -> Value {
    json!([{"path": "/name", "before": before, "after": after}])
}

async fn read_by_infra(platform: &Platform, action: &str) -> Vec<Value> {
    let path = format!("/audit-log?action={action}");
    let (status, page) = platform.get("marc", &path).await;
    assert_eq!(status, StatusCode::OK);
    page["items"].as_array().unwrap().clone()
}

#[tokio::test]
async fn the_infra_team_creates_an_organization_with_a_quota_of_zero() {
    with_platform(async |platform| {
        let (status, organization) = create(&platform, "marc", " Exemple Labo ").await;
        assert_eq!(status, StatusCode::CREATED);
        let expected =
            json!({"id": "exemple-labo", "name": "Exemple Labo", "role": null, "members": []});
        assert_eq!(organization, expected);
        assert_eq!(platform.get("marc", LABO).await, (StatusCode::OK, expected));

        let (status, quota) = platform.get("marc", &format!("{LABO}/quota")).await;
        assert_eq!(status, StatusCode::OK);
        let zero = json!({"cpu": "0", "memory": "0", "storage": "0"});
        assert_eq!(quota["limit"], zero);
        assert_eq!(quota["given"], zero);
        assert_eq!(quota["projects"], json!([]));

        let changes = name_change(Value::Null, "Exemple Labo");
        let expected = entry(
            "marc",
            "allowed",
            json!("exemple-labo"),
            changes,
            Value::Null,
        );
        assert_eq!(entries(&platform, "organization.create").await, [expected]);
    })
    .await;
}

#[tokio::test]
async fn the_name_of_another_organization_is_taken() {
    with_platform(async |platform| {
        for name in ["Exemple", "EXEMPLE", "Éxemple"] {
            let (status, body) = create(&platform, "marc", name).await;
            assert_eq!(status, StatusCode::CONFLICT, "{name}");
            assert_eq!(body["code"], "name_taken");
            assert_eq!(body["details"], json!({"takenBy": "organization"}));
        }
        let written = entries(&platform, "organization.create").await;
        assert_eq!(written.len(), 3);
        let changes = name_change(Value::Null, "Exemple");
        let expected = entry("marc", "refused", Value::Null, changes, json!("name_taken"));
        assert_eq!(written[0], expected);
    })
    .await;
}

#[tokio::test]
async fn one_name_makes_one_organization_even_when_asked_many_times_at_once() {
    with_platform(async |platform| {
        let requests = (0..8).map(|_| create(&platform, "marc", "Atelier"));
        let answers = futures::future::join_all(requests).await;
        let count = |code| answers.iter().filter(|(status, _)| *status == code).count();
        assert_eq!(count(StatusCode::CREATED), 1);
        assert_eq!(count(StatusCode::CONFLICT), 7);
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_creates_an_organization() {
    with_an_owner(async |platform| {
        for who in ["olivia", "stranger"] {
            let (status, body) = create(&platform, who, "Atelier").await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["code"], "forbidden");
        }
        let changes = name_change(Value::Null, "Atelier");
        let expected = entry(
            "olivia",
            "refused",
            Value::Null,
            changes,
            json!("forbidden"),
        );
        let written = entries(&platform, "organization.create").await;
        assert_eq!(written.len(), 2);
        assert_eq!(written[0], expected);
        let read = read_by_infra(&platform, "organization.create").await;
        assert_eq!(read[0]["organization"], Value::Null);
        let path = format!("/audit-log/{}", read[0]["id"].as_str().unwrap());
        assert_eq!(platform.get("olivia", &path).await.0, StatusCode::NOT_FOUND);
    })
    .await;
}

#[tokio::test]
async fn an_organization_with_a_project_is_not_deleted() {
    with_platform(async |platform| {
        platform.open_project("Boutique").await;
        let (status, body) = platform.delete("marc", EXEMPLE).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "not_empty");
        assert_eq!(platform.get("marc", EXEMPLE).await.0, StatusCode::OK);
        let expected = entry(
            "marc",
            "refused",
            json!("exemple"),
            json!([]),
            json!("not_empty"),
        );
        assert_eq!(entries(&platform, "organization.delete").await, [expected]);
    })
    .await;
}

#[tokio::test]
async fn an_organization_without_projects_is_deleted_and_stays_in_the_audit_log() {
    with_platform(async |platform| {
        platform
            .cluster
            .set_node("lame-1", true, "64", "256Gi", "4Ti");
        create(&platform, "marc", "Exemple Labo").await;
        let member = format!("{LABO}/members/lea");
        let (status, _) = platform
            .put("marc", &member, json!({"role": "owner"}))
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let members = json!([{
            "id": "exemple-labo", "name": "Exemple Labo",
            "members": [{"id": "lea", "name": "Léa Martin", "role": "member"}],
            "teams": [{"id": "labo", "name": "Labo", "members": [{"id": "lea", "name": "Léa Martin"}]}],
        }]);
        import(&platform.pool, members).await;
        let (status, _) = platform
            .put("marc", &member, json!({"role": "owner"}))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let limit = json!({"limit": {"cpu": "4", "memory": "8Gi", "storage": "100Gi"}});
        let (status, _) = platform.put("marc", &format!("{LABO}/quota"), limit).await;
        assert_eq!(status, StatusCode::OK);

        assert_eq!(
            platform.delete("marc", LABO).await,
            (StatusCode::NO_CONTENT, Value::Null)
        );
        assert_eq!(platform.get("marc", LABO).await.0, StatusCode::NOT_FOUND);
        let (status, _) = platform.get("marc", "/teams/labo").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(platform.delete("marc", LABO).await.0, StatusCode::NOT_FOUND);
        let (_, quotas) = platform.get("marc", "/organization-quotas").await;
        assert_eq!(quotas["items"].as_array().unwrap().len(), 1);

        for action in [
            "organization.create",
            "organization.delete",
            "organization_member.set",
            "organization_quota.update",
        ] {
            let read = read_by_infra(&platform, action).await;
            assert_eq!(read.len(), 1, "{action}");
            let expected = json!({"id": "exemple-labo", "name": "Exemple Labo"});
            assert_eq!(read[0]["organization"], expected);
        }
    })
    .await;
}

#[tokio::test]
async fn a_deleted_organization_keeps_its_identifier() {
    with_platform(async |platform| {
        create(&platform, "marc", "Atelier").await;
        platform.delete("marc", "/organizations/atelier").await;
        for identifier in ["atelier-2", "atelier-3"] {
            let (status, organization) = create(&platform, "marc", "Atelier").await;
            assert_eq!(status, StatusCode::CREATED);
            assert_eq!(organization["id"], identifier);
            assert_eq!(
                create(&platform, "marc", "Atelier").await.0,
                StatusCode::CONFLICT
            );
            let path = format!("/organizations/{identifier}");
            platform.delete("marc", &path).await;
        }
    })
    .await;
}

#[tokio::test]
async fn a_rename_keeps_the_identifier() {
    with_an_owner(async |platform| {
        let (status, organization) = platform
            .patch("olivia", EXEMPLE, named("Exemple Groupe"))
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(organization["id"], "exemple");
        assert_eq!(organization["name"], "Exemple Groupe");
        assert_eq!(organization["role"], "owner");
        assert!(!organization["members"].as_array().unwrap().is_empty());

        let changes = name_change(json!("Exemple"), "Exemple Groupe");
        let expected = entry("olivia", "allowed", json!("exemple"), changes, Value::Null);
        assert_eq!(entries(&platform, "organization.update").await, [expected]);

        let (status, organization) = create(&platform, "marc", "Exemple").await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(organization["id"], "exemple-2");

        let taken = platform.patch("olivia", EXEMPLE, named("éxemple")).await;
        assert_eq!(taken.0, StatusCode::CONFLICT);
        assert_eq!(taken.1["details"], json!({"takenBy": "organization"}));
        let same = platform
            .patch("olivia", EXEMPLE, named("Exemple groupe"))
            .await;
        assert_eq!(same.0, StatusCode::OK);
        assert_eq!(
            create(&platform, "marc", "Exemple Groupe").await.0,
            StatusCode::CONFLICT
        );
    })
    .await;
}

#[tokio::test]
async fn only_owners_and_the_infra_team_rename_an_organization() {
    with_an_owner(async |platform| {
        let (status, body) = platform.patch("karim", EXEMPLE, named("Autre")).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::FORBIDDEN, &json!("forbidden"))
        );
        let (status, body) = platform.patch("stranger", EXEMPLE, named("Autre")).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::NOT_FOUND, &json!("not_found"))
        );
        let written = entries(&platform, "organization.update").await;
        assert_eq!(written.len(), 2);
        for entry in written {
            assert_eq!(entry["outcome"], "refused");
            assert_eq!(entry["error"], "forbidden");
        }
        let nowhere = platform
            .patch("marc", "/organizations/nowhere", named("Autre"))
            .await;
        assert_eq!(nowhere.0, StatusCode::NOT_FOUND);
        let malformed = platform.patch("olivia", EXEMPLE, named("!")).await;
        assert_eq!(malformed.0, StatusCode::BAD_REQUEST);
        assert_eq!(malformed.1["details"]["fields"][0]["path"], "/name");
        let (status, _) = platform.patch("marc", EXEMPLE, named("Autre")).await;
        assert_eq!(status, StatusCode::OK);
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_deletes_an_organization() {
    with_an_owner(async |platform| {
        for who in ["olivia", "karim"] {
            let (status, body) = platform.delete(who, EXEMPLE).await;
            assert_eq!(
                (status, &body["code"]),
                (StatusCode::FORBIDDEN, &json!("forbidden"))
            );
        }
        let (status, _) = platform.delete("stranger", EXEMPLE).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let written = entries(&platform, "organization.delete").await;
        assert_eq!(written.len(), 3);
        assert!(written.iter().all(|entry| entry["error"] == "forbidden"));
    })
    .await;
}

#[tokio::test]
async fn an_organization_in_which_a_project_is_being_created_is_not_deleted() {
    with_platform(async |platform| {
        platform.cluster.fail(Failure::Down);
        platform.create_project("karim", "Prototype").await;
        platform.cluster.fail(None);
        assert_eq!(platform.pending().await, 1);
        let (status, body) = platform.delete("marc", EXEMPLE).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("not_empty"))
        );
    })
    .await;
}

#[tokio::test]
async fn an_import_records_the_identifiers_that_it_gives() {
    with_platform(async |platform| {
        let organizations = json!([{"id": "atelier", "name": "Atelier", "teams": []}]);
        import(&platform.pool, organizations.clone()).await;
        platform.delete("marc", "/organizations/atelier").await;
        let (_, organization) = create(&platform, "marc", "Atelier").await;
        assert_eq!(organization["id"], "atelier-2");

        import(&platform.pool, organizations).await;
        let (status, _) = platform.get("marc", "/organizations/atelier").await;
        assert_eq!(status, StatusCode::OK);
    })
    .await;
}
