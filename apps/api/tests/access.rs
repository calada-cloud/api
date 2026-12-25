#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use futures::future::join_all;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const DATABASE: &str = "/projects/boutique/services/boutique-db";

async fn with_a_database(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;
        let request = json!({
            "kind": "database", "name": "boutique-db", "version": "18",
            "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
        });
        let services = "/projects/boutique/services";
        let (status, _) = platform.post("lea", services, request).await;
        assert_eq!(status, StatusCode::CREATED);
        test(platform).await;
    })
    .await;
}

fn access(kind: &str, id: &str) -> String {
    format!("{DATABASE}/access/{kind}/{id}")
}

async fn grant(platform: &Platform, kind: &str, id: &str, role: &str) -> StatusCode {
    let body = json!({ "role": role });
    platform.put("lea", &access(kind, id), body).await.0
}

fn listed(platform: &Platform) -> Value {
    let postgres = platform.cluster.postgres("boutique", "boutique-db");
    postgres.unwrap()["spec"]["access"].clone()
}

async fn access_entries(platform: &Platform) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries
        .filter(|entry| entry["action"].as_str().unwrap().starts_with("access."))
        .collect()
}

#[tokio::test]
async fn an_access_is_given_changed_and_removed() {
    with_a_database(async |platform| {
        assert_eq!(grant(&platform, "Application", "boutique-api", "admin").await, StatusCode::NO_CONTENT);
        assert_eq!(grant(&platform, "User", "samira", "write").await, StatusCode::NO_CONTENT);
        let (_, seen) = platform.get("paul", DATABASE).await;
        assert_eq!(
            seen["access"],
            json!({"state": "unconfirmed", "items": [
                {"kind": "Application", "id": "boutique-api", "name": "boutique-api", "role": "admin"},
                {"kind": "User", "id": "samira", "name": "Samira Benali", "role": "write"},
            ]})
        );

        for _ in 0..2 {
            assert_eq!(grant(&platform, "User", "samira", "read").await, StatusCode::NO_CONTENT);
        }
        let api = json!({"kind": "Application", "name": "boutique-api", "role": "admin"});
        let samira = json!({"kind": "User", "name": "samira", "role": "read"});
        assert_eq!(listed(&platform), json!([api, samira]));

        for _ in 0..2 {
            let (status, _) = platform.delete("marc", &access("User", "samira")).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        assert_eq!(listed(&platform), json!([api]));

        let entries = access_entries(&platform).await;
        let change = |before: Value, after: Value| json!([{"path": "/role", "before": before, "after": after}]);
        let expected = [
            ("access.grant", change(Value::Null, json!("admin"))),
            ("access.grant", change(Value::Null, json!("write"))),
            ("access.grant", change(json!("write"), json!("read"))),
            ("access.grant", json!([])),
            ("access.revoke", change(json!("read"), Value::Null)),
            ("access.revoke", json!([])),
        ];
        assert_eq!(entries.len(), expected.len());
        for (entry, (action, changes)) in entries.iter().zip(expected) {
            assert_eq!((&entry["action"], &entry["changes"]), (&json!(action), &changes));
            assert_eq!((&entry["outcome"], &entry["service"]), (&json!("allowed"), &json!("boutique-db")));
        }
        assert_eq!(entries[1]["beneficiary"], "Samira Benali");
    })
    .await;
}

#[tokio::test]
async fn simultaneous_accesses_are_all_kept() {
    with_a_database(async |platform| {
        let ids = (0..12)
            .map(|number| format!("agent-{number}"))
            .collect::<Vec<_>>();
        let grants = ids.iter().map(|id| grant(&platform, "Agent", id, "read"));
        let answers = join_all(grants).await;
        assert!(
            answers
                .iter()
                .all(|status| *status == StatusCode::NO_CONTENT)
        );
        assert_eq!(listed(&platform).as_array().unwrap().len(), 12);
    })
    .await;
}

#[tokio::test]
async fn a_service_has_at_most_a_hundred_accesses() {
    with_a_database(async |platform| {
        let accesses = (0..100).map(
            |number| json!({"kind": "Agent", "name": format!("agent-{number}"), "role": "read"}),
        );
        let spec = json!({
            "version": "18",
            "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
            "access": accesses.collect::<Vec<_>>(),
        });
        platform.cluster.add_postgres("boutique", "full-db", spec);
        let full = "/projects/boutique/services/full-db/access/Agent";
        let role = json!({"role": "write"});
        let (status, body) = platform
            .put("lea", &format!("{full}/one-more"), role.clone())
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["details"]["fields"][0]["path"], "id");
        let (status, _) = platform.put("lea", &format!("{full}/agent-7"), role).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}

#[tokio::test]
async fn a_viewer_and_a_stranger_give_nothing() {
    with_a_database(async |platform| {
        let path = access("User", "paul");
        for (who, expected) in [
            ("paul", StatusCode::FORBIDDEN),
            ("samira", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(
                platform.put(who, &path, json!({"role": "admin"})).await.0,
                expected
            );
            assert_eq!(platform.delete(who, &path).await.0, expected);
        }
        assert_eq!(listed(&platform), Value::Null);
        let entries = access_entries(&platform).await;
        assert_eq!(entries.len(), 4);
        assert!(
            entries
                .iter()
                .all(|entry| entry["error"]["code"] == "forbidden")
        );
    })
    .await;
}

#[tokio::test]
async fn a_malformed_access_is_refused() {
    with_a_database(async |platform| {
        let long = "a".repeat(254);
        for (kind, id, body, path) in [
            ("Robot", "a", json!({"role": "read"}), "kind"),
            ("Agent", &*long, json!({"role": "read"}), "id"),
            ("Agent", "a", json!({"role": "owner"}), "/role"),
            ("Agent", "a", json!({}), ""),
            (
                "Agent",
                "a",
                json!({"role": "read", "until": "tomorrow"}),
                "/until",
            ),
        ] {
            let (status, answer) = platform.put("lea", &access(kind, id), body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
            assert_eq!(answer["details"]["fields"][0]["path"], path);
        }
        let missing = "/projects/boutique/services/no-db/access/Agent/a";
        let (status, _) = platform.put("lea", missing, json!({"role": "read"})).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    })
    .await;
}
