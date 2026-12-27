#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const EXEMPLE: &str = "/organizations/exemple/quota";
const EVERY: &str = "/organization-quotas";
const BOUTIQUE: &str = "/projects/boutique/quota";
const RULE: &str = "/projects/boutique/rules/database";

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

fn limit(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({ "limit": resources(cpu, memory, storage) })
}

fn machine(platform: &Platform, cpu: &str, memory: &str, storage: &str) {
    platform
        .cluster
        .set_node("lame-1", true, cpu, memory, storage);
}

async fn with_projects(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        platform.open_projects().await;
        test(platform).await;
    })
    .await;
}

async fn with_an_owner(test: impl AsyncFnOnce(Platform)) {
    with_projects(async |platform| {
        let mut organizations = teams();
        organizations[0]["members"] =
            json!([{"id": "olivia", "name": "Olivia Roux", "role": "owner"}]);
        import(&platform.pool, organizations).await;
        test(platform).await;
    })
    .await;
}

async fn another_organization(platform: &Platform) {
    let organizations = json!([{
        "id": "autre", "name": "Atelier", "teams": [],
        "members": [{"id": "otto", "name": "Otto Klein", "role": "owner"}],
        "quota": {"cpu": "4", "memory": "16Gi", "storage": "100Gi"},
    }]);
    import(&platform.pool, organizations).await;
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'project', project_id,
                   'changes', changes, 'error', error->>'code')
               FROM audit.entries WHERE action = $1 ORDER BY at, id";
    let query = sqlx::query_scalar(sql).bind(action);
    query.fetch_all(&platform.pool).await.unwrap()
}

#[tokio::test]
async fn an_organization_says_what_each_project_received_and_uses() {
    with_an_owner(async |platform| {
        for name in ["boutique-db", "stats-db"] {
            let request = json!({
                "kind": "database", "name": name, "version": "18", "copies": 1,
                "resources": resources("1", "2Gi", "10Gi"),
            });
            let services = "/projects/boutique/services";
            let (status, _) = platform.post("lea", services, request).await;
            assert_eq!(status, StatusCode::CREATED);
        }
        let deleted = "/projects/boutique/services/stats-db";
        assert_eq!(
            platform.delete("lea", deleted).await.0,
            StatusCode::NO_CONTENT
        );

        let boutique = json!({
            "project": {"id": "boutique", "name": "Boutique"},
            "limit": resources("16", "32Gi", "500Gi"),
            "used": resources("2", "4Gi", "20Gi"),
            "services": 1,
        });
        let statistiques = json!({
            "project": {"id": "statistiques", "name": "Statistiques"},
            "limit": resources("8", "64Gi", "1Ti"),
            "used": resources("0", "0", "0"),
            "services": 0,
        });
        let expected = |projects: Value| {
            json!({
                "organization": {"id": "exemple", "name": "Exemple"},
                "limit": resources("32", "128Gi", "2Ti"),
                "given": resources("24", "96Gi", "1524Gi"),
                "projects": projects,
            })
        };
        let both = expected(json!([boutique, statistiques]));
        for (who, seen) in [
            ("paul", expected(json!([boutique]))),
            ("samira", expected(json!([statistiques]))),
            ("olivia", both.clone()),
            ("marc", both.clone()),
        ] {
            let (status, quota) = platform.get(who, EXEMPLE).await;
            assert_eq!((status, quota), (StatusCode::OK, seen), "{who}");
        }
        let (_, every) = platform.get("marc", EVERY).await;
        assert_eq!(every, json!({ "items": [both] }));
    })
    .await;
}

#[tokio::test]
async fn an_organization_grows_within_what_the_platform_has_left() {
    with_projects(async |platform| {
        another_organization(&platform).await;
        machine(&platform, "40", "160Gi", "3Ti");
        let (status, quota) = platform
            .put("marc", EXEMPLE, limit("36", "144Gi", "2Ti"))
            .await;
        assert_eq!(
            (status, &quota["limit"]),
            (StatusCode::OK, &resources("36", "144Gi", "2Ti"))
        );

        let (status, body) = platform
            .put("marc", EXEMPLE, limit("37", "145Gi", "2Ti"))
            .await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("capacity_exceeded"))
        );
        assert_eq!(
            body["message"],
            "The platform lacks 1 of cpu and 1Gi of memory."
        );
        assert_eq!(
            body["details"]["capacity"],
            json!({
                "available": resources("0", "0", "924Gi"),
                "requested": resources("1", "1Gi", "0"),
                "missing": resources("1", "1Gi", "0"),
            })
        );
    })
    .await;
}

#[tokio::test]
async fn an_organization_keeps_at_least_what_its_projects_received() {
    with_projects(async |platform| {
        let (status, body) = platform
            .put("marc", EXEMPLE, limit("24", "95Gi", "2Ti"))
            .await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("limit_below_usage"))
        );
        assert_eq!(
            body["message"],
            "The projects of the organization already received 96Gi of memory."
        );
        assert_eq!(body["details"]["used"], resources("24", "96Gi", "1524Gi"));
        let (_, quota) = platform.get("marc", EXEMPLE).await;
        assert_eq!(quota["limit"], resources("32", "128Gi", "2Ti"));
    })
    .await;
}

#[tokio::test]
async fn an_organization_over_the_platform_can_keep_its_limit() {
    with_projects(async |platform| {
        machine(&platform, "8", "16Gi", "100Gi");
        for cpu in ["32", "30"] {
            let (status, _) = platform
                .put("marc", EXEMPLE, limit(cpu, "128Gi", "2Ti"))
                .await;
            assert_eq!(status, StatusCode::OK, "{cpu}");
        }
        let (_, body) = platform
            .put("marc", EXEMPLE, limit("31", "128Gi", "2Ti"))
            .await;
        assert_eq!(body["details"]["capacity"]["available"]["cpu"], "0");
    })
    .await;
}

#[tokio::test]
async fn an_owner_of_the_organization_shares_what_it_has_left() {
    with_an_owner(async |platform| {
        let (status, body) = platform
            .put("olivia", BOUTIQUE, limit("26", "32Gi", "500Gi"))
            .await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("capacity_exceeded"))
        );
        assert_eq!(body["message"], "The organization Exemple lacks 2 of cpu.");
        assert_eq!(
            body["details"]["capacity"],
            json!({
                "available": resources("8", "32Gi", "524Gi"),
                "requested": resources("10", "0", "0"),
                "missing": resources("2", "0", "0"),
            })
        );

        let (status, quota) = platform
            .put("olivia", BOUTIQUE, limit("24", "64Gi", "1Ti"))
            .await;
        assert_eq!(
            (status, &quota["limit"]),
            (StatusCode::OK, &resources("24", "64Gi", "1Ti"))
        );
        let (status, _) = platform.put("olivia", RULE, json!({"mode": "free"})).await;
        assert_eq!(status, StatusCode::OK);
    })
    .await;
}

#[tokio::test]
async fn a_member_of_the_organization_changes_no_project_quota() {
    with_projects(async |platform| {
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("samira", StatusCode::FORBIDDEN),
            ("tom", StatusCode::NOT_FOUND),
        ] {
            let change = limit("1", "1Gi", "1Gi");
            assert_eq!(
                platform.put(who, BOUTIQUE, change).await.0,
                expected,
                "{who}"
            );
            let change = json!({"mode": "free"});
            assert_eq!(platform.put(who, RULE, change).await.0, expected, "{who}");
        }
        for action in ["quota.update", "rule.update"] {
            let entries = entries(&platform, action).await;
            assert_eq!(entries.len(), 3);
            assert!(
                entries
                    .iter()
                    .all(|entry| entry["outcome"] == "refused" && entry["error"] == "forbidden")
            );
        }
    })
    .await;
}

#[tokio::test]
async fn an_owner_of_the_organization_reads_the_quota_of_its_projects() {
    with_an_owner(async |platform| {
        for path in [BOUTIQUE, "/projects/boutique/rules"] {
            assert_eq!(platform.get("olivia", path).await.0, StatusCode::OK);
        }
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_lists_every_organization() {
    with_an_owner(async |platform| {
        another_organization(&platform).await;
        assert_eq!(platform.get("olivia", EVERY).await.0, StatusCode::FORBIDDEN);
        let (status, every) = platform.get("marc", EVERY).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            every["items"][0],
            json!({
                "organization": {"id": "autre", "name": "Atelier"},
                "limit": resources("4", "16Gi", "100Gi"),
                "given": resources("0", "0", "0"),
                "projects": [],
            })
        );
        assert_eq!(every["items"][1]["organization"]["id"], "exemple");
        assert_eq!(every["items"].as_array().unwrap().len(), 2);
    })
    .await;
}

#[tokio::test]
async fn a_change_of_an_organization_quota_is_audited() {
    with_an_owner(async |platform| {
        machine(&platform, "64", "256Gi", "4Ti");
        let change = limit("40", "128Gi", "2Ti");
        for (who, path, expected) in [
            ("olivia", EXEMPLE, StatusCode::FORBIDDEN),
            ("paul", EXEMPLE, StatusCode::FORBIDDEN),
            ("tom", EXEMPLE, StatusCode::NOT_FOUND),
            ("marc", "/organizations/nobody/quota", StatusCode::NOT_FOUND),
            ("marc", EXEMPLE, StatusCode::OK),
        ] {
            let (status, _) = platform.put(who, path, change.clone()).await;
            assert_eq!(status, expected, "{who} {path}");
        }
        let entries = entries(&platform, "organization_quota.update").await;
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries[0],
            json!({
                "actor": "olivia", "outcome": "refused", "organization": "exemple",
                "team": null, "project": null, "error": "forbidden",
                "changes": [
                    {"path": "/limit/cpu", "before": null, "after": "40"},
                    {"path": "/limit/memory", "before": null, "after": "128Gi"},
                    {"path": "/limit/storage", "before": null, "after": "2Ti"},
                ],
            })
        );
        assert_eq!(
            entries[3],
            json!({
                "actor": "marc", "outcome": "allowed", "organization": "exemple",
                "team": null, "project": null, "error": null,
                "changes": [{"path": "/limit/cpu", "before": "32", "after": "40"}],
            })
        );
    })
    .await;
}

#[tokio::test]
async fn an_organization_quota_is_hidden_from_other_organizations() {
    with_projects(async |platform| {
        another_organization(&platform).await;
        for (who, path) in [
            ("otto", EXEMPLE),
            ("paul", "/organizations/autre/quota"),
            ("marc", "/organizations/nobody/quota"),
            ("marc", "/organizations/No!/quota"),
        ] {
            let (status, _) = platform.get(who, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{who} {path}");
        }
    })
    .await;
}

#[tokio::test]
async fn the_migration_gives_an_organization_what_its_teams_received() {
    with_projects(async |platform| {
        let migrator = sqlx::migrate!("../../migrations");
        migrator.undo(&platform.pool, 20261226000003).await.unwrap();
        let sql = "INSERT INTO directory.organizations (id, name) VALUES ('vide', 'Vide')";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
        migrator.run(&platform.pool).await.unwrap();

        let rows = "SELECT string_agg(concat_ws(' ', organization_id, cpu_millicores, memory_mib,
                        storage_mib), ', ' ORDER BY organization_id)
                    FROM quotas.organization_limits";
        assert_eq!(
            platform.text(rows).await,
            "exemple 24000 98304 1560576, vide 0 0 0"
        );
    })
    .await;
}
