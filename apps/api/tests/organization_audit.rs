#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use serde_json::{Value, json};
use support::{Platform, with_platform};

const DAY: &str = "from=2026-01-01T00:00:00Z";
const ABSENT: &str = "00000000-0000-0000-0000-000000000000";

async fn two_organizations(platform: &Platform) {
    let organizations = json!([
        {"id": "exemple", "name": "Exemple", "teams": [],
         "members": [{"id": "olivia", "name": "Olivia Roux", "role": "owner"}]},
        {"id": "autre", "name": "Société autre",
         "members": [{"id": "otto", "name": "Otto Klein", "role": "owner"}],
         "teams": [{
            "id": "atelier", "name": "Atelier",
            "members": [{"id": "ines", "name": "Inès Morel", "role": "owner"}],
            "quota": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
         }]},
    ]);
    support::import(&platform.pool, organizations).await;
    for (who, team, name) in [
        ("karim", "produit-web", "Boutique"),
        ("ines", "atelier", "Forge"),
    ] {
        let project = json!({"team": team, "name": name});
        let (status, answer) = platform.post(who, "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED, "{answer}");
    }
}

async fn read(platform: &Platform, who: &str, path: &str) -> Value {
    let (status, answer) = platform.get(who, path).await;
    assert_eq!(status, StatusCode::OK, "{who} {path}: {answer}");
    answer
}

fn actors(page: &Value) -> Vec<&str> {
    let items = page["items"].as_array().unwrap().iter();
    items
        .map(|entry| entry["actor"]["id"].as_str().unwrap())
        .collect()
}

async fn entry_of(platform: &Platform, actor: &str) -> String {
    let page = read(platform, "marc", &format!("/audit-log?actor={actor}")).await;
    page["items"][0]["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn every_entry_names_its_organization() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        let log = read(&platform, "marc", "/audit-log").await;
        let found = log["items"].as_array().unwrap().iter();
        let found = found
            .map(|entry| entry["organization"].clone())
            .collect::<Vec<_>>();
        assert_eq!(
            found,
            [
                json!({"id": "autre", "name": "Société autre"}),
                json!({"id": "exemple", "name": "Exemple"}),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn an_entry_written_before_has_the_organization_of_its_team() {
    with_platform(async |platform| {
        let migrator = sqlx::migrate!("../../migrations");
        migrator.undo(&platform.pool, 20261226000001).await.unwrap();
        let sql = "INSERT INTO audit.entries (id, actor_id, actor_name, action, outcome, team_id, team_name)
                   VALUES (gen_random_uuid(), 'karim', 'Karim', 'quota.update', 'allowed', 'donnees', 'Données')";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
        migrator.run(&platform.pool).await.unwrap();

        let log = read(&platform, "marc", "/audit-log").await;
        assert_eq!(
            log["items"][0]["organization"],
            json!({"id": "exemple", "name": "Exemple"})
        );
        let change = "UPDATE audit.entries SET actor_name = 'Tom'";
        let refusal = sqlx::query(change).execute(&platform.pool).await;
        assert!(refusal.unwrap_err().to_string().contains("never change"));
    })
    .await;
}

#[tokio::test]
async fn the_log_can_be_filtered_by_organization() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        for (query, expected) in [
            ("organization=exemple", vec!["karim"]),
            ("organization=SOCIETE%20AUTRE", vec!["ines"]),
            (
                "organization=exemple&organization=autre",
                vec!["ines", "karim"],
            ),
            ("organization=nobody", vec![]),
            ("search=societe", vec!["ines"]),
        ] {
            let page = read(&platform, "marc", &format!("/audit-log?{query}")).await;
            assert_eq!(actors(&page), expected, "{query}");
        }
    })
    .await;
}

#[tokio::test]
async fn the_summary_counts_the_entries_of_each_organization() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        let path = format!("/audit-log-summary?{DAY}&organization=exemple");
        let summary = read(&platform, "marc", &path).await;
        assert_eq!(
            summary["facets"]["organization"],
            json!([
                {"value": "autre", "name": "Société autre", "count": 1},
                {"value": "exemple", "name": "Exemple", "count": 1},
            ])
        );
        assert_eq!(
            summary["total"],
            json!({"allowed": 1, "refused": 0, "failed": 0})
        );
    })
    .await;
}

#[tokio::test]
async fn owners_and_the_infra_team_read_the_log_of_an_organization() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        for who in ["olivia", "marc"] {
            let log = read(&platform, who, "/organizations/exemple/audit-log").await;
            assert_eq!(actors(&log), ["karim"]);
            let path = format!("/organizations/exemple/audit-log-summary?{DAY}");
            let summary = read(&platform, who, &path).await;
            assert_eq!(
                summary["total"],
                json!({"allowed": 1, "refused": 0, "failed": 0})
            );
            assert_eq!(
                summary["facets"]["organization"],
                json!([{"value": "exemple", "name": "Exemple", "count": 1}])
            );
        }
    })
    .await;
}

#[tokio::test]
async fn nobody_else_reads_the_log_of_an_organization() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        for (who, organization, expected) in [
            ("karim", "exemple", StatusCode::FORBIDDEN),
            ("otto", "exemple", StatusCode::NOT_FOUND),
            ("olivia", "autre", StatusCode::NOT_FOUND),
            ("olivia", "absent", StatusCode::NOT_FOUND),
            ("marc", "absent", StatusCode::NOT_FOUND),
            ("marc", "Exemple", StatusCode::NOT_FOUND),
        ] {
            for path in [
                format!("/organizations/{organization}/audit-log"),
                format!("/organizations/{organization}/audit-log-summary?{DAY}"),
            ] {
                let (status, _) = platform.get(who, &path).await;
                assert_eq!(status, expected, "{who} {path}");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn the_log_of_an_organization_accepts_the_filters() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        let refused = json!({"team": "produit-web", "name": "Vitrine"});
        platform.post("paul", "/projects", refused).await;
        let path = "/organizations/exemple/audit-log";
        for (query, expected) in [
            ("", vec!["paul", "karim"]),
            ("outcome=refused", vec!["paul"]),
            ("actor=ines", vec![]),
        ] {
            let page = read(&platform, "olivia", &format!("{path}?{query}")).await;
            assert_eq!(actors(&page), expected, "{query}");
        }
        let first = read(&platform, "olivia", &format!("{path}?limit=1")).await;
        let cursor = first["nextCursor"].as_str().unwrap();
        let next = read(&platform, "olivia", &format!("{path}?cursor={cursor}")).await;
        assert_eq!(actors(&next), ["karim"]);
        let (status, _) = platform.get("olivia", &format!("{path}?limit=0")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    })
    .await;
}

#[tokio::test]
async fn an_owner_reads_the_entries_of_their_organization_one_by_one() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        let entry = entry_of(&platform, "karim").await;
        let path = format!("/audit-log/{entry}");
        let found = read(&platform, "olivia", &path).await;
        assert_eq!(found["actor"]["id"], "karim");
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("otto", StatusCode::NOT_FOUND),
        ] {
            assert_eq!(platform.get(who, &path).await.0, expected, "{who}");
        }
        for who in ["olivia", "karim", "otto"] {
            let (status, _) = platform.get(who, &format!("/audit-log/{ABSENT}")).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{who}");
        }
    })
    .await;
}

#[tokio::test]
async fn an_entry_without_organization_is_for_the_infra_team_only() {
    with_platform(async |platform| {
        two_organizations(&platform).await;
        let sql = "INSERT INTO audit.entries (id, actor_id, actor_name, action, outcome)
                   VALUES (gen_random_uuid(), 'nadia', 'Nadia', 'organization.create', 'allowed')";
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
        let entry = entry_of(&platform, "nadia").await;
        let path = format!("/audit-log/{entry}");
        assert_eq!(
            read(&platform, "marc", &path).await["organization"],
            Value::Null
        );
        assert_eq!(platform.get("olivia", &path).await.0, StatusCode::NOT_FOUND);
    })
    .await;
}
