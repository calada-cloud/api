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

const LABEL: &str = "calada.cloud/project";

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
    /// By namespace, then by name
    postgreses: BTreeMap<(String, String), Value>,
    failure: Option<Failure>,
}

/// The few operations of the Kubernetes API that Calada uses, in memory.
#[derive(Clone, Default)]
pub struct FakeCluster(Arc<Mutex<Cluster>>);

impl FakeCluster {
    pub fn platform(&self) -> KubernetesPlatform {
        let api = Router::new()
            .route(
                "/api/v1/namespaces",
                post(create_namespace).get(list_namespaces),
            )
            .route("/api/v1/namespaces/{name}", get(get_namespace))
            .route(
                "/apis/calada.cloud/v1alpha1/postgreses",
                get(list_all_postgreses),
            )
            .route(
                "/apis/calada.cloud/v1alpha1/namespaces/{namespace}/postgreses",
                post(create_postgres).get(list_postgreses),
            )
            .route(
                "/apis/calada.cloud/v1alpha1/namespaces/{namespace}/postgreses/{name}",
                get(get_postgres),
            )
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

    pub fn remove_namespace(&self, name: &str) {
        self.lock().namespaces.remove(name);
    }

    /// As `kubectl apply` would.
    pub fn add_postgres(&self, namespace: &str, name: &str, spec: Value) {
        let postgres = json!({"metadata": {"name": name}, "spec": spec});
        let _stored = self.lock().store(namespace, postgres);
    }

    pub fn postgres(&self, namespace: &str, name: &str) -> Option<Value> {
        let key = (namespace.to_owned(), name.to_owned());
        self.lock().postgreses.get(&key).cloned()
    }

    pub fn postgreses(&self) -> usize {
        self.lock().postgreses.len()
    }

    /// As the operator would.
    pub fn set_status(&self, namespace: &str, name: &str, status: Value) {
        let key = (namespace.to_owned(), name.to_owned());
        self.lock().postgreses.get_mut(&key).unwrap()["status"] = status;
    }

    fn lock(&self) -> MutexGuard<'_, Cluster> {
        self.0.lock().unwrap()
    }
}

impl Cluster {
    fn store(&mut self, namespace: &str, mut postgres: Value) -> Answer {
        let name = postgres["metadata"]["name"].as_str().unwrap().to_owned();
        let key = (namespace.to_owned(), name);
        if self.postgreses.contains_key(&key) {
            return status(StatusCode::CONFLICT);
        }
        postgres["apiVersion"] = json!("calada.cloud/v1alpha1");
        postgres["kind"] = json!("Postgres");
        postgres["metadata"]["namespace"] = json!(namespace);
        postgres["metadata"]["generation"] = json!(1);
        postgres["metadata"]["creationTimestamp"] = json!("2026-12-25T09:12:00Z");
        self.postgreses.insert(key, postgres.clone());
        (StatusCode::CREATED, Json(postgres))
    }

    fn list(&self, kind: &str, items: Vec<&Value>) -> Answer {
        let list = json!({"kind": kind, "metadata": {"resourceVersion": "1"}, "items": items});
        (StatusCode::OK, Json(list))
    }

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

async fn list_namespaces(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let labelled = |namespace: &&Value| !namespace["metadata"]["labels"][LABEL].is_null();
        let namespaces = cluster.namespaces.values().filter(labelled).collect();
        cluster.list("NamespaceList", namespaces)
    })
}

async fn list_all_postgreses(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let postgreses = cluster.postgreses.values().collect();
        cluster.list("PostgresList", postgreses)
    })
}

async fn list_postgreses(
    State(cluster): State<FakeCluster>,
    Path(namespace): Path<String>,
) -> Answer {
    cluster.lock().answer(|cluster| {
        let postgreses = cluster.postgreses.iter();
        let postgreses = postgreses.filter(|((found, _), _)| *found == namespace);
        cluster.list("PostgresList", postgreses.map(|(_, it)| it).collect())
    })
}

async fn create_postgres(
    State(cluster): State<FakeCluster>,
    Path(namespace): Path<String>,
    Json(postgres): Json<Value>,
) -> Answer {
    let mut cluster = cluster.lock();
    cluster.answer(|cluster| cluster.store(&namespace, postgres))
}

async fn get_postgres(
    State(cluster): State<FakeCluster>,
    Path(key): Path<(String, String)>,
) -> Answer {
    cluster
        .lock()
        .answer(|cluster| match cluster.postgreses.get(&key) {
            Some(postgres) => (StatusCode::OK, Json(postgres.clone())),
            None => status(StatusCode::NOT_FOUND),
        })
}
