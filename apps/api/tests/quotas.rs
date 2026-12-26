#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const QUOTA: &str = "/teams/produit-web/quota";
const RULE: &str = "/teams/produit-web/rules/database";

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

fn limit(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({ "limit": resources(cpu, memory, storage) })
}

/// Karim's team, with 16 cores, 32Gi and 500Gi, uses 4 cores, 16Gi and 100Gi in 2 copies.
/// The organization has 32 cores, 128Gi and 2Ti, of which the other team has 8 cores, 64Gi and 1Ti.
async fn with_a_database(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        platform
            .cluster
            .set_node("lame-1", true, "32", "128Gi", "2Ti");
        platform
            .cluster
            .set_node("lame-2", false, "32", "128Gi", "2Ti");
        let project = json!({"team": "produit-web", "name": "Boutique"});
        platform.post("karim", "/projects", project).await;
        let (status, _) = create(&platform, "boutique-db", "2", "8Gi", "50Gi", 2).await;
        assert_eq!(status, StatusCode::CREATED);
        test(platform).await;
    })
    .await;
}

async fn create(
    platform: &Platform,
    name: &str,
    cpu: &str,
    memory: &str,
    storage: &str,
    copies: u8,
) -> (StatusCode, Value) {
    let request = json!({
        "kind": "database", "name": name, "version": "18", "copies": copies,
        "resources": resources(cpu, memory, storage),
    });
    platform
        .post("lea", "/projects/boutique/services", request)
        .await
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries.filter(|entry| entry["action"] == action).collect()
}

#[tokio::test]
async fn a_quota_says_what_is_used_and_where() {
    with_a_database(async |platform| {
        for who in ["paul", "karim", "marc"] {
            let (status, quota) = platform.get(who, QUOTA).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                quota,
                json!({
                    "team": {"id": "produit-web", "name": "Produit web"},
                    "limit": resources("16", "32Gi", "500Gi"),
                    "used": resources("4", "16Gi", "100Gi"),
                    "consumers": [{
                        "project": "boutique", "kind": "database", "name": "boutique-db",
                        "deleted": false, "resources": resources("4", "16Gi", "100Gi"),
                    }],
                })
            );
        }
        let (_, everyone) = platform.get("marc", "/quotas").await;
        let items = everyone["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["team"]["id"], "donnees");
        assert_eq!(items[0]["used"], resources("0", "0", "0"));
        assert_eq!(items[1], platform.get("paul", QUOTA).await.1);

        assert_eq!(
            platform.get("karim", "/quotas").await.0,
            StatusCode::FORBIDDEN
        );
        for path in [
            QUOTA,
            "/teams/produit-web/rules",
            "/teams/nobody/quota",
            "/teams/No!/rules",
        ] {
            assert_eq!(
                platform.get("samira", path).await.0,
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
        platform.cluster.fail(Failure::Down);
        for path in [QUOTA, "/quotas"] {
            assert_eq!(
                platform.get("marc", path).await.0,
                StatusCode::SERVICE_UNAVAILABLE
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_limit_stays_between_the_usage_and_the_capacity() {
    with_a_database(async |platform| {
        let (status, quota) = platform
            .put("marc", QUOTA, limit("24", "64Gi", "500Gi"))
            .await;
        assert_eq!(
            (status, &quota["limit"]["memory"]),
            (StatusCode::OK, &json!("64Gi"))
        );

        let (status, body) = platform
            .put("marc", QUOTA, limit("25", "65Gi", "500Gi"))
            .await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("capacity_exceeded"))
        );
        assert_eq!(
            body["message"],
            "The organization Exemple lacks 1 of cpu and 1Gi of memory."
        );
        assert_eq!(
            body["details"]["capacity"],
            json!({
                "available": resources("0", "0", "524Gi"),
                "requested": resources("1", "1Gi", "0"),
                "missing": resources("1", "1Gi", "0"),
            })
        );

        let (_, body) = platform
            .put("marc", QUOTA, limit("24", "15Gi", "500Gi"))
            .await;
        assert_eq!(body["code"], "limit_below_usage");
        assert_eq!(body["details"]["used"], resources("4", "16Gi", "100Gi"));

        let (status, _) = platform
            .put("marc", QUOTA, limit("4", "16Gi", "100Gi"))
            .await;
        assert_eq!(status, StatusCode::OK);

        let entries = entries(&platform, "quota.update").await;
        let outcomes = entries
            .iter()
            .map(|entry| entry["outcome"].as_str().unwrap());
        assert_eq!(
            outcomes.collect::<Vec<_>>(),
            ["allowed", "refused", "refused", "allowed"]
        );
        assert_eq!(
            (&entries[0]["project"], &entries[0]["team"]),
            (&Value::Null, &json!("produit-web"))
        );
        assert_eq!(
            entries[0]["changes"],
            json!([
                {"path": "/limit/cpu", "before": "16", "after": "24"},
                {"path": "/limit/memory", "before": "32Gi", "after": "64Gi"},
            ])
        );
    })
    .await;
}

#[tokio::test]
async fn a_resource_that_stays_the_same_is_never_refused() {
    with_a_database(async |platform| {
        sqlx::query("UPDATE quotas.limits SET memory_mib = 1024 WHERE team_id = 'produit-web'")
            .execute(&platform.pool)
            .await
            .unwrap();
        let (status, _) = platform
            .put("marc", QUOTA, limit("18", "1Gi", "500Gi"))
            .await;
        assert_eq!(status, StatusCode::OK);

        sqlx::query("UPDATE quotas.organization_limits SET cpu_millicores = 1000")
            .execute(&platform.pool)
            .await
            .unwrap();
        let (status, _) = platform
            .put("marc", QUOTA, limit("17", "1Gi", "500Gi"))
            .await;
        assert_eq!(status, StatusCode::OK);
        let (_, body) = platform
            .put("marc", QUOTA, limit("18", "1Gi", "500Gi"))
            .await;
        assert_eq!(body["details"]["capacity"]["available"]["cpu"], "0");
    })
    .await;
}

#[tokio::test]
async fn two_teams_are_not_given_the_same_memory() {
    with_a_database(async |platform| {
        // 32Gi are left.
        let (one, other) = tokio::join!(
            platform.put("marc", QUOTA, limit("16", "56Gi", "500Gi")),
            platform.put("marc", "/teams/donnees/quota", limit("8", "88Gi", "1Ti")),
        );
        let mut answers = [one.0, other.0];
        answers.sort();
        assert_eq!(answers, [StatusCode::OK, StatusCode::CONFLICT]);
    })
    .await;
}

#[tokio::test]
async fn a_member_of_a_team_changes_neither_quotas_nor_rules() {
    with_a_database(async |platform| {
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("tom", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(
                platform.put(who, QUOTA, limit("1", "1Gi", "1Gi")).await.0,
                expected
            );
            assert_eq!(
                platform.put(who, RULE, json!({"mode": "free"})).await.0,
                expected
            );
        }
        for action in ["quota.update", "rule.update"] {
            let entries = entries(&platform, action).await;
            assert_eq!(entries.len(), 2);
            assert!(
                entries
                    .iter()
                    .all(|entry| entry["error"]["code"] == "forbidden")
            );
        }
        assert_eq!(platform.get("karim", QUOTA).await.1["limit"]["cpu"], "16");
    })
    .await;
}

#[tokio::test]
async fn a_rule_applies_to_what_is_created_next() {
    with_a_database(async |platform| {
        let rules = "/teams/produit-web/rules";
        let rule = |mode: &str, maximum: Value| json!({"kind": "database", "mode": mode, "maximum": maximum});
        let (_, before) = platform.get("paul", rules).await;
        assert_eq!(before, json!({"items": [rule("limited", json!({"memory": "16Gi"}))]}));
        let (_, default) = platform.get("samira", "/teams/donnees/rules").await;
        assert_eq!(default, json!({"items": [rule("free", json!({"memory": "16Gi"}))]}));

        let change = json!({"mode": "limited", "maximum": {"memory": "4Gi"}});
        let (status, seen) = platform.put("marc", RULE, change).await;
        assert_eq!((status, seen), (StatusCode::OK, rule("limited", json!({"memory": "4Gi"}))));
        let (_, body) = create(&platform, "big-db", "1", "5Gi", "1Gi", 1).await;
        assert_eq!(body["code"], "maximum_exceeded");
        let (status, _) = platform.get("lea", "/projects/boutique/services/boutique-db").await;
        assert_eq!(status, StatusCode::OK);

        let (_, seen) = platform.put("marc", RULE, json!({"mode": "free"})).await;
        assert_eq!(seen, rule("free", json!({"memory": "4Gi"})));
        let (status, _) = create(&platform, "big-db", "1", "5Gi", "1Gi", 1).await;
        assert_eq!(status, StatusCode::CREATED);

        let change = json!({"mode": "free", "maximum": {"cpu": "500m"}});
        platform.put("marc", RULE, change).await;
        let entries = entries(&platform, "rule.update").await;
        assert_eq!(entries[1]["changes"], json!([{"path": "/mode", "before": "limited", "after": "free"}]));
        assert_eq!(
            entries[2]["changes"],
            json!([
                {"path": "/maximum/memory", "before": "4Gi", "after": null},
                {"path": "/maximum/cpu", "before": null, "after": "500m"},
            ])
        );
    })
    .await;
}

#[tokio::test]
async fn a_malformed_quota_or_rule_is_refused() {
    with_a_database(async |platform| {
        for (target, body, path) in [
            (QUOTA, json!({}), ""),
            (QUOTA, limit("-1", "1Gi", "1Gi"), "/limit/cpu"),
            (QUOTA, limit("1", "1G", "1Gi"), "/limit/memory"),
            (
                QUOTA,
                json!({"limit": {"cpu": "1", "memory": "1Gi"}}),
                "/limit",
            ),
            (RULE, json!({"mode": "on_request"}), "/mode"),
            (RULE, json!({"mode": "limited", "maximum": {}}), "/maximum"),
            (
                RULE,
                json!({"mode": "limited", "maximum": {"cpu": "1", "memory": "1Gi"}}),
                "/maximum",
            ),
            (
                RULE,
                json!({"mode": "limited", "maximum": {"cpu": "0"}}),
                "/maximum/cpu",
            ),
            (
                RULE,
                json!({"mode": "limited", "maximum": null}),
                "/maximum",
            ),
            (
                "/teams/produit-web/rules/cache",
                json!({"mode": "free"}),
                "kind",
            ),
        ] {
            let (status, answer) = platform.put("marc", target, body.clone()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
            assert_eq!(answer["details"]["fields"][0]["path"], path, "{body}");
        }
    })
    .await;
}
