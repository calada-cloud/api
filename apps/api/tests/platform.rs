#![allow(clippy::unwrap_used)]

mod support;

use axum::http::StatusCode;
use calada_core::{domain::platform::history::Schedule, testing::Failure};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use support::{Platform, with_platform};

const HOUR: SignedDuration = SignedDuration::from_hours(1);

fn resources(cpu: &str, memory: &str, storage: &str) -> Value {
    json!({"cpu": cpu, "memory": memory, "storage": storage})
}

async fn with_boutique(test: impl AsyncFnOnce(Platform)) {
    with_platform(async |platform| {
        let project = json!({"team": "produit-web", "name": "Boutique"});
        let (status, _) = platform.post("karim", "/projects", project).await;
        assert_eq!(status, StatusCode::CREATED);
        platform.enlarge("boutique").await;
        test(platform).await;
    })
    .await;
}

async fn add_database(platform: &Platform, name: &str) {
    let request = json!({
        "kind": "database", "name": name, "version": "18", "copies": 2,
        "resources": resources("1", "2Gi", "1Gi"),
    });
    let (status, _) = platform
        .post("lea", "/projects/boutique/services", request)
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

async fn history(platform: &Platform) -> Vec<Value> {
    let (status, seen) = platform.get("marc", "/platform").await;
    assert_eq!(status, StatusCode::OK);
    seen["memoryHistory"].as_array().unwrap().clone()
}

/// The last midnight that went by.
fn midnight() -> Timestamp {
    let now = Timestamp::now().as_second();
    Timestamp::from_second(now - now.rem_euclid(86_400)).unwrap()
}

#[tokio::test]
async fn each_machine_says_what_it_offers_and_what_is_reserved_on_it() {
    with_boutique(async |platform| {
        platform
            .cluster
            .set_node("lame-2", false, "32", "96Gi", "1Ti");
        platform
            .cluster
            .set_node("lame-1", true, "31850m", "64Gi", "500Gi");
        for (namespace, phase) in [
            ("boutique", "Running"),
            ("boutique", "Pending"),
            ("boutique", "Succeeded"),
            ("kube-system", "Running"),
        ] {
            platform
                .cluster
                .add_pod(namespace, "lame-1", phase, "500m", "2Gi");
        }
        let (status, seen) = platform.get("marc", "/platform").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            seen["machines"],
            json!([
                {
                    "name": "lame-1", "online": true,
                    "capacity": resources("31850m", "64Gi", "500Gi"),
                    "used": resources("1", "4Gi", "20Gi"),
                },
                {
                    "name": "lame-2", "online": false,
                    "capacity": resources("32", "96Gi", "1Ti"),
                    "used": resources("0", "0", "0"),
                },
            ])
        );
    })
    .await;
}

#[tokio::test]
async fn only_the_infra_team_sees_the_platform() {
    with_boutique(async |platform| {
        assert_eq!(
            platform.get("karim", "/platform").await.0,
            StatusCode::FORBIDDEN
        );
        platform.cluster.fail(Failure::Down);
        let (status, _) = platform.get("marc", "/platform").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    })
    .await;
}

#[tokio::test]
async fn the_memory_is_recorded_once_at_midnight() {
    with_boutique(async |platform| {
        add_database(&platform, "a-db").await;
        let midnight = midnight();
        let usecase = &platform.usecase;
        let mut one = Schedule::starting(midnight - HOUR);
        let mut other = Schedule::starting(midnight - HOUR);
        let mut late = Schedule::starting(midnight + SignedDuration::from_secs(1));

        usecase
            .record_memory(&mut one, midnight - SignedDuration::from_secs(1))
            .await
            .unwrap();
        assert!(history(&platform).await.is_empty());

        let soon = midnight + SignedDuration::from_secs(20);
        usecase.record_memory(&mut late, soon).await.unwrap();
        assert!(
            history(&platform).await.is_empty(),
            "the API was stopped at midnight"
        );

        let (first, second) = tokio::join!(
            usecase.record_memory(&mut one, soon),
            usecase.record_memory(&mut other, soon),
        );
        assert_eq!((first, second), (Ok(()), Ok(())));
        add_database(&platform, "b-db").await;
        usecase
            .record_memory(&mut one, soon + SignedDuration::from_secs(30))
            .await
            .unwrap();
        let expected = json!([{"at": midnight.to_string(), "used": "4Gi"}]);
        assert_eq!(json!(history(&platform).await), expected);
    })
    .await;
}

#[tokio::test]
async fn a_midnight_without_kubernetes_is_tried_again_then_left_out() {
    with_boutique(async |platform| {
        let midnight = midnight();
        let usecase = &platform.usecase;
        let mut schedule = Schedule::starting(midnight - HOUR);
        platform.cluster.fail(Failure::Down);
        assert!(
            usecase
                .record_memory(&mut schedule, midnight)
                .await
                .is_err()
        );
        platform.cluster.fail(None);
        let mut given_up = schedule;
        usecase
            .record_memory(&mut given_up, midnight + HOUR)
            .await
            .unwrap();
        assert!(history(&platform).await.is_empty());

        let again = midnight + SignedDuration::from_mins(1);
        usecase.record_memory(&mut schedule, again).await.unwrap();
        assert_eq!(history(&platform).await[0]["used"], "0");
    })
    .await;
}

#[tokio::test]
async fn the_history_keeps_thirty_days() {
    with_boutique(async |platform| {
        let last = midnight();
        let mut schedule = Schedule::starting(last - HOUR * (24 * 35));
        for day in (0..35).rev().filter(|day| *day != 7) {
            let now = last - HOUR * (24 * day);
            platform
                .usecase
                .record_memory(&mut schedule, now)
                .await
                .unwrap();
        }
        let days = history(&platform).await;
        assert_eq!(days.len(), 29, "one of the 30 days is missing");
        assert_eq!(days[0]["at"], (last - HOUR * (24 * 29)).to_string());
        assert_eq!(days[28]["at"], last.to_string());
        let sql = "SELECT count(*)::text FROM platform.memory_history";
        assert_eq!(platform.text(sql).await, "29");
    })
    .await;
}
