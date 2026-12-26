#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use futures::future::join_all;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const SERVICES: &str = "/projects/boutique/services";
const DATABASE: &str = "/projects/boutique/services/boutique-db";

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

/// Boutique, with a database of 2 cores, 4Gi of memory and 50Gi of storage.
async fn with_a_database(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;
        platform.enlarge("boutique").await;
        add(&platform, "boutique-db", resources("2", "4Gi", "50Gi")).await;
        test(platform).await;
    })
    .await;
}

async fn add(platform: &Platform, name: &str, resources: Value) {
    let request =
        json!({"kind": "database", "name": name, "version": "18", "resources": resources});
    let (status, _) = platform.post("lea", SERVICES, request).await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries.filter(|entry| entry["action"] == action).collect()
}

fn spec(platform: &Platform) -> Value {
    let postgres = platform.cluster.postgres("boutique", "boutique-db");
    postgres.unwrap()["spec"].clone()
}

#[tokio::test]
async fn only_the_fields_that_are_sent_change() {
    with_a_database(async |platform| {
        let before = spec(&platform);
        let larger = json!({"resources": resources("2", "8Gi", "50Gi")});
        let (status, seen) = platform.patch("lea", DATABASE, larger.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(seen["resources"]["memory"], "8Gi");
        assert_eq!(seen["lastRequest"]["state"], "pending");
        assert_eq!(seen["createdBy"]["name"], "Léa Martin");

        let mut expected = before;
        expected["resources"]["memory"] = json!("8Gi");
        assert_eq!(spec(&platform), expected);

        let backup = json!({"enabled": false, "schedule": "0 5 * * *", "retentionDays": 3});
        let change = json!({"copies": 2, "backupSettings": backup, "retainDays": 30});
        let (status, seen) = platform.patch("marc", DATABASE, change).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (&seen["copies"], &seen["retainDays"]),
            (&json!(2), &json!(30))
        );
        expected["replicas"] = json!(2);
        expected["backup"] = backup;
        expected["deletion"] = json!({"retainDays": 30});
        assert_eq!(spec(&platform), expected);

        let entries = entries(&platform, "service.update").await;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["outcome"], "allowed");
        assert_eq!(entries[0]["service"], "boutique-db");
        let memory = json!([{"path": "/resources/memory", "before": "4Gi", "after": "8Gi"}]);
        assert_eq!(entries[0]["changes"], memory);
        assert_eq!(entries[1]["changes"].as_array().unwrap().len(), 5);
    })
    .await;
}

#[tokio::test]
async fn a_change_above_the_quota_or_the_maximum_is_refused() {
    with_a_database(async |platform| {
        add(&platform, "stats-db", resources("10", "1Gi", "1Gi")).await;
        let before = spec(&platform);
        let change = json!({"resources": resources("5", "4Gi", "50Gi"), "copies": 2});
        let (status, body) = platform.patch("lea", DATABASE, change).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("quota_exceeded"))
        );
        let quota = &body["details"]["quota"];
        assert_eq!(quota["used"]["cpu"], "12");
        assert_eq!(quota["requested"]["cpu"], "8");
        assert_eq!(
            quota["missing"],
            json!({"cpu": "4", "memory": "0", "storage": "0"})
        );

        let change = json!({"resources": resources("2", "17Gi", "50Gi")});
        let (_, body) = platform.patch("lea", DATABASE, change).await;
        assert_eq!(body["code"], "maximum_exceeded");
        assert_eq!(body["details"]["requested"], json!({"memory": "17Gi"}));

        assert_eq!(spec(&platform), before);
        let entries = entries(&platform, "service.update").await;
        assert!(entries.iter().all(|entry| entry["outcome"] == "refused"));
        assert_eq!(entries[1]["error"]["code"], "maximum_exceeded");
        assert_eq!(entries[1]["changes"][0]["before"], "4Gi");
    })
    .await;
}

#[tokio::test]
async fn a_project_above_its_quota_can_still_lower_a_database() {
    with_a_database(async |platform| {
        sqlx::query("UPDATE quotas.limits SET cpu_millicores = 1000, memory_mib = 1024")
            .execute(&platform.pool)
            .await
            .unwrap();
        for lower in [
            json!({"resources": resources("2", "3Gi", "50Gi")}),
            json!({"resources": resources("1500m", "3Gi", "60Gi")}),
            json!({"retainDays": 1}),
        ] {
            let (status, _) = platform.patch("lea", DATABASE, lower).await;
            assert_eq!(status, StatusCode::OK);
        }
        let more = json!({"resources": resources("1500m", "3073Mi", "60Gi")});
        let (_, body) = platform.patch("lea", DATABASE, more).await;
        assert_eq!(body["code"], "quota_exceeded");
    })
    .await;
}

#[tokio::test]
async fn storage_never_shrinks() {
    with_a_database(async |platform| {
        let change = json!({"resources": resources("2", "4Gi", "49Gi")});
        let (status, body) = platform.patch("lea", DATABASE, change).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("storage_shrink"))
        );
        assert_eq!(spec(&platform)["resources"]["storage"], "50Gi");
        let entry = entries(&platform, "service.update").await.remove(0);
        assert_eq!(
            entry["error"],
            json!({"code": "storage_shrink", "details": {}})
        );
    })
    .await;
}

#[tokio::test]
async fn simultaneous_changes_never_exceed_the_quota() {
    with_a_database(async |platform| {
        for name in ["b-db", "c-db", "d-db", "e-db"] {
            add(&platform, name, resources("2", "4Gi", "1Gi")).await;
        }
        // 20Gi of 32Gi are used: 3 of the 5 databases can grow by 4Gi.
        let changes = ["boutique-db", "b-db", "c-db", "d-db", "e-db"].map(|name| {
            let storage = if name == "boutique-db" { "50Gi" } else { "1Gi" };
            let change = json!({"resources": resources("2", "8Gi", storage)});
            let platform = &platform;
            async move {
                let path = format!("{SERVICES}/{name}");
                platform.patch("lea", &path, change).await.0
            }
        });
        let answers = join_all(changes).await;
        let order = platform.text(
            "SELECT string_agg(outcome, ',' ORDER BY at) FROM audit.entries WHERE action = 'service.update'",
        );
        let first = ["allowed"; 3].join(",");
        assert_eq!(order.await, format!("{first},refused,refused"));
        let accepted = answers.iter().filter(|status| **status == StatusCode::OK);
        assert_eq!(accepted.count(), 3);
    })
    .await;
}

#[tokio::test]
async fn a_deleted_database_is_no_longer_a_service() {
    with_a_database(async |platform| {
        let (status, _) = platform.delete("lea", DATABASE).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(platform.cluster.postgreses(), 0);
        assert_eq!(
            platform.delete("lea", DATABASE).await.0,
            StatusCode::NOT_FOUND
        );
        let change = json!({"copies": 2});
        let (status, _) = platform.patch("lea", DATABASE, change).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let entries = entries(&platform, "service.delete").await;
        assert_eq!(entries[0]["outcome"], "allowed");
        let memory = json!({"path": "/resources/memory", "before": "4Gi", "after": null});
        assert!(entries[0]["changes"].as_array().unwrap().contains(&memory));
        assert_eq!(entries[1]["error"]["code"], "not_found");
    })
    .await;
}

#[tokio::test]
async fn a_viewer_and_a_stranger_change_nothing() {
    with_a_database(async |platform| {
        let copies = json!({"copies": 2});
        for (who, expected) in [
            ("paul", StatusCode::FORBIDDEN),
            ("samira", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(
                platform.patch(who, DATABASE, copies.clone()).await.0,
                expected
            );
            assert_eq!(platform.delete(who, DATABASE).await.0, expected);
        }
        assert_eq!(platform.cluster.postgreses(), 1);
        for action in ["service.update", "service.delete"] {
            let entries = entries(&platform, action).await;
            assert_eq!(entries.len(), 2);
            assert!(
                entries
                    .iter()
                    .all(|entry| entry["error"]["code"] == "forbidden")
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_malformed_change_is_refused() {
    with_a_database(async |platform| {
        for (body, path) in [
            (json!({}), ""),
            (json!({"version": "18"}), "/version"),
            (json!({"copies": null}), "/copies"),
            (json!({"copies": 0}), "/copies"),
            (json!({"retainDays": 91}), "/retainDays"),
            (json!({"resources": {"cpu": "1"}}), "/resources"),
            (
                json!({"resources": resources("0", "1Gi", "50Gi")}),
                "/resources/cpu",
            ),
            (
                json!({"backupSettings": {"enabled": true}}),
                "/backupSettings",
            ),
        ] {
            let (status, answer) = platform.patch("lea", DATABASE, body.clone()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(answer["details"]["fields"][0]["path"], path, "{body}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_silent_kubernetes_is_a_failure_and_not_a_change() {
    with_a_database(async |platform| {
        platform.cluster.fail(Failure::Down);
        let (status, _) = platform.patch("lea", DATABASE, json!({"copies": 2})).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            platform.delete("lea", DATABASE).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        for action in ["service.update", "service.delete"] {
            let entry = entries(&platform, action).await.remove(0);
            assert_eq!(
                (&entry["outcome"], &entry["error"]["code"]),
                (&json!("failed"), &json!("unavailable"))
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_change_whose_answer_is_lost_is_read_again() {
    with_a_database(async |platform| {
        platform.cluster.fail(Failure::LostChanges);
        let (status, seen) = platform.patch("lea", DATABASE, json!({"copies": 2})).await;
        assert_eq!((status, &seen["copies"]), (StatusCode::OK, &json!(2)));
        assert_eq!(
            platform.delete("lea", DATABASE).await.0,
            StatusCode::NO_CONTENT
        );
        for action in ["service.update", "service.delete"] {
            assert_eq!(entries(&platform, action).await[0]["outcome"], "allowed");
        }
    })
    .await;
}
