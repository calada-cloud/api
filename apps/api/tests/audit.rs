#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, with_platform};

/// Entry `n` is `n` minutes after 2026-12-24T00:00Z, and two entries share each minute.
async fn write(platform: &Platform, first: i32, last: i32) {
    let sql = "INSERT INTO audit.entries (id, at, actor_id, actor_name, action, outcome, team_id, team_name)
               SELECT gen_random_uuid(), '2026-12-24T00:00Z'::timestamptz + make_interval(mins => n / 2),
                      n::text, 'Karim', 'quota.update', 'allowed', 'donnees', 'Données'
               FROM generate_series($1, $2) AS n";
    let query = sqlx::query(sql).bind(first).bind(last);
    query.execute(&platform.pool).await.unwrap();
}

/// Twelve entries of the 24th of December, one every two hours.
async fn write_a_day(platform: &Platform) {
    let sql = r#"INSERT INTO audit.entries (id, at, actor_id, actor_name, action, outcome, error, team_id, team_name,
                                            project_id, project_name, service_kind, service_name)
        SELECT gen_random_uuid(), '2026-12-24T00:00Z'::timestamptz + make_interval(hours => hour), actor, actor_name,
               action, CASE WHEN code IS NULL THEN 'allowed' WHEN code = 'unavailable' THEN 'failed' ELSE 'refused' END,
               CASE WHEN code IS NOT NULL THEN jsonb_build_object('code', code, 'details', '{}'::jsonb) END,
               team, team_name, project, project_name, CASE WHEN service IS NOT NULL THEN 'database' END, service
        FROM (VALUES
            ( 0, 'karim', 'Karim Haddad', 'project.create', NULL,               'produit-web', 'Produit web', 'ete', 'Été', NULL),
            ( 2, 'lea',   'Léa Martin',   'service.create', NULL,               'produit-web', 'Produit web', 'ete', 'Été', 'ete-db'),
            ( 4, 'lea',   'Léa Martin',   'service.create', 'quota_exceeded',   'produit-web', 'Produit web', 'ete', 'Été', 'stats-db'),
            ( 6, 'lea',   'Léa Martin',   'service.create', 'maximum_exceeded', 'produit-web', 'Produit web', 'ete', 'Été', 'stats-db'),
            ( 8, 'lea',   'Léa Martin',   'service.update', NULL,               'produit-web', 'Produit web', 'ete', 'Été', 'ete-db'),
            (10, 'paul',  'Paul Girard',  'service.delete', 'forbidden',        'produit-web', 'Produit web', 'ete', 'Été', 'ete-db'),
            (12, 'lea',   'Léa M.',       'service.update', 'unavailable',      'produit-web', 'Produit web', 'ete', 'Été', 'ete-db'),
            (14, 'marc',  'Marc Lefort',  'quota.update',   NULL,               'donnees', 'Données', NULL, NULL, NULL),
            (16, 'marc',  'Marc Lefort',  'quota.update',   'capacity_exceeded','donnees', 'Données', NULL, NULL, NULL),
            (18, 'samira','Samira Benali','project.create', 'name_taken',       'donnees', 'Données', 'ete', 'Été', NULL),
            (20, 'samira','Samira Benali','project.create', NULL,               'donnees', 'Données', 'ventes', 'Ventes', NULL),
            (22, 'marc',  'Marc Lefort',  'rule.update',    NULL,               'donnees', 'Données', NULL, NULL, NULL)
        ) AS written (hour, actor, actor_name, action, code, team, team_name, project, project_name, service)"#;
    sqlx::query(sql).execute(&platform.pool).await.unwrap();
}

async fn read(platform: &Platform, path: &str) -> Value {
    let (status, answer) = platform.get("marc", path).await;
    assert_eq!(status, StatusCode::OK, "{path}: {answer}");
    answer
}

/// The hours of the entries of [`write_a_day`] that a query keeps.
async fn hours(platform: &Platform, query: &str) -> Vec<u32> {
    let page = read(platform, &format!("/audit-log?{query}")).await;
    let items = page["items"].as_array().unwrap().iter();
    items
        .map(|entry| entry["at"].as_str().unwrap()[11..13].parse().unwrap())
        .collect()
}

fn values(facet: &Value) -> Vec<(&str, i64)> {
    let values = facet.as_array().unwrap().iter();
    values
        .map(|found| {
            (
                found["value"].as_str().unwrap(),
                found["count"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn new_entries_do_not_move_the_pages() {
    with_platform(async |platform| {
        write(&platform, 1, 120).await;
        let mut seen = Vec::new();
        let mut path = "/audit-log?limit=50".to_owned();
        for (page, size) in [50, 50, 20].into_iter().enumerate() {
            let answer = read(&platform, &path).await;
            let items = answer["items"].as_array().unwrap();
            assert_eq!(items.len(), size);
            seen.extend(items.iter().cloned());
            let first = 121 + 10 * i32::try_from(page).unwrap();
            write(&platform, first, first + 9).await;
            match answer["nextCursor"].as_str() {
                Some(cursor) => path = format!("/audit-log?limit=50&cursor={cursor}"),
                None => assert_eq!(page, 2),
            }
        }
        let times = seen.iter().map(|entry| entry["at"].as_str().unwrap());
        assert!(times.is_sorted_by(|newer, older| newer >= older));
        let mut written = seen
            .iter()
            .map(|entry| {
                entry["actor"]["id"]
                    .as_str()
                    .unwrap()
                    .parse::<i32>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        written.sort_unstable();
        assert_eq!(written, (1..=120).collect::<Vec<_>>());

        let exact = read(&platform, "/audit-log?limit=150").await;
        assert_eq!(exact["nextCursor"], Value::Null, "nothing is left");
    })
    .await;
}

#[tokio::test]
async fn values_add_up_and_filters_narrow_down() {
    with_platform(async |platform| {
        write_a_day(&platform).await;
        for (query, expected) in [
            (
                "outcome=refused&outcome=failed&team=produit-web",
                vec![12, 10, 6, 4],
            ),
            ("outcome=refused&team=donnees", vec![18, 16]),
            ("error=forbidden&error=unavailable", vec![12, 10]),
            (
                "action=quota.update&action=rule.update&outcome=allowed",
                vec![22, 14],
            ),
            ("team=DONNEES&actor=samira%20BENALI", vec![20, 18]),
            ("actor=lea&resource=stats-db", vec![6, 4]),
            ("resource=%C3%A9t%C3%A9", vec![18, 0]),
            ("resource=donn%C3%A9es", vec![22, 16, 14]),
            ("team=nobody", vec![]),
            ("project=ventes", vec![20]),
            ("project=%C3%A9t%C3%A9&actor=samira", vec![18]),
            (
                "project=ete&project=ventes&outcome=allowed",
                vec![20, 8, 2, 0],
            ),
            ("search=ventes", vec![20]),
            (
                "from=2026-12-24T18:00:00Z&to=2026-12-24T22:00:00Z",
                vec![20, 18],
            ),
            ("search=ETE-DB+LEA", vec![12, 8, 2]),
            ("search=quota%20donnees", vec![16, 14]),
            ("search=100%25", vec![]),
            (
                "search=%20",
                vec![22, 20, 18, 16, 14, 12, 10, 8, 6, 4, 2, 0],
            ),
        ] {
            assert_eq!(hours(&platform, query).await, expected, "{query}");
        }
        let page = read(&platform, "/audit-log?limit=1").await;
        let id = page["items"][0]["id"].as_str().unwrap();
        assert_eq!(hours(&platform, &format!("search={id}")).await, [22]);
    })
    .await;
}

#[tokio::test]
async fn the_summary_counts_what_the_list_returns() {
    with_platform(async |platform| {
        write_a_day(&platform).await;
        let day = "from=2026-12-24T00:00:00Z&to=2026-12-25T00:00:00Z";
        let summary = read(&platform, &format!("/audit-log-summary?{day}&parts=4")).await;
        assert_eq!(summary["from"], "2026-12-24T00:00:00Z");
        assert_eq!(summary["to"], "2026-12-25T00:00:00Z");
        assert_eq!(
            summary["total"],
            json!({"allowed": 6, "refused": 5, "failed": 1})
        );
        assert_eq!(
            summary["timeline"],
            json!([
                {"allowed": 2, "refused": 1, "failed": 0},
                {"allowed": 1, "refused": 2, "failed": 0},
                {"allowed": 1, "refused": 1, "failed": 1},
                {"allowed": 2, "refused": 1, "failed": 0},
            ])
        );
        let whole = read(&platform, &format!("/audit-log-summary?{day}")).await;
        assert_eq!(whole["timeline"].as_array().unwrap().len(), 48);
        assert_eq!(whole["total"], summary["total"]);

        let query = format!("/audit-log-summary?{day}&outcome=refused&team=produit-web");
        let summary = read(&platform, &query).await;
        assert_eq!(
            summary["total"],
            json!({"allowed": 0, "refused": 3, "failed": 0})
        );
        let facets = &summary["facets"];
        assert_eq!(
            values(&facets["outcome"]),
            [("allowed", 3), ("refused", 3), ("failed", 1)]
        );
        assert_eq!(
            values(&facets["team"]),
            [("produit-web", 3), ("donnees", 2)]
        );
        assert_eq!(values(&facets["actor"]), [("lea", 2), ("paul", 1)]);
        assert_eq!(
            values(&facets["resource"]),
            [("stats-db", 2), ("ete-db", 1)]
        );
        assert_eq!(facets["team"][1]["name"], "Données");
        assert_eq!(values(&facets["project"]), [("ete", 3)]);
        assert_eq!(facets["project"][0]["name"], "Été");
        assert_eq!(
            facets["action"][0],
            json!({"value": "service.create", "name": null, "count": 2})
        );

        let summary = read(
            &platform,
            &format!("/audit-log-summary?{day}&error=unavailable"),
        )
        .await;
        assert_eq!(summary["facets"]["error"].as_array().unwrap().len(), 6);
        assert_eq!(
            summary["facets"]["actor"],
            json!([{"value": "lea", "name": "Léa M.", "count": 1}])
        );
    })
    .await;
}

#[tokio::test]
async fn a_facet_has_the_ten_most_frequent_values() {
    with_platform(async |platform| {
        write(&platform, 1, 30).await;
        write(&platform, 7, 7).await;
        let day = "from=2026-12-24T00:00:00Z&to=2026-12-25T00:00:00Z";
        let summary = read(&platform, &format!("/audit-log-summary?{day}&parts=1")).await;
        let actors = values(&summary["facets"]["actor"]);
        assert_eq!((actors.len(), actors[0]), (10, ("7", 2)));
        assert_eq!(summary["timeline"], json!([summary["total"]]));
    })
    .await;
}

#[tokio::test]
async fn what_an_operation_wrote_can_be_read() {
    with_platform(async |platform| {
        platform.open_project("Boutique").await;
        let database = json!({
            "kind": "database", "name": "boutique-db", "version": "18",
            "resources": {"cpu": "1", "memory": "2Gi", "storage": "1Gi"},
        });
        let services = "/projects/boutique/services";
        platform.post("lea", services, database).await;
        let access = format!("{services}/boutique-db/access/Application/boutique-api");
        let (status, _) = platform
            .put("karim", &access, json!({"role": "write"}))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        platform
            .delete("paul", &format!("{services}/boutique-db"))
            .await;
        platform.create_project("samira", "Boutique").await;

        let log = read(&platform, "/audit-log").await;
        let found = log["items"].as_array().unwrap().iter();
        let found = found
            .map(|entry| {
                (
                    entry["action"].as_str().unwrap(),
                    entry["outcome"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let expected = [
            ("project.create", "refused"),
            ("service.delete", "refused"),
            ("access.grant", "allowed"),
            ("service.create", "allowed"),
            ("project.create", "allowed"),
        ];
        assert_eq!(found, expected);
        let grant = &log["items"][2];
        let one = format!("/audit-log/{}", grant["id"].as_str().unwrap());
        assert_eq!(read(&platform, &one).await, *grant);
        assert_eq!(
            grant["beneficiary"],
            json!({"kind": "Application", "id": "boutique-api", "name": "boutique-api"})
        );
        assert_eq!(
            grant["service"],
            json!({"kind": "database", "name": "boutique-db"})
        );
        assert_eq!(log["items"][1]["error"]["code"], "forbidden");
        let today = read(&platform, "/audit-log-summary?from=2026-01-01T00:00:00Z").await;
        assert_eq!(
            today["total"],
            json!({"allowed": 3, "refused": 2, "failed": 0})
        );

        for who in ["paul", "marc"] {
            let (status, seen) = platform
                .get(who, "/projects/boutique/audit-log?limit=2")
                .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(seen["items"], json!([log["items"][2], log["items"][3]]));
            let cursor = seen["nextCursor"].as_str().unwrap();
            let next = format!("/projects/boutique/audit-log?cursor={cursor}");
            let (_, seen) = platform.get(who, &next).await;
            assert_eq!(
                seen,
                json!({"items": [log["items"][4]], "nextCursor": null})
            );
        }
        for path in ["/projects/boutique/audit-log", "/projects/absent/audit-log"] {
            assert_eq!(platform.get("samira", path).await.0, StatusCode::NOT_FOUND);
        }
        platform.cluster.fail(Failure::Down);
        assert_eq!(read(&platform, "/audit-log").await, log);
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_reads_the_whole_log() {
    with_platform(async |platform| {
        let absent = "00000000-0000-0000-0000-000000000000";
        for path in ["/audit-log", "/audit-log-summary?from=2026-12-24T00:00:00Z"] {
            assert_eq!(
                platform.get("karim", path).await.0,
                StatusCode::FORBIDDEN,
                "{path}"
            );
        }
        for entry in [absent, "evt_01jfx7c5w1"] {
            for who in ["marc", "karim"] {
                let (status, _) = platform.get(who, &format!("/audit-log/{entry}")).await;
                assert_eq!(status, StatusCode::NOT_FOUND);
            }
        }
    })
    .await;
}

#[tokio::test]
async fn a_malformed_parameter_is_named() {
    with_platform(async |platform| {
        let long = format!("search={}", "a".repeat(201));
        let summary = "/audit-log-summary";
        for (path, query, name) in [
            ("/audit-log", "cursor=MDFqZng5ZDJrNw", "cursor"),
            ("/audit-log", "from=yesterday", "from"),
            ("/audit-log", "to=2026-12-24", "to"),
            ("/audit-log", "limit=0", "limit"),
            ("/audit-log", "limit=501", "limit"),
            ("/audit-log", "limit=10&limit=20", "limit"),
            ("/audit-log", "outcome=denied", "outcome"),
            ("/audit-log", "error=oops", "error"),
            ("/audit-log", "action=service.creat", "action"),
            ("/audit-log", "actor=a%00b", "actor"),
            ("/audit-log", "teams=donnees", "teams"),
            ("/audit-log", &long, "search"),
            (summary, "", "from"),
            (summary, "from=2026-12-24", "from"),
            (
                summary,
                "from=2026-12-24T00:00:00Z&to=2026-12-24T00:00:00Z",
                "from",
            ),
            (summary, "from=2999-12-24T00:00:00Z", "from"),
            (summary, "from=2026-12-24T00:00:00Z&parts=201", "parts"),
        ] {
            let (status, answer) = platform.get("marc", &format!("{path}?{query}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
            let fields = answer["details"]["fields"].as_array().unwrap();
            assert_eq!(
                (fields.len(), &fields[0]["path"]),
                (1, &json!(name)),
                "{query}"
            );
        }
        let (_, answer) = platform.get("marc", "/audit-log?limit=x&from=y&z=1").await;
        assert_eq!(answer["details"]["fields"].as_array().unwrap().len(), 3);
        for extreme in ["0001-01-01T00:00:00Z", "9999-01-01T00:00:00Z"] {
            read(&platform, &format!("/audit-log?from={extreme}")).await;
            read(&platform, &format!("/audit-log?to={extreme}")).await;
        }
        let ages = "/audit-log-summary?from=0001-01-01T00:00:00Z&to=9999-01-01T00:00:00Z&parts=200";
        read(&platform, ages).await;
    })
    .await;
}

#[tokio::test]
async fn every_word_of_the_contract_can_be_filtered() {
    let contract: Value =
        serde_yaml_ng::from_str(include_str!("../../../contract/calada.yaml")).unwrap();
    let words = |schema: &str| {
        let words = contract["components"]["schemas"][schema]["enum"]
            .as_array()
            .unwrap();
        words
            .iter()
            .map(|word| word.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    with_platform(async |platform| {
        for (filter, schema) in [
            ("outcome", "Outcome"),
            ("error", "ErrorCode"),
            ("action", "AuditAction"),
        ] {
            let query = words(schema)
                .iter()
                .map(|word| format!("{filter}={word}"))
                .collect::<Vec<_>>()
                .join("&");
            read(&platform, &format!("/audit-log?{query}")).await;
        }
    })
    .await;
}
