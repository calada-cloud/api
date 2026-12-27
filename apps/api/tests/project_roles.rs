#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const BOUTIQUE: &str = "/projects/boutique";
const STATISTIQUES: &str = "/projects/statistiques";
const WEB: &str = "/projects/boutique/teams/produit-web";
const BEFORE_ROLES: i64 = 20261227000001;

/// Karim owns Boutique, Samira owns Statistiques and Olivia owns the organization. Tom is outside.
async fn with_projects(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let mut organizations = teams();
        organizations[0]["members"] =
            json!([{"id": "olivia", "name": "Olivia Roux", "role": "owner"}]);
        import(&platform.pool, organizations).await;
        for (who, name) in [("karim", "Boutique"), ("samira", "Statistiques")] {
            let (status, _) = platform.create_project(who, name).await;
            assert_eq!(status, StatusCode::CREATED);
        }
        let (status, _) = platform.get_as("tom", "Tom Nguyen", "/session").await;
        assert_eq!(status, StatusCode::OK);
        test(platform).await;
    })
    .await;
}

fn person(project: &str, person: &str) -> String {
    format!("{project}/people/{person}")
}

async fn give(platform: &Platform, who: &str, path: &str, role: &str) -> StatusCode {
    platform.put(who, path, json!({ "role": role })).await.0
}

async fn role(platform: &Platform, who: &str, project: &str) -> Option<String> {
    let (status, seen) = platform.get(who, project).await;
    match status {
        StatusCode::OK => Some(seen["role"].as_str().unwrap().to_owned()),
        _ => {
            assert_eq!(status, StatusCode::NOT_FOUND);
            None
        }
    }
}

async fn create_database(platform: &Platform, who: &str, project: &str, name: &str) -> StatusCode {
    let request = json!({
        "kind": "database", "name": name, "version": "18",
        "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
    });
    platform
        .post(who, &format!("{project}/services"), request)
        .await
        .0
}

async fn entries(platform: &Platform, action: &str) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'project', project_id,
                   'member', member_id, 'changes', changes, 'error', error->>'code')
               FROM audit.entries WHERE action = $1 ORDER BY at, id";
    let query = sqlx::query_scalar(sql).bind(action);
    query.fetch_all(&platform.pool).await.unwrap()
}

#[tokio::test]
async fn someone_develops_in_a_project_and_only_looks_at_another() {
    with_projects(async |platform| {
        assert_eq!(role(&platform, "lea", BOUTIQUE).await, None);
        for (who, project, role) in [
            ("karim", BOUTIQUE, "developer"),
            ("samira", STATISTIQUES, "viewer"),
        ] {
            let status = give(&platform, who, &person(project, "lea"), role).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let (_, projects) = platform.get("lea", "/projects").await;
        let seen = projects["items"].as_array().unwrap().iter();
        let seen = seen.map(|project| (&project["id"], &project["role"]));
        assert_eq!(
            seen.collect::<Vec<_>>(),
            [
                (&json!("boutique"), &json!("developer")),
                (&json!("statistiques"), &json!("viewer"))
            ]
        );
        for (project, expected) in [
            (BOUTIQUE, StatusCode::CREATED),
            (STATISTIQUES, StatusCode::FORBIDDEN),
        ] {
            let status = create_database(&platform, "lea", project, "stats-db").await;
            assert_eq!(status, expected, "{project}");
            let (status, _) = platform.get("lea", &format!("{project}/services")).await;
            assert_eq!(status, StatusCode::OK);
        }
    })
    .await;
}

#[tokio::test]
async fn a_project_says_who_has_a_role_on_it() {
    with_projects(async |platform| {
        give(&platform, "karim", WEB, "viewer").await;
        give(&platform, "karim", &person(BOUTIQUE, "lea"), "developer").await;
        let expected = |role: Value| {
            json!({
                "id": "boutique", "name": "Boutique", "role": role,
                "organization": {"id": "exemple", "name": "Exemple"},
                "teams": [{"team": {"id": "produit-web", "name": "Produit web"}, "role": "viewer"}],
                "people": [
                    {"person": {"id": "karim", "name": "Karim Haddad"}, "role": "owner"},
                    {"person": {"id": "lea", "name": "Léa Martin"}, "role": "developer"},
                ],
            })
        };
        for (who, name, role) in [
            ("karim", "Karim Haddad", json!("owner")),
            ("olivia", "Olivia Roux", json!("owner")),
            ("lea", "Léa Martin", json!("developer")),
            ("paul", "Paul Girard", json!("viewer")),
            ("marc", "Marc Lefort", Value::Null),
        ] {
            let (status, seen) = platform.get_as(who, name, BOUTIQUE).await;
            assert_eq!((status, seen), (StatusCode::OK, expected(role)), "{who}");
        }
        for who in ["samira", "tom"] {
            assert_eq!(platform.get(who, BOUTIQUE).await.0, StatusCode::NOT_FOUND);
        }
    })
    .await;
}

#[tokio::test]
async fn the_highest_role_counts() {
    with_projects(async |platform| {
        give(&platform, "karim", WEB, "developer").await;
        let lea = person(BOUTIQUE, "lea");
        for (own, expected) in [("viewer", "developer"), ("owner", "owner")] {
            give(&platform, "karim", &lea, own).await;
            let seen = role(&platform, "lea", BOUTIQUE).await;
            assert_eq!(seen.as_deref(), Some(expected));
        }
        let (status, _) = platform.delete("karim", &lea).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let seen = role(&platform, "lea", BOUTIQUE).await;
        assert_eq!(seen.as_deref(), Some("developer"));
    })
    .await;
}

#[tokio::test]
async fn a_role_that_comes_from_a_team_is_lost_with_the_team() {
    with_projects(async |platform| {
        give(&platform, "karim", WEB, "developer").await;
        for who in ["lea", "paul"] {
            let seen = role(&platform, who, BOUTIQUE).await;
            assert_eq!(seen.as_deref(), Some("developer"), "{who}");
        }
        platform
            .delete("olivia", "/teams/produit-web/members/lea")
            .await;
        assert_eq!(role(&platform, "lea", BOUTIQUE).await, None);
        platform.delete("olivia", "/teams/produit-web").await;
        assert_eq!(role(&platform, "paul", BOUTIQUE).await, None);
        let karim = role(&platform, "karim", BOUTIQUE).await;
        assert_eq!(karim.as_deref(), Some("owner"));
    })
    .await;
}

#[tokio::test]
async fn an_owner_of_the_organization_is_an_owner_of_every_project() {
    with_projects(async |platform| {
        for project in [BOUTIQUE, STATISTIQUES] {
            let seen = role(&platform, "olivia", project).await;
            assert_eq!(seen.as_deref(), Some("owner"));
            let status = give(&platform, "olivia", &person(project, "paul"), "viewer").await;
            assert_eq!(status, StatusCode::NO_CONTENT);
            let status = create_database(&platform, "olivia", project, "stats-db").await;
            assert_eq!(status, StatusCode::CREATED);
        }
        platform
            .put(
                "marc",
                "/organizations/exemple/members/olivia",
                json!({"role": "member"}),
            )
            .await;
        assert_eq!(role(&platform, "olivia", BOUTIQUE).await, None);
    })
    .await;
}

#[tokio::test]
async fn a_role_is_for_the_people_and_the_teams_of_the_organization() {
    with_projects(async |platform| {
        let organizations = json!([{"id": "autre", "name": "Autre", "teams": [{
            "id": "ailleurs", "name": "Ailleurs", "members": [{"id": "tom", "name": "Tom Nguyen"}],
        }]}]);
        import(&platform.pool, organizations).await;
        for path in [
            person(BOUTIQUE, "tom"),
            person(BOUTIQUE, "nobody"),
            format!("{BOUTIQUE}/teams/ailleurs"),
            format!("{BOUTIQUE}/teams/nothing"),
        ] {
            let (status, body) = platform
                .put("karim", &path, json!({"role": "viewer"}))
                .await;
            assert_eq!(
                (status, &body["code"]),
                (StatusCode::NOT_FOUND, &json!("not_found")),
                "{path}"
            );
            let (status, _) = platform.delete("karim", &path).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{path}");
        }
        assert_eq!(role(&platform, "tom", BOUTIQUE).await, None);
        assert!(entries(&platform, "project_role.set").await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn only_owners_and_the_infra_team_give_roles() {
    with_projects(async |platform| {
        give(&platform, "karim", &person(BOUTIQUE, "lea"), "developer").await;
        let paul = person(BOUTIQUE, "paul");
        for (who, expected) in [
            ("lea", StatusCode::FORBIDDEN),
            ("samira", StatusCode::NOT_FOUND),
        ] {
            for path in [paul.as_str(), WEB] {
                assert_eq!(give(&platform, who, path, "owner").await, expected, "{who}");
                assert_eq!(platform.delete(who, path).await.0, expected, "{who}");
            }
            assert_eq!(platform.delete(who, BOUTIQUE).await.0, expected, "{who}");
        }
        for (action, count) in [
            ("project_role.set", 4),
            ("project_role.remove", 4),
            ("project.delete", 2),
        ] {
            let refused = entries(&platform, action).await.into_iter();
            let refused = refused.filter(|entry| entry["error"] == "forbidden");
            assert_eq!(refused.count(), count, "{action}");
        }
        assert_eq!(role(&platform, "paul", BOUTIQUE).await, None);
        let status = give(&platform, "marc", &paul, "viewer").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}

#[tokio::test]
async fn an_owner_who_loses_the_role_meanwhile_does_not_take_it_back() {
    const LOCK: &str = "SELECT id FROM directory.projects WHERE id = 'boutique' FOR UPDATE";
    const LEAVE: &str = "DELETE FROM directory.project_people WHERE person_id = 'lea'";
    let of_the_web_team =
        "INSERT INTO directory.project_teams VALUES ('boutique', 'produit-web', 'owner')";
    let of_the_organization =
        "UPDATE directory.organization_members SET role = 'owner' WHERE person_id = 'lea'";
    let of_their_own = "INSERT INTO directory.project_people VALUES ('boutique', 'lea', 'owner')";
    let cases: [(&str, &[&str]); 5] = [
        (of_their_own, &[LOCK, LEAVE]),
        (
            of_the_web_team,
            &[LOCK, "DELETE FROM directory.project_teams"],
        ),
        (
            of_the_web_team,
            &[
                "SELECT id FROM directory.teams WHERE id = 'produit-web' FOR UPDATE",
                "DELETE FROM directory.project_teams",
            ],
        ),
        (
            of_the_web_team,
            &[
                "SELECT * FROM directory.organization_members WHERE person_id = 'lea' FOR UPDATE",
                "DELETE FROM directory.members WHERE person_id = 'lea'",
            ],
        ),
        (
            of_the_organization,
            &["UPDATE directory.organization_members SET role = 'member' WHERE person_id = 'lea'"],
        ),
    ];
    for (given, lost) in cases {
        for target in [person(BOUTIQUE, "lea"), format!("{BOUTIQUE}/teams/donnees")] {
            with_projects(async |platform| {
                execute(&platform, &[given]).await;
                assert_eq!(
                    role(&platform, "lea", BOUTIQUE).await.as_deref(),
                    Some("owner")
                );
                let request = give(&platform, "lea", &target, "owner");
                let status = platform.during(lost, request).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{lost:?} {target}");
                assert_eq!(role(&platform, "lea", BOUTIQUE).await, None);
                assert_eq!(role(&platform, "samira", BOUTIQUE).await, None);
                let written = entries(&platform, "project_role.set").await;
                assert_eq!(written.len(), 1);
                assert_eq!(written[0]["error"], "forbidden");
            })
            .await;
        }
    }
}

#[tokio::test]
async fn every_change_of_a_role_is_written() {
    with_projects(async |platform| {
        let lea = person(BOUTIQUE, "lea");
        for role in ["developer", "viewer", "viewer"] {
            give(&platform, "karim", &lea, role).await;
        }
        give(&platform, "karim", WEB, "viewer").await;
        for path in [lea.as_str(), &lea, WEB] {
            platform.delete("karim", path).await;
        }
        let entry = |team: Value, member: Value, before: Value, after: Value| {
            let changes = match before == after {
                true => json!([]),
                false => json!([{"path": "/role", "before": before, "after": after}]),
            };
            json!({
                "actor": "karim", "outcome": "allowed", "organization": "exemple",
                "team": team, "project": "boutique", "member": member, "changes": changes,
                "error": null,
            })
        };
        let of_lea = |before, after| entry(Value::Null, json!("lea"), before, after);
        let of_web = |before, after| entry(json!("produit-web"), Value::Null, before, after);
        assert_eq!(
            entries(&platform, "project_role.set").await,
            [
                of_lea(Value::Null, json!("developer")),
                of_lea(json!("developer"), json!("viewer")),
                of_lea(json!("viewer"), json!("viewer")),
                of_web(Value::Null, json!("viewer")),
            ]
        );
        assert_eq!(
            entries(&platform, "project_role.remove").await,
            [
                of_lea(json!("viewer"), Value::Null),
                of_lea(Value::Null, Value::Null),
                of_web(json!("viewer"), Value::Null),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn a_malformed_role_or_project_is_refused() {
    with_projects(async |platform| {
        for (body, path) in [
            (json!({"role": "member"}), "/role"),
            (json!({}), ""),
            (json!({"role": "viewer", "id": "lea"}), "/id"),
        ] {
            for target in [person(BOUTIQUE, "lea").as_str(), WEB] {
                let (status, answer) = platform.put("karim", target, body.clone()).await;
                assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
                assert_eq!(answer["details"]["fields"][0]["path"], path);
            }
        }
        for path in ["/projects/nothing", "/projects/No!"] {
            assert_eq!(platform.get("marc", path).await.0, StatusCode::NOT_FOUND);
            assert_eq!(platform.delete("marc", path).await.0, StatusCode::NOT_FOUND);
        }
    })
    .await;
}

#[tokio::test]
async fn a_project_with_a_service_or_its_data_is_not_deleted() {
    with_projects(async |platform| {
        create_database(&platform, "karim", BOUTIQUE, "stats-db").await;
        for _ in 0..2 {
            let (status, body) = platform.delete("karim", BOUTIQUE).await;
            assert_eq!(
                (status, &body["code"]),
                (StatusCode::CONFLICT, &json!("not_empty"))
            );
            let database = format!("{BOUTIQUE}/services/stats-db");
            platform.delete("karim", &database).await;
        }
        platform.cluster.erase("boutique", "stats-db");
        platform.cluster.fail(Failure::Down);
        assert_eq!(
            platform.delete("karim", BOUTIQUE).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        create_database(&platform, "karim", BOUTIQUE, "lost-db").await;
        platform.cluster.fail(None);
        let outcomes = entries(&platform, "project.delete").await;
        let outcomes = outcomes.iter().map(|entry| &entry["outcome"]);
        assert_eq!(
            outcomes.collect::<Vec<_>>(),
            ["refused", "refused", "failed"]
        );
        let seen = role(&platform, "karim", BOUTIQUE).await;
        assert_eq!(seen.as_deref(), Some("owner"));
    })
    .await;
}

#[tokio::test]
async fn an_empty_project_gives_its_quota_back_and_keeps_its_identifier() {
    with_projects(async |platform| {
        give(&platform, "karim", WEB, "viewer").await;
        let given = async || {
            let (_, quota) = platform.get("marc", "/organizations/exemple/quota").await;
            quota["given"]["cpu"].clone()
        };
        assert_eq!(given().await, "4");
        assert_eq!(
            platform.delete("karim", BOUTIQUE).await,
            (StatusCode::NO_CONTENT, Value::Null)
        );
        assert_eq!(given().await, "2");
        assert_eq!(
            platform.get("marc", BOUTIQUE).await.0,
            StatusCode::NOT_FOUND
        );
        assert!(platform.cluster.labels("boutique").is_some());
        for path in ["/platform", "/quotas", "/organization-quotas", "/services"] {
            assert_eq!(platform.get("marc", path).await.0, StatusCode::OK, "{path}");
        }
        let expected = json!({
            "actor": "karim", "outcome": "allowed", "organization": "exemple",
            "team": null, "project": "boutique", "member": null, "changes": [], "error": null,
        });
        assert_eq!(entries(&platform, "project.delete").await, [expected]);

        let (status, project) = platform.create_project("lea", "Boutique").await;
        assert_eq!(
            (status, &project["id"]),
            (StatusCode::CREATED, &json!("boutique-2"))
        );
    })
    .await;
}

#[tokio::test]
async fn who_leaves_before_their_project_exists_has_no_role_on_it() {
    with_projects(async |platform| {
        for (who, name, project) in [
            ("lea", "Atelier", "/projects/atelier"),
            ("paul", "Vitrine", "/projects/vitrine"),
        ] {
            platform.cluster.fail(Failure::LostAnswers);
            let (status, _) = platform.create_project(who, name).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            platform.cluster.fail(None);
            if who == "paul" {
                let path = "/organizations/exemple/members/paul";
                assert_eq!(
                    platform.delete("olivia", path).await.0,
                    StatusCode::NO_CONTENT
                );
            }
            platform.two_minutes_pass().await;
            platform.usecase.settle_abandoned_creations().await.unwrap();
            let seen = role(&platform, "olivia", project).await;
            assert_eq!(seen.as_deref(), Some("owner"));
        }
        let lea = role(&platform, "lea", "/projects/atelier").await;
        assert_eq!(lea.as_deref(), Some("owner"));
        assert_eq!(role(&platform, "paul", "/projects/vitrine").await, None);
    })
    .await;
}

async fn execute(platform: &Platform, statements: &[&str]) {
    for sql in statements {
        sqlx::query(sql).execute(&platform.pool).await.unwrap();
    }
}

#[tokio::test]
async fn the_migration_keeps_what_everyone_can_do() {
    with_projects(async |platform| {
        create_database(&platform, "karim", BOUTIQUE, "stats-db").await;
        let access = format!("{BOUTIQUE}/services/stats-db/access/User/lea");
        give(&platform, "karim", &access, "read").await;
        let database = platform.cluster.postgres("boutique", "stats-db");
        let namespace = platform.cluster.labels("boutique");

        let migrator = sqlx::migrate!("../../migrations");
        migrator.undo(&platform.pool, BEFORE_ROLES).await.unwrap();
        execute(
            &platform,
            &[
                "DELETE FROM directory.members",
                "UPDATE directory.projects SET team_id = 'produit-web' WHERE id = 'boutique'",
                "UPDATE directory.projects SET team_id = 'donnees' WHERE id = 'statistiques'",
                "INSERT INTO directory.members (team_id, person_id, role) VALUES
                     ('produit-web', 'karim', 'owner'), ('produit-web', 'lea', 'developer'),
                     ('produit-web', 'paul', 'viewer'), ('produit-web', 'olivia', 'viewer'),
                     ('donnees', 'samira', 'owner'), ('donnees', 'lea', 'viewer')",
                "INSERT INTO audit.entries (id, actor_id, actor_name, action, outcome, team_id,
                                            team_name, organization_id, organization_name)
                 VALUES (gen_random_uuid(), 'karim', 'Karim', 'member.set', 'allowed',
                         'produit-web', 'Produit web', 'exemple', 'Exemple')",
            ],
        )
        .await;
        let before = "SELECT string_agg(concat_ws(' ', p.id, m.person_id, m.role), ', '
                          ORDER BY p.id, m.person_id)
                      FROM directory.projects p JOIN directory.members m ON m.team_id = p.team_id
                      WHERE m.person_id <> 'olivia'";
        let before = platform.text(before).await;
        migrator.run(&platform.pool).await.unwrap();

        let after =
            "SELECT string_agg(concat_ws(' ', p.id, m.id, directory.role_on(p.id, m.id)), ', '
                         ORDER BY p.id, m.id)
                     FROM directory.projects p CROSS JOIN directory.people m
                     WHERE m.id <> 'olivia' AND directory.role_on(p.id, m.id) IS NOT NULL";
        assert_eq!(platform.text(after).await, before);
        for (who, boutique, statistiques) in [
            ("karim", Some("owner"), None),
            ("lea", Some("developer"), Some("viewer")),
            ("paul", Some("viewer"), None),
            ("samira", None, Some("owner")),
            ("olivia", Some("owner"), Some("owner")),
            ("tom", None, None),
        ] {
            for (project, expected) in [(BOUTIQUE, boutique), (STATISTIQUES, statistiques)] {
                let seen = role(&platform, who, project).await;
                assert_eq!(seen.as_deref(), expected, "{who} {project}");
            }
        }
        let (_, web) = platform.get("lea", "/teams/produit-web").await;
        assert_eq!(web["members"].as_array().unwrap().len(), 4);
        assert_eq!(web["projects"], json!([]));

        assert_eq!(platform.cluster.postgres("boutique", "stats-db"), database);
        assert_eq!(platform.cluster.labels("boutique"), namespace);
        let (_, log) = platform.get("marc", "/audit-log?action=member.set").await;
        assert_eq!(log["items"][0]["team"]["name"], "Produit web");
    })
    .await;
}

#[tokio::test]
async fn the_migration_keeps_the_interrupted_creations() {
    with_projects(async |platform| {
        let migrator = sqlx::migrate!("../../migrations");
        migrator.undo(&platform.pool, BEFORE_ROLES).await.unwrap();
        execute(
            &platform,
            &[
                "INSERT INTO provisioning.pending_creations
                     (id, action, team_id, project_id, project_name, cpu_millicores, memory_mib,
                      storage_mib, actor_id, actor_name)
                 VALUES ('00000000-0000-0000-0000-000000000001', 'project.create', 'produit-web',
                         'atelier', 'Atelier', 2000, 4096, 20480, 'karim', 'Karim Haddad')",
                "INSERT INTO provisioning.pending_creations
                     (id, action, organization_id, new_team_id, new_team_name, owner_id, project_id,
                      project_name, cpu_millicores, memory_mib, storage_mib, actor_id, actor_name)
                 VALUES ('00000000-0000-0000-0000-000000000002', 'team.create', 'exemple',
                         'recherche', 'Recherche', 'lea', 'prototype', 'Prototype', 2000, 4096,
                         20480, 'olivia', 'Olivia Roux')",
            ],
        )
        .await;
        migrator.run(&platform.pool).await.unwrap();
        assert_eq!(platform.pending().await, 2);
        for (project, last) in [("atelier", 1), ("prototype", 2)] {
            let uid = format!("00000000-0000-0000-0000-00000000000{last}");
            let labels = json!({"calada.cloud/project": uid});
            platform.cluster.add_namespace(project, labels);
        }

        platform.two_minutes_pass().await;
        platform.usecase.settle_abandoned_creations().await.unwrap();
        assert_eq!(platform.pending().await, 0);
        for (who, project) in [("karim", "atelier"), ("olivia", "prototype")] {
            let path = format!("/projects/{project}");
            let (status, seen) = platform.get(who, &path).await;
            assert_eq!(status, StatusCode::OK, "{project}");
            assert_eq!(seen["people"][0]["person"]["id"], who);
            assert_eq!(seen["people"][0]["role"], "owner");
            let (_, quota) = platform.get(who, &format!("{path}/quota")).await;
            assert_eq!(quota["limit"]["cpu"], "2");
        }
        let created = entries(&platform, "project.create").await;
        let prototype = created.iter().find(|entry| entry["project"] == "prototype");
        assert_eq!(prototype.unwrap()["changes"][0]["path"], "/organization");
    })
    .await;
}
