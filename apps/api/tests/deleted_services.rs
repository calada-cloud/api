#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const SERVICES: &str = "/projects/boutique/services";
const DATABASE: &str = "/projects/boutique/services/stats-db";
const DELETED: &str = "/projects/boutique/deleted-services";
const RECOVER: &str = "/projects/boutique/deleted-services/stats-db/recover";
const QUOTA: &str = "/projects/boutique/quota";
const DELETED_AT: &str = "2026-12-26T10:00:00Z";

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

fn request(name: &str) -> Value {
    json!({
        "kind": "database", "name": name, "version": "18", "copies": 2,
        "resources": resources("2", "4Gi", "50Gi"),
    })
}

fn spec(cpu: &str) -> Value {
    json!({"version": "17", "resources": resources(cpu, "2Gi", "20Gi")})
}

fn deleted(recoverable_until: Value) -> Value {
    json!({
        "kind": "database", "project": "boutique", "name": "stats-db", "version": "18",
        "copies": 2, "resources": resources("2", "4Gi", "50Gi"),
        "deletedAt": DELETED_AT, "recoverableUntil": recoverable_until,
    })
}

/// Karim's team, with the project Boutique.
async fn with_boutique(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;
        platform.enlarge("boutique").await;
        test(platform).await;
    })
    .await;
}

/// With `stats-db`, of 2 copies of 2 cores, 4Gi of memory and 50Gi of storage.
async fn with_a_database(test: impl AsyncFnOnce(Platform)) {
    with_boutique(async |platform| {
        let (status, _) = platform.post("lea", SERVICES, request("stats-db")).await;
        assert_eq!(status, StatusCode::CREATED);
        test(platform).await;
    })
    .await;
}

async fn with_a_deleted_database(test: impl AsyncFnOnce(Platform)) {
    with_a_database(async |platform| {
        let (status, _) = platform.delete("lea", DATABASE).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        test(platform).await;
    })
    .await;
}

async fn items(platform: &Platform, path: &str) -> Vec<Value> {
    let (status, body) = platform.get("paul", path).await;
    assert_eq!(status, StatusCode::OK);
    body["items"].as_array().unwrap().clone()
}

async fn quota(platform: &Platform) -> Value {
    let (status, quota) = platform.get("paul", QUOTA).await;
    assert_eq!(status, StatusCode::OK);
    quota
}

fn consumer(deleted: bool) -> Value {
    json!({
        "kind": "database", "name": "stats-db",
        "deleted": deleted, "resources": resources("4", "8Gi", "100Gi"),
    })
}

async fn recoveries(platform: &Platform) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries
        .filter(|entry| entry["action"] == "service.recover")
        .collect()
}

#[tokio::test]
async fn a_deleted_database_keeps_its_data_until_a_confirmed_date() {
    with_a_deleted_database(async |platform| {
        assert_eq!(items(&platform, DELETED).await, [deleted(Value::Null)]);
        assert!(items(&platform, SERVICES).await.is_empty());

        let erase_at = "2027-01-02T10:00:00Z";
        platform
            .cluster
            .confirm_erasure("boutique", "stats-db", erase_at);
        assert_eq!(items(&platform, DELETED).await, [deleted(json!(erase_at))]);
    })
    .await;
}

#[tokio::test]
async fn a_deleted_database_still_counts_until_it_is_erased() {
    with_a_deleted_database(async |platform| {
        let counted = quota(&platform).await;
        assert_eq!(counted["used"], resources("4", "8Gi", "100Gi"));
        assert_eq!(counted["consumers"], json!([consumer(true)]));
        let (_, everyone) = platform.get("marc", "/quotas").await;
        let of_boutique = |quota: &&Value| quota["project"]["id"] == "boutique";
        let listed = everyone["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(of_boutique);
        assert_eq!(listed, Some(&counted));

        platform.cluster.erase("boutique", "stats-db");
        assert!(items(&platform, DELETED).await.is_empty());
        let freed = quota(&platform).await;
        assert_eq!(freed["used"], resources("0", "0", "0"));
        assert_eq!(freed["consumers"], json!([]));
    })
    .await;
}

#[tokio::test]
async fn a_database_being_deleted_is_already_a_deleted_one() {
    with_a_database(async |platform| {
        platform.cluster.start_deletion("boutique", "stats-db");
        assert!(items(&platform, SERVICES).await.is_empty());
        for (status, _) in [
            platform.get("lea", DATABASE).await,
            platform.patch("lea", DATABASE, json!({"copies": 1})).await,
            platform.delete("lea", DATABASE).await,
        ] {
            assert_eq!(status, StatusCode::NOT_FOUND);
        }
        let found = items(&platform, DELETED).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["name"], "stats-db");
        assert_eq!(found[0]["recoverableUntil"], Value::Null);
        assert_eq!(quota(&platform).await["consumers"], json!([consumer(true)]));

        let source = platform.cluster.postgres("boutique", "stats-db").unwrap();
        platform.cluster.add_deleted_service(
            "boutique",
            "stats-db",
            source["spec"].clone(),
            DELETED_AT,
        );
        assert_eq!(items(&platform, DELETED).await, [deleted(Value::Null)]);
        assert_eq!(quota(&platform).await["consumers"], json!([consumer(true)]));
    })
    .await;
}

#[tokio::test]
async fn a_recovered_database_comes_back_and_counts_once() {
    with_a_deleted_database(async |platform| {
        let (status, recovered) = platform.post("lea", RECOVER, Value::Null).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(recovered["availability"], "starting");
        assert_eq!(recovered["lastRequest"]["state"], "pending");
        assert_eq!(recovered["createdBy"], Value::Null);
        assert_eq!(recovered["access"]["items"], json!([]));
        assert_eq!(recovered["name"], "stats-db");
        assert_eq!(recovered["copies"], 2);
        let source = platform
            .cluster
            .deleted_service("boutique", "stats-db")
            .unwrap();
        assert_eq!(source["spec"]["recover"], true);
        assert_eq!(
            platform.post("lea", RECOVER, Value::Null).await.0,
            StatusCode::CREATED
        );

        platform.cluster.finish_recovery("boutique", "stats-db");
        assert_eq!(items(&platform, SERVICES).await.len(), 1);
        assert!(items(&platform, DELETED).await.is_empty());
        let once = json!([consumer(false)]);
        assert_eq!(quota(&platform).await["consumers"], once);

        platform.cluster.erase("boutique", "stats-db");
        assert_eq!(quota(&platform).await["consumers"], once);

        let entry = recoveries(&platform).await.remove(0);
        assert_eq!(entry["outcome"], "allowed");
        assert_eq!(entry["actor"], "lea");
        assert_eq!(entry["service"], "stats-db");
        let set = |path: &str, after: Value| json!({"path": path, "before": null, "after": after});
        assert_eq!(
            entry["changes"],
            json!([
                set("/version", json!("18")),
                set("/resources/cpu", json!("2")),
                set("/resources/memory", json!("4Gi")),
                set("/resources/storage", json!("50Gi")),
                set("/copies", json!(2)),
            ])
        );
    })
    .await;
}

#[tokio::test]
async fn the_quota_never_refuses_a_recovery() {
    with_boutique(async |platform| {
        let cluster = &platform.cluster;
        cluster.add_deleted_service("boutique", "stats-db", spec("10"), DELETED_AT);
        cluster.add_postgres("boutique", "big-db", spec("10"));
        assert_eq!(quota(&platform).await["used"]["cpu"], "20");

        let (status, _) = platform.post("karim", RECOVER, Value::Null).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn the_name_of_a_deleted_database_is_taken() {
    with_a_deleted_database(async |platform| {
        let (status, body) = platform.post("lea", SERVICES, request("stats-db")).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("name_taken"))
        );
        assert_eq!(body["details"]["takenBy"], "deleted_service");

        platform.cluster.erase("boutique", "stats-db");
        let (status, _) = platform.post("lea", SERVICES, request("stats-db")).await;
        assert_eq!(status, StatusCode::CREATED);
    })
    .await;
}

#[tokio::test]
async fn the_last_deleted_comes_first() {
    with_boutique(async |platform| {
        for (name, at) in [
            ("b-db", "2026-12-20T10:00:00Z"),
            ("c-db", "2026-12-22T10:00:00Z"),
            ("a-db", "2026-12-20T10:00:00Z"),
        ] {
            platform
                .cluster
                .add_deleted_service("boutique", name, spec("1"), at);
        }
        let found = items(&platform, DELETED).await;
        let names = found.iter().map(|it| &it["name"]).collect::<Vec<_>>();
        assert_eq!(names, ["c-db", "a-db", "b-db"]);
    })
    .await;
}

#[tokio::test]
async fn only_those_who_change_services_recover_one() {
    with_a_deleted_database(async |platform| {
        assert_eq!(items(&platform, DELETED).await.len(), 1);
        let (status, _) = platform.post("paul", RECOVER, Value::Null).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            platform.get("samira", DELETED).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            platform.post("samira", RECOVER, Value::Null).await.0,
            StatusCode::NOT_FOUND
        );
        let source = platform.cluster.deleted_service("boutique", "stats-db");
        assert_eq!(source.unwrap()["spec"]["recover"], false);

        assert_eq!(platform.get("marc", DELETED).await.0, StatusCode::OK);
        assert_eq!(
            platform.post("marc", RECOVER, Value::Null).await.0,
            StatusCode::CREATED
        );
    })
    .await;
}

#[tokio::test]
async fn each_recovery_of_a_known_project_is_written_once() {
    with_a_deleted_database(async |platform| {
        let unknown = "/projects/boutique/deleted-services/nothing-db/recover";
        assert_eq!(
            platform.post("lea", unknown, Value::Null).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            platform.post("paul", RECOVER, Value::Null).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            platform.post("lea", RECOVER, Value::Null).await.0,
            StatusCode::CREATED
        );
        let entries = recoveries(&platform).await;
        let seen = entries
            .iter()
            .map(|entry| (&entry["outcome"], &entry["error"]["code"]))
            .collect::<Vec<_>>();
        assert_eq!(
            seen,
            [
                (&json!("refused"), &json!("not_found")),
                (&json!("refused"), &json!("forbidden")),
                (&json!("allowed"), &Value::Null),
            ]
        );
        assert_eq!(entries[0]["changes"], json!([]));
        assert_eq!(entries[1]["changes"], json!([]));
    })
    .await;
}

#[tokio::test]
async fn a_silent_kubernetes_recovers_nothing() {
    with_a_deleted_database(async |platform| {
        platform.cluster.fail(Failure::Down);
        assert_eq!(
            platform.get("lea", DELETED).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            platform.post("lea", RECOVER, Value::Null).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        let entry = recoveries(&platform).await.remove(0);
        assert_eq!(entry["outcome"], "failed");
    })
    .await;
}
