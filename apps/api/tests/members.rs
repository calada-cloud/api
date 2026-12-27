#![allow(clippy::unwrap_used)]

mod support;

use axum::http::{Method, StatusCode};
use calada_core::testing::Failure;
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
        platform.open_project("Boutique").await;
        platform.create_project("samira", "Stats").await;
        for (who, project, database) in [
            ("karim", "boutique", "boutique-db"),
            ("samira", "stats", "stats-db"),
        ] {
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

async fn add(platform: &Platform, who: &str, path: &str) -> StatusCode {
    platform.send(who, Method::PUT, path, None).await.0
}

async fn set(platform: &Platform, who: &str, path: &str, role: &str) -> (StatusCode, Value) {
    platform.put(who, path, json!({ "role": role })).await
}

fn role_change(before: Value, after: Value) -> Value {
    json!([{"path": "/role", "before": before, "after": after}])
}

async fn entries(platform: &Platform) -> Vec<Value> {
    let sql = "SELECT jsonb_build_object('actor', actor_id, 'action', action, 'outcome', outcome,
                   'organization', organization_id, 'team', team_id, 'project', project_id,
                   'member', member_id,
                   'changes', changes, 'error', error->>'code')
               FROM audit.entries
               WHERE action LIKE '%member.%' OR action LIKE 'project_role.%' ORDER BY at, id";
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
        "team": team, "project": null, "member": member, "changes": changes, "error": null,
    })
}

async fn teams_of(platform: &Platform, person: &str) -> Vec<String> {
    let sql = "SELECT team_id FROM directory.members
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
async fn an_owner_of_the_organization_adds_someone_to_a_team_then_removes_them() {
    with_an_owner(async |platform| {
        let samira = of(WEB, "samira");
        for _ in 0..2 {
            assert_eq!(
                add(&platform, "olivia", &samira).await,
                StatusCode::NO_CONTENT
            );
        }
        assert_eq!(
            teams_of(&platform, "samira").await,
            ["donnees", "produit-web"]
        );
        for _ in 0..2 {
            let (status, _) = platform.delete("marc", &samira).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        assert_eq!(teams_of(&platform, "samira").await, ["donnees"]);
        assert_eq!(
            organization_role(&platform, "samira").await.as_deref(),
            Some("member")
        );

        let made = |actor, action| entry(actor, action, json!("produit-web"), "samira", json!([]));
        assert_eq!(
            entries(&platform).await,
            [
                made("olivia", "member.set"),
                made("olivia", "member.set"),
                made("marc", "member.remove"),
                made("marc", "member.remove"),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn someone_outside_the_organization_does_not_enter_through_a_team() {
    with_an_owner(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        for person in ["tom", "nobody"] {
            for path in [of(WEB, person), of(EXEMPLE, person)] {
                let (status, _) = match path.starts_with(WEB) {
                    true => platform.send("olivia", Method::PUT, &path, None).await,
                    false => set(&platform, "olivia", &path, "member").await,
                };
                assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            }
            assert_eq!(organization_role(&platform, person).await, None);
            assert!(teams_of(&platform, person).await.is_empty());
        }
        assert!(entries(&platform).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn only_owners_of_the_organization_change_the_members_of_a_team() {
    with_an_owner(async |platform| {
        sign_in(&platform, "tom", "Tom Nguyen").await;
        for (who, expected) in [
            ("karim", StatusCode::FORBIDDEN),
            ("samira", StatusCode::FORBIDDEN),
            ("tom", StatusCode::NOT_FOUND),
        ] {
            let path = of(WEB, "paul");
            assert_eq!(add(&platform, who, &path).await, expected, "{who}");
            assert_eq!(platform.delete(who, &path).await.0, expected, "{who}");
        }
        assert_eq!(teams_of(&platform, "paul").await, ["produit-web"]);
        let entries = entries(&platform).await;
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[5]["actor"], "tom");
        assert!(entries.iter().all(|entry| entry["outcome"] == "refused"
            && entry["error"] == "forbidden"
            && entry["member"] == "paul"));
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

        let (status, _) = set(&platform, "olivia", &of(EXEMPLE, "paul"), "owner").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            organization_role(&platform, "paul").await.as_deref(),
            Some("owner")
        );
        assert_eq!(
            entries(&platform).await[6],
            entry(
                "olivia",
                "organization_member.set",
                Value::Null,
                "paul",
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
        let (status, _) = platform.delete("olivia", &of(WEB, "lea")).await;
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
        add(&platform, "olivia", &of(DATA, "lea")).await;
        let (status, _) = platform.delete("olivia", &of(EXEMPLE, "lea")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        assert!(teams_of(&platform, "lea").await.is_empty());
        assert_eq!(organization_role(&platform, "lea").await, None);
        let kept = json!([named("User", "paul"), named("Group", "lea")]);
        assert_eq!(accesses(&platform, "boutique"), kept);
        assert_eq!(accesses(&platform, "stats"), kept);

        let revoked = revocations(&platform).await;
        assert_eq!(revoked.len(), 2);
        for (entry, (project, service)) in revoked
            .iter()
            .zip([("boutique", "boutique-db"), ("stats", "stats-db")])
        {
            assert_eq!(
                *entry,
                json!({
                    "actor": "olivia", "action": "access.revoke", "outcome": "allowed",
                    "team": null, "project": project, "service": service, "error": null,
                    "changes": role_change(json!("read"), Value::Null),
                    "beneficiary": "Léa Martin",
                })
            );
        }
        let left = |action, team, changes| entry("olivia", action, team, "lea", changes);
        let mut role = left(
            "project_role.remove",
            Value::Null,
            role_change(json!("developer"), Value::Null),
        );
        role["project"] = json!("boutique");
        assert_eq!(
            entries(&platform).await[1..],
            [
                left("member.remove", json!("donnees"), json!([])),
                left("member.remove", json!("produit-web"), json!([])),
                role,
                left(
                    "organization_member.remove",
                    Value::Null,
                    role_change(json!("member"), Value::Null)
                ),
            ]
        );
        assert_eq!(
            platform.get("lea", "/projects/boutique").await.0,
            StatusCode::NOT_FOUND
        );
    })
    .await;
}

#[tokio::test]
async fn the_only_owner_of_a_project_can_leave_and_the_project_stays() {
    with_databases(async |platform| {
        let (status, _) = platform.delete("olivia", &of(EXEMPLE, "karim")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            platform.get("karim", "/projects/boutique").await.0,
            StatusCode::NOT_FOUND
        );
        let (status, project) = platform.get("olivia", "/projects/boutique").await;
        assert_eq!(
            (status, &project["role"]),
            (StatusCode::OK, &json!("owner"))
        );
        assert_eq!(platform.get("lea", BOUTIQUE).await.0, StatusCode::OK);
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
        assert_eq!(teams_of(&platform, "lea").await, ["produit-web"]);
        assert_eq!(
            platform.get("lea", "/projects/boutique").await.0,
            StatusCode::OK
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
            of("/teams/nothing/members", "lea"),
            of("/teams/Nothing/members", "lea"),
            of(WEB, "%20"),
        ] {
            assert_eq!(
                add(&platform, "marc", &path).await,
                StatusCode::NOT_FOUND,
                "{path}"
            );
            let (status, _) = platform.delete("marc", &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        let path = of("/organizations/nothing/members", "lea");
        let (status, _) = set(&platform, "marc", &path, "owner").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            platform.delete("marc", &path).await.0,
            StatusCode::NOT_FOUND
        );
        assert!(entries(&platform).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_malformed_role_is_refused() {
    with_platform(async |platform| {
        let (status, body) = set(&platform, "marc", &of(EXEMPLE, "lea"), "viewer").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["details"]["fields"][0]["path"], "/role");
    })
    .await;
}
