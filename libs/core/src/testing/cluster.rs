use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use kube::Client;
use serde_json::{Value, json};

use crate::infrastructure::kubernetes::KubernetesPlatform;

const LABEL: &str = "calada.cloud/project";
const DELETED_AT: &str = "2026-12-26T10:00:00Z";

type Answer = (StatusCode, Json<Value>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Nothing is read nor written.
    Down,
    /// Requests are executed, but their answer is lost.
    LostAnswers,
    /// As `LostAnswers`, for a patch and a deletion only.
    LostChanges,
    /// The service account lacks a right.
    Forbidden,
}

#[derive(Default)]
struct Cluster {
    namespaces: BTreeMap<String, Value>,
    /// By namespace, then by name
    postgreses: BTreeMap<(String, String), Value>,
    deleted: BTreeMap<(String, String), Value>,
    deletions: u64,
    nodes: BTreeMap<String, Value>,
    pods: Vec<Value>,
    claims: Vec<Value>,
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
            .route("/api/v1/nodes", get(list_nodes))
            .route("/api/v1/pods", get(list_pods))
            .route("/api/v1/persistentvolumeclaims", get(list_claims))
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
                get(get_postgres)
                    .patch(patch_postgres)
                    .delete(delete_postgres),
            )
            .route(
                "/apis/calada.cloud/v1alpha1/deletedservices",
                get(list_all_deleted),
            )
            .route(
                "/apis/calada.cloud/v1alpha1/namespaces/{namespace}/deletedservices",
                get(list_deleted),
            )
            .route(
                "/apis/calada.cloud/v1alpha1/namespaces/{namespace}/deletedservices/{name}",
                patch(patch_deleted),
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

    pub fn set_node(&self, name: &str, ready: bool, cpu: &str, memory: &str, storage: &str) {
        let ready = if ready { "True" } else { "Unknown" };
        let node = json!({
            "metadata": {"name": name},
            "status": {
                "allocatable": {"cpu": cpu, "memory": memory, "ephemeral-storage": storage},
                "conditions": [{"type": "Ready", "status": ready}],
            },
        });
        self.lock().nodes.insert(name.to_owned(), node);
    }

    /// A pod with one container and one volume of 10Gi.
    pub fn add_pod(&self, namespace: &str, node: &str, phase: &str, cpu: &str, memory: &str) {
        let mut cluster = self.lock();
        let name = format!("pod-{}", cluster.pods.len());
        let volume = json!({"name": "data", "persistentVolumeClaim": {"claimName": name}});
        let requests = json!({"cpu": cpu, "memory": memory});
        cluster.pods.push(json!({
            "metadata": {"name": name, "namespace": namespace},
            "spec": {
                "nodeName": node,
                "containers": [{"name": "main", "resources": {"requests": requests}}],
                "volumes": [volume],
            },
            "status": {"phase": phase},
        }));
        cluster.claims.push(json!({
            "metadata": {"name": name, "namespace": namespace},
            "spec": {"resources": {"requests": {"storage": "10Gi"}}},
        }));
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
        let mut cluster = self.lock();
        let postgres = cluster.postgreses.get_mut(&key).unwrap();
        postgres["status"] = status;
        next_revision(postgres);
    }

    /// A `Postgres` that a finalizer still holds.
    pub fn start_deletion(&self, namespace: &str, name: &str) {
        let key = (namespace.to_owned(), name.to_owned());
        let mut cluster = self.lock();
        let postgres = cluster.postgreses.get_mut(&key).unwrap();
        postgres["metadata"]["deletionTimestamp"] = json!(DELETED_AT);
        next_revision(postgres);
    }

    /// The `DeletedService` of the database `name`.
    pub fn add_deleted_service(&self, namespace: &str, name: &str, spec: Value, deleted_at: &str) {
        self.lock().keep(namespace, name, spec, deleted_at);
    }

    /// The `DeletedService` of the database `name`.
    pub fn deleted_service(&self, namespace: &str, name: &str) -> Option<Value> {
        self.lock()
            .deleted
            .get(&deleted_key(namespace, name))
            .cloned()
    }

    /// The operator says when the data of `name` will be erased.
    pub fn confirm_erasure(&self, namespace: &str, name: &str, erase_at: &str) {
        let mut cluster = self.lock();
        let deleted = cluster.deleted.get_mut(&deleted_key(namespace, name));
        deleted.unwrap()["status"] = json!({"eraseAt": erase_at});
    }

    /// The operator creates the recovered `Postgres`, and has not removed the `DeletedService` yet.
    pub fn finish_recovery(&self, namespace: &str, name: &str) {
        let mut cluster = self.lock();
        let deleted = &cluster.deleted[&deleted_key(namespace, name)];
        let annotations = json!({"calada.cloud/recovered-from": deleted["metadata"]["uid"]});
        let postgres = json!({
            "metadata": {"name": name, "annotations": annotations},
            "spec": deleted["spec"]["source"]["spec"],
        });
        let _stored = cluster.store(namespace, postgres);
    }

    /// Removes the `DeletedService` of the database `name`.
    pub fn erase(&self, namespace: &str, name: &str) {
        self.lock().deleted.remove(&deleted_key(namespace, name));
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
        postgres["metadata"]["resourceVersion"] = json!("1");
        postgres["metadata"]["creationTimestamp"] = json!("2026-12-25T09:12:00Z");
        self.postgreses.insert(key, postgres.clone());
        (StatusCode::CREATED, Json(postgres))
    }

    fn keep(&mut self, namespace: &str, name: &str, mut spec: Value, deleted_at: &str) {
        if let Some(spec) = spec.as_object_mut() {
            spec.remove("access");
        }
        self.deletions += 1;
        let key = deleted_key(namespace, name);
        let uid = format!("00000000-0000-4000-8000-{:012}", self.deletions);
        let deleted = json!({
            "apiVersion": "calada.cloud/v1alpha1",
            "kind": "DeletedService",
            "metadata": {"name": key.1, "namespace": namespace, "uid": uid},
            "spec": {
                "recover": false,
                "deletedAt": deleted_at,
                "source": {"kind": "Postgres", "name": name, "spec": spec},
            },
        });
        self.deleted.insert(key, deleted);
    }

    fn list(&self, kind: &str, items: Vec<&Value>) -> Answer {
        let list = json!({"kind": kind, "metadata": {"resourceVersion": "1"}, "items": items});
        (StatusCode::OK, Json(list))
    }

    fn change(&mut self, request: impl FnOnce(&mut Self) -> Answer) -> Answer {
        let answer = self.answer(request);
        match self.failure {
            Some(Failure::LostChanges) => status(StatusCode::GATEWAY_TIMEOUT),
            _ => answer,
        }
    }

    fn answer(&mut self, request: impl FnOnce(&mut Self) -> Answer) -> Answer {
        match self.failure {
            None => request(self),
            Some(Failure::LostChanges) => request(self),
            Some(Failure::Down) => status(StatusCode::SERVICE_UNAVAILABLE),
            Some(Failure::Forbidden) => status(StatusCode::FORBIDDEN),
            Some(Failure::LostAnswers) => {
                let _lost = request(self);
                status(StatusCode::GATEWAY_TIMEOUT)
            }
        }
    }
}

fn deleted_key(namespace: &str, name: &str) -> (String, String) {
    (namespace.to_owned(), format!("postgres-{name}"))
}

fn next_revision(postgres: &mut Value) {
    let revision = postgres["metadata"]["resourceVersion"].as_str().unwrap();
    let next = revision.parse::<u64>().unwrap() + 1;
    postgres["metadata"]["resourceVersion"] = json!(next.to_string());
}

/// RFC 7386
fn merge(target: &mut Value, patch: Value) {
    let Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    for (name, value) in patch {
        match value {
            Value::Null => drop(target.as_object_mut().unwrap().remove(&name)),
            value => merge(&mut target[&name], value),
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

async fn list_nodes(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let nodes = cluster.nodes.values().collect();
        cluster.list("NodeList", nodes)
    })
}

async fn list_pods(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let pods = cluster.pods.iter().collect();
        cluster.list("PodList", pods)
    })
}

async fn list_claims(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let claims = cluster.claims.iter().collect();
        cluster.list("PersistentVolumeClaimList", claims)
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

async fn patch_postgres(
    State(cluster): State<FakeCluster>,
    Path(key): Path<(String, String)>,
    Json(patch): Json<Value>,
) -> Answer {
    cluster.lock().change(|cluster| {
        let Some(postgres) = cluster.postgreses.get_mut(&key) else {
            return status(StatusCode::NOT_FOUND);
        };
        let expected = &patch["metadata"]["resourceVersion"];
        if !expected.is_null() && *expected != postgres["metadata"]["resourceVersion"] {
            return status(StatusCode::CONFLICT);
        }
        let before = postgres["spec"].clone();
        merge(postgres, patch);
        if postgres["spec"] != before {
            next_revision(postgres);
            let generation = postgres["metadata"]["generation"].as_i64().unwrap();
            postgres["metadata"]["generation"] = json!(generation + 1);
        }
        (StatusCode::OK, Json(postgres.clone()))
    })
}

async fn delete_postgres(
    State(cluster): State<FakeCluster>,
    Path(key): Path<(String, String)>,
) -> Answer {
    cluster.lock().change(|cluster| {
        let Some(postgres) = cluster.postgreses.remove(&key) else {
            return status(StatusCode::NOT_FOUND);
        };
        let retain_days = &postgres["spec"]["deletion"]["retainDays"];
        if retain_days.as_i64().unwrap_or(7) > 0 {
            cluster.keep(&key.0, &key.1, postgres["spec"].clone(), DELETED_AT);
        }
        (StatusCode::OK, Json(postgres))
    })
}

async fn list_all_deleted(State(cluster): State<FakeCluster>) -> Answer {
    cluster.lock().answer(|cluster| {
        let deleted = cluster.deleted.values().collect();
        cluster.list("DeletedServiceList", deleted)
    })
}

async fn list_deleted(State(cluster): State<FakeCluster>, Path(namespace): Path<String>) -> Answer {
    cluster.lock().answer(|cluster| {
        let deleted = cluster.deleted.iter();
        let deleted = deleted.filter(|((found, _), _)| *found == namespace);
        cluster.list("DeletedServiceList", deleted.map(|(_, it)| it).collect())
    })
}

async fn patch_deleted(
    State(cluster): State<FakeCluster>,
    Path(key): Path<(String, String)>,
    Json(patch): Json<Value>,
) -> Answer {
    cluster.lock().change(|cluster| {
        let Some(deleted) = cluster.deleted.get_mut(&key) else {
            return status(StatusCode::NOT_FOUND);
        };
        merge(deleted, patch);
        (StatusCode::OK, Json(deleted.clone()))
    })
}
