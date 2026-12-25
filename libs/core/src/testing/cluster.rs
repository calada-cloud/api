use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use kube::Client;
use serde_json::{Value, json};

use crate::infrastructure::kubernetes::KubernetesPlatform;

type Answer = (StatusCode, Json<Value>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Nothing is read nor written.
    Down,
    /// Requests are executed, but their answer is lost.
    LostAnswers,
    /// The service account lacks a right.
    Forbidden,
}

#[derive(Default)]
struct Cluster {
    namespaces: BTreeMap<String, Value>,
    failure: Option<Failure>,
}

/// The few operations of the Kubernetes API that Calada uses, in memory.
#[derive(Clone, Default)]
pub struct FakeCluster(Arc<Mutex<Cluster>>);

impl FakeCluster {
    pub fn platform(&self) -> KubernetesPlatform {
        let api = Router::new()
            .route("/api/v1/namespaces", post(create_namespace))
            .route("/api/v1/namespaces/{name}", get(get_namespace))
            .with_state(self.clone());
        KubernetesPlatform::new(Client::new(api, "default"))
    }

    pub fn fail(&self, failure: impl Into<Option<Failure>>) {
        self.lock().failure = failure.into();
    }

    pub fn add_namespace(&self, name: &str, labels: Value) {
        let namespace = json!({"metadata": {"name": name, "labels": labels}});
        self.lock().namespaces.insert(name.to_owned(), namespace);
    }

    pub fn labels(&self, namespace: &str) -> Option<Value> {
        let cluster = self.lock();
        let namespace = cluster.namespaces.get(namespace)?;
        Some(namespace["metadata"]["labels"].clone())
    }

    fn lock(&self) -> MutexGuard<'_, Cluster> {
        self.0.lock().unwrap()
    }
}

impl Cluster {
    fn answer(&mut self, request: impl FnOnce(&mut Self) -> Answer) -> Answer {
        match self.failure {
            None => request(self),
            Some(Failure::Down) => status(StatusCode::SERVICE_UNAVAILABLE),
            Some(Failure::Forbidden) => status(StatusCode::FORBIDDEN),
            Some(Failure::LostAnswers) => {
                let _lost = request(self);
                status(StatusCode::GATEWAY_TIMEOUT)
            }
        }
    }
}

fn status(code: StatusCode) -> Answer {
    let reason = code.canonical_reason().unwrap_or_default();
    let status = json!({
        "kind": "Status",
        "apiVersion": "v1",
        "metadata": {},
        "status": "Failure",
        "message": reason,
        "reason": reason.replace(' ', ""),
        "code": code.as_u16(),
    });
    (code, Json(status))
}

async fn create_namespace(
    State(cluster): State<FakeCluster>,
    Json(namespace): Json<Value>,
) -> Answer {
    cluster.lock().answer(|cluster| {
        let name = namespace["metadata"]["name"].as_str().unwrap().to_owned();
        if cluster.namespaces.contains_key(&name) {
            return status(StatusCode::CONFLICT);
        }
        cluster.namespaces.insert(name, namespace.clone());
        (StatusCode::CREATED, Json(namespace))
    })
}

async fn get_namespace(State(cluster): State<FakeCluster>, Path(name): Path<String>) -> Answer {
    cluster
        .lock()
        .answer(|cluster| match cluster.namespaces.get(&name) {
            Some(namespace) => (StatusCode::OK, Json(namespace.clone())),
            None => status(StatusCode::NOT_FOUND),
        })
}
