#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::testing::Failure;
use futures::future::join_all;
use serde_json::{Value, json};
use support::{Platform, import, teams, with_platform};

const WEB: &str = "/teams/produit-web/members";
const DATA: &str = "/teams/donnees/members";
const EXEMPLE: &str = "/organizations/exemple/members";
const BOUTIQUE: &str = "/projects/boutique/services/boutique-db";
const STATS: &str = "/projects/stats/services/stats-db";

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

async fn with_databases(test: impl AsyncFnOnce(Platform)) {
    with_an_owner(async |platform| {
        for (who, team, name, project, database) in [
            (
                "karim",
                "produit-web",
                "Boutique",
                "boutique",
                "boutique-db",
            ),
            ("samira", "donnees", "Stats", "stats", "stats-db"),
        ] {
            let request = json!({"team": team, "name": name});
            platform.post(who, "/projects", request).await;
            let request = json!({
                "kind": "database", "name": database, "version": "18",
                "resources": {"cpu": "1", "memory": "1Gi", "storage": "1Gi"},
            });
            let services = format!("/projects/{project}/services");
            let (status, _) = platform.post(who, &services, request).await;
            assert_eq!(status, StatusCode::CREATED);
        }
        for database in [BOUTIQUE, STATS] {
            for (kind, id) in [("User", "lea"), ("User", "paul"), ("Group", "lea")] {
                let path = format!("{database}/access/{kind}/{id}");
                let (status, _) = platform.put("marc", &path, json!({"role": "read"})).await;
                assert_eq!(status, StatusCode::NO_CONTENT);
            }
        }
        test(platform).await;
    })
    .await;
}

async fn sign_in(platform: &Platform, id: &str, name: &str) {
    let (status, _) = platform.get_as(id, name, "/session").await;
    assert_eq!(status, StatusCode::OK);
}

fn of(members: &str, person: &str) -> String {
    format!("{members}/{person}")
}

async fn set(platform: &Platform, who: &str, path: &str, role: &str) -> (StatusCode, Value) {
    platform.put(who, path, json!({ "role": role })).await
}

fn role_change(before: Value, after: Value) -> Value {
    json!([{"path": "/role", "before": before, "after": after}])
}

async fn entries(platform: &Platform) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'action', action, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'member', member_id,
                   'changes', changes, 'error', error->>'code')
               FROM audit.entries
               WHERE action LIKE '%member.%' ORDER BY at, id";
    sqlx::query_scalar(sql)
        .fetch_all(&platform.pool)
        .await
        .unwrap()
}

async fn revocations(platform: &Platform) -> Vec<Value> {
    let entries = platform.audit().await.into_iter();
    entries
        .filter(|entry| entry["action"] == "access.revoke")
        .collect()
}

fn entry(actor: &str, action: &str, team: Value, member: &str, changes: Value) -> Value {
    json!({
        "actor": actor, "action": action, "outcome": "allowed", "organization": "exemple",
        "team": team, "member": member, "changes": changes, "error": null,
    })
}

async fn team_roles(platform: &Platform, person: &str) -> Vec<String> {
    let sql = "SELECT team_id || ':' || role FROM directory.members
               WHERE person_id = $1 ORDER BY team_id";
    let query = sqlx::query_scalar(sql).bind(person);
    query.fetch_all(&platform.pool).await.unwrap()
}

async fn organization_role(platform: &Platform, person: &str) -> Option<String> {
    let sql = "SELECT role FROM directory.organization_members
               WHERE organization_id = 'exemple' AND person_id = $1";
    let query = sqlx::query_scalar(sql).bind(person);
    query.fetch_optional(&platform.pool).await.unwrap()
}

fn accesses(platform: &Platform, project: &str) -> Value {
    let database = format!("{project}-db");
    let postgres = platform.cluster.postgres(project, &database);
    postgres.unwrap()["spec"]["access"].clone()
}

fn named(kind: &str, name: &str) -> Value {
    json!({"kind": kind, "name": name, "role": "read"})
}

#[tokio::test]
async fn an_owner_adds_a_developer_makes_them_a_viewer_then_removes_them() {
    with_platform(async |platform| {
        let samira = of(WEB, "samira");
        for role in ["developer", "viewer", "viewer"] {
            let (status, _) = set(&platform, "karim", &samira, role).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        assert_eq!(
            team_roles(&platform, "samira").await,
            ["donnees:owner", "produit-web:viewer"]
        );
        let (status, _) = platform.delete("karim", &samira).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(team_roles(&platform, "samira").await, ["donnees:owner"]);
        assert_eq!(
            organization_role(&platform, "samira").await.as_deref(),
            Some("member")
        );

        let web = || json!("produit-web");
        let made = |action, changes| entry("karim", action, web(), "samira", changes);
        assert_eq!(
            entries(&platform).await,
            [
                made("member.set", role_change(Value::Null, json!("developer"))),
                made(
                    "member.set",
                    role_change(json!("developer"), json!("viewer"))
                ),
                made("member.set", json!([])),
                made("member.remove", role_change(json!("viewer"), Value::Null)),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn someone_added_to_a_team_joins_its_organization() {
    with_an_owner(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        let (status, _) = set(&platform, "olivia", &of(WEB, "tom"), "developer").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            organization_role(&platform, "tom").await.as_deref(),
            Some("member")
        );
        assert_eq!(
            entries(&platform).await,
            [
                entry(
                    "olivia",
                    "organization_member.set",
                    Value::Null,
                    "tom",
                    role_change(Value::Null, json!("member"))
                ),
                entry(
                    "olivia",
                    "member.set",
                    json!("produit-web"),
                    "tom",
                    role_change(Value::Null, json!("developer"))
                ),
            ]
        );
        let (status, log) = platform
            .get("olivia", "/organizations/exemple/audit-log")
            .await;
        assert_eq!(status, StatusCode::OK);
        for item in log["items"].as_array().unwrap() {
            assert_eq!(item["member"], json!({"id": "tom", "name": "Tom Nguyen"}));
        }
    })
    .await;
}

#[tokio::test]
async fn a_team_always_has_an_owner() {
    with_platform(async |platform| {
        let karim = of(WEB, "karim");
        let (status, body) = set(&platform, "karim", &karim, "developer").await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("last_owner"))
        );
        let (status, body) = platform.delete("marc", &karim).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("last_owner"))
        );
        assert_eq!(team_roles(&platform, "karim").await, ["produit-web:owner"]);
        let entries = entries(&platform).await;
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| entry["outcome"] == "refused" && entry["error"] == "last_owner")
        );

        let (status, _) = set(&platform, "karim", &karim, "owner").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        set(&platform, "karim", &of(WEB, "lea"), "owner").await;
        let (status, _) = platform.delete("karim", &karim).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    })
    .await;
}

#[tokio::test]
async fn two_owners_cannot_leave_a_team_at_once() {
    with_platform(async |platform| {
        for _ in 0..5 {
            set(&platform, "marc", &of(WEB, "karim"), "owner").await;
            set(&platform, "marc", &of(WEB, "lea"), "owner").await;
            let (karim, lea) = (of(WEB, "karim"), of(WEB, "lea"));
            let answers = join_all([
                platform.delete("marc", &karim),
                platform.delete("marc", &lea),
            ])
            .await;
            let mut statuses = answers.iter().map(|answer| answer.0).collect::<Vec<_>>();
            statuses.sort();
            assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
        }
    })
    .await;
}

#[tokio::test]
async fn only_owners_change_the_members_of_a_team() {
    with_platform(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        for (who, expected) in [
            ("lea", StatusCode::FORBIDDEN),
            ("paul", StatusCode::FORBIDDEN),
            ("samira", StatusCode::FORBIDDEN),
            ("tom", StatusCode::NOT_FOUND),
        ] {
            let path = of(WEB, "paul");
            let (status, _) = set(&platform, who, &path, "owner").await;
            assert_eq!(status, expected, "{who}");
            assert_eq!(platform.delete(who, &path).await.0, expected, "{who}");
        }
        assert_eq!(team_roles(&platform, "paul").await, ["produit-web:viewer"]);
        let entries = entries(&platform).await;
        assert_eq!(entries.len(), 8);
        assert_eq!(entries[7]["actor"], "tom");
        assert!(entries.iter().all(|entry| entry["outcome"] == "refused"
            && entry["error"] == "forbidden"
            && entry["member"] == "paul"));
        assert_eq!(
            entries[0]["changes"],
            role_change(Value::Null, json!("owner"))
        );
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_an_organization_change_its_members() {
    with_an_owner(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("lea", StatusCode::FORBIDDEN),
            ("tom", StatusCode::NOT_FOUND),
        ] {
            let path = of(EXEMPLE, "paul");
            let (status, _) = set(&platform, who, &path, "owner").await;
            assert_eq!(status, expected, "{who}");
            assert_eq!(platform.delete(who, &path).await.0, expected, "{who}");
        }
        let refusals = entries(&platform).await;
        assert_eq!(refusals.len(), 6);
        assert!(refusals.iter().all(|entry| entry["outcome"] == "refused"
            && entry["error"] == "forbidden"
            && entry["member"] == "paul"));
        assert_eq!(refusals[5]["actor"], "tom");
        assert_eq!(
            organization_role(&platform, "paul").await.as_deref(),
            Some("member")
        );

        let (status, _) = set(&platform, "olivia", &of(EXEMPLE, "tom"), "member").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = set(&platform, "olivia", &of(EXEMPLE, "tom"), "owner").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            organization_role(&platform, "tom").await.as_deref(),
            Some("owner")
        );
        assert!(team_roles(&platform, "tom").await.is_empty());
        assert_eq!(
            entries(&platform).await[7],
            entry(
                "olivia",
                "organization_member.set",
                Value::Null,
                "tom",
                role_change(json!("member"), json!("owner"))
            )
        );
    })
    .await;
}

#[tokio::test]
async fn an_owner_of_an_organization_cannot_change_their_own_place_in_it() {
    with_an_owner(async |platform| {
        let olivia = of(EXEMPLE, "olivia");
        let (status, _) = set(&platform, "olivia", &olivia, "member").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            platform.delete("olivia", &olivia).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            organization_role(&platform, "olivia").await.as_deref(),
            Some("owner")
        );
        assert_eq!(entries(&platform).await.len(), 2);
        let (status, _) = platform.delete("marc", &olivia).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(organization_role(&platform, "olivia").await, None);
    })
    .await;
}

#[tokio::test]
async fn removing_someone_from_a_team_keeps_them_in_the_organization_with_their_accesses() {
    with_databases(async |platform| {
        let before = accesses(&platform, "boutique");
        let (status, _) = platform.delete("karim", &of(WEB, "lea")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(accesses(&platform, "boutique"), before);
        assert_eq!(
            organization_role(&platform, "lea").await.as_deref(),
            Some("member")
        );
    })
    .await;
}

#[tokio::test]
async fn someone_who_leaves_an_organization_keeps_nothing_in_it() {
    with_databases(async |platform| {
        set(&platform, "olivia", &of(DATA, "lea"), "developer").await;
        let (status, _) = platform.delete("olivia", &of(EXEMPLE, "lea")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        assert!(team_roles(&platform, "lea").await.is_empty());
        assert_eq!(organization_role(&platform, "lea").await, None);
        let kept = json!([named("User", "paul"), named("Group", "lea")]);
        assert_eq!(accesses(&platform, "boutique"), kept);
        assert_eq!(accesses(&platform, "stats"), kept);

        let revoked = revocations(&platform).await;
        assert_eq!(revoked.len(), 2);
        for (entry, (team, project, service)) in revoked.iter().zip([
            ("produit-web", "boutique", "boutique-db"),
            ("donnees", "stats", "stats-db"),
        ]) {
            assert_eq!(
                *entry,
                json!({
                    "actor": "olivia", "action": "access.revoke", "outcome": "allowed",
                    "team": team, "project": project, "service": service, "error": null,
                    "changes": role_change(json!("read"), Value::Null),
                    "beneficiary": "Léa Martin",
                })
            );
        }
        let left = |action, team, before| {
            entry(
                "olivia",
                action,
                team,
                "lea",
                role_change(before, Value::Null),
            )
        };
        assert_eq!(
            entries(&platform).await[1..],
            [
                left("member.remove", json!("donnees"), json!("developer")),
                left("member.remove", json!("produit-web"), json!("developer")),
                left("organization_member.remove", Value::Null, json!("member")),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn the_only_owner_of_a_team_stays_in_the_organization() {
    with_databases(async |platform| {
        set(&platform, "olivia", &of(DATA, "karim"), "viewer").await;
        let path = format!("{BOUTIQUE}/access/User/karim");
        platform.put("marc", &path, json!({"role": "admin"})).await;
        let before = accesses(&platform, "boutique");

        let (status, body) = platform.delete("olivia", &of(EXEMPLE, "karim")).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::CONFLICT, &json!("last_owner"))
        );
        assert_eq!(accesses(&platform, "boutique"), before);
        assert_eq!(
            team_roles(&platform, "karim").await,
            ["donnees:viewer", "produit-web:owner"]
        );
        assert_eq!(
            organization_role(&platform, "karim").await.as_deref(),
            Some("member")
        );
        assert!(revocations(&platform).await.is_empty());
        let refused = &entries(&platform).await[1];
        assert_eq!(
            (&refused["action"], &refused["outcome"], &refused["error"]),
            (
                &json!("organization_member.remove"),
                &json!("refused"),
                &json!("last_owner")
            )
        );
    })
    .await;
}

#[tokio::test]
async fn a_removal_that_the_platform_interrupts_can_be_finished() {
    with_databases(async |platform| {
        platform.cluster.fail(Failure::Down);
        let lea = of(EXEMPLE, "lea");
        let (status, _) = platform.delete("olivia", &lea).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            organization_role(&platform, "lea").await.as_deref(),
            Some("member")
        );
        assert_eq!(
            team_roles(&platform, "lea").await,
            ["produit-web:developer"]
        );
        assert_eq!(entries(&platform).await[0]["outcome"], "failed");

        platform.cluster.fail(None);
        let (status, _) = platform.delete("olivia", &lea).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(organization_role(&platform, "lea").await, None);
        assert_eq!(revocations(&platform).await.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn removing_someone_who_is_not_a_member_succeeds() {
    with_databases(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        let path = format!("{STATS}/access/User/tom");
        platform.put("marc", &path, json!({"role": "read"})).await;
        for members in [WEB, EXEMPLE] {
            let (status, _) = platform.delete("olivia", &of(members, "tom")).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{members}");
        }
        let kept = json!([
            named("User", "lea"),
            named("User", "paul"),
            named("Group", "lea")
        ]);
        assert_eq!(accesses(&platform, "stats"), kept);
        assert_eq!(
            entries(&platform).await,
            [
                entry(
                    "olivia",
                    "member.remove",
                    json!("produit-web"),
                    "tom",
                    json!([])
                ),
                entry(
                    "olivia",
                    "organization_member.remove",
                    Value::Null,
                    "tom",
                    json!([])
                ),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn what_does_not_exist_is_not_found() {
    with_an_owner(async |platform| {
        for path in [
            of(WEB, "nobody"),
            of(EXEMPLE, "nobody"),
            of("/teams/nothing/members", "lea"),
            of("/organizations/nothing/members", "lea"),
            of("/teams/Nothing/members", "lea"),
            of(WEB, "%20"),
        ] {
            let (status, _) = set(&platform, "marc", &path, "owner").await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            let (status, _) = platform.delete("marc", &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        assert!(entries(&platform).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_malformed_role_is_refused() {
    with_platform(async |platform| {
        for (path, role) in [(of(WEB, "lea"), "member"), (of(EXEMPLE, "lea"), "viewer")] {
            let (status, body) = set(&platform, "marc", &path, role).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
            assert_eq!(body["details"]["fields"][0]["path"], "/role");
        }
    })
    .await;
}
