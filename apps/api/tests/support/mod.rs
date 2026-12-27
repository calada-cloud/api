#![allow(dead_code)]

pub mod contract;

use std::time::Duration;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header::AUTHORIZATION},
};
use calada_api::router::router;
use calada_auth::{
    Authorities, FerrisKeyVerifier, KeyRefresh,
    testing::{AUDIENCE, FakeIssuer},
};
use calada_core::{
    CaladaUseCase, ImportUseCase,
    domain::{
        directory::{Directory, file::DirectoryFile},
        person::{InfraTeam, PersonId},
        resources::Resources,
        service::connection::DatabaseSignIn,
    },
    testing::{FakeCluster, with_database},
};
use calada_handlers::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

pub struct Platform {
    pub pool: PgPool,
    pub cluster: FakeCluster,
    pub usecase: CaladaUseCase,
    issuer: FakeIssuer,
    app: Router,
}

/// Karim, Léa and Paul are in the team Produit web, Samira in Données. Marc is in the infra team.
pub async fn with_platform(test: impl AsyncFnOnce(Platform)) {
    with_sign_in(None, test).await;
}

/// The same platform, where people can sign in to databases.
pub async fn with_sign_in(sign_in: Option<DatabaseSignIn>, test: impl AsyncFnOnce(Platform)) {
    with_database(async |pool| {
        import(&pool, teams()).await;
        let cluster = FakeCluster::default();
        let marc = PersonId::try_from("marc".to_owned()).unwrap();
        let infra = InfraTeam::from_iter([marc]);
        let project_quota = Resources {
            cpu_millicores: 2000,
            memory_mib: 4 * 1024,
            storage_mib: 20 * 1024,
        };
        let usecase = CaladaUseCase::new(pool.clone(), cluster.platform(), infra, project_quota)
            .with_database_sign_in(sign_in);
        let issuer = FakeIssuer::start().await;
        let state = AppState {
            usecase: usecase.clone(),
            verifier: FerrisKeyVerifier::new(
                issuer.issuer(),
                AUDIENCE,
                &Authorities::default(),
                KeyRefresh::default(),
            )
            .unwrap(),
        };
        let app = router(state, &[]).unwrap();
        test(Platform {
            pool,
            cluster,
            usecase,
            issuer,
            app,
        })
        .await;
    })
    .await;
}

pub fn teams() -> Value {
    json!([{"id": "exemple", "name": "Exemple",
        "quota": {"cpu": "32", "memory": "128Gi", "storage": "2Ti"},
        "teams": [
        {
            "id": "produit-web", "name": "Produit web",
            "members": [
                {"id": "karim", "name": "Karim Haddad"},
                {"id": "lea", "name": "Léa Martin"},
                {"id": "paul", "name": "Paul Girard"},
            ],
        },
        {
            "id": "donnees", "name": "Données",
            "members": [{"id": "samira", "name": "Samira Benali"}],
        },
    ]}])
}

pub async fn import(pool: &PgPool, organizations: Value) {
    let file = json!({ "organizations": organizations });
    let file: DirectoryFile = serde_json::from_value(file).unwrap();
    let directory = Directory::try_from(file).unwrap();
    let usecase = ImportUseCase::new(pool.clone());
    usecase.import(&directory).await.unwrap();
}

impl Platform {
    pub async fn get(&self, who: &str, path: &str) -> (StatusCode, Value) {
        self.send(who, Method::GET, path, None).await
    }

    pub async fn post(&self, who: &str, path: &str, body: Value) -> (StatusCode, Value) {
        self.send(who, Method::POST, path, Some(body)).await
    }

    pub async fn patch(&self, who: &str, path: &str, body: Value) -> (StatusCode, Value) {
        self.send(who, Method::PATCH, path, Some(body)).await
    }

    pub async fn put(&self, who: &str, path: &str, body: Value) -> (StatusCode, Value) {
        self.send(who, Method::PUT, path, Some(body)).await
    }

    pub async fn delete(&self, who: &str, path: &str) -> (StatusCode, Value) {
        self.send(who, Method::DELETE, path, None).await
    }

    pub async fn get_as(&self, who: &str, name: &str, path: &str) -> (StatusCode, Value) {
        let (given, family) = name.split_once(' ').unwrap();
        let mut claims = self.issuer.claims(who);
        claims["given_name"] = json!(given);
        claims["family_name"] = json!(family);
        claims["preferred_username"] = json!(who);
        let token = self.issuer.key.sign(&claims);
        self.request(&token, Method::GET, path, None).await
    }

    pub async fn get_without_token(&self, path: &str) -> (StatusCode, Value) {
        let request = Request::get(format!("/api/v1{path}"))
            .body(Body::empty())
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = serde_json::from_slice(&body).unwrap();
        contract::check(&Method::GET, path, status, &body);
        (status, body)
    }

    pub async fn send(
        &self,
        who: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let token = self.issuer.token(who);
        self.request(&token, method, path, body).await
    }

    async fn request(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let body = body.map(|body| body.to_string()).unwrap_or_default();
        let request = Request::builder()
            .method(method.clone())
            .uri(format!("/api/v1{path}"))
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = match body.is_empty() {
            true => Value::Null,
            false => serde_json::from_slice(&body).unwrap(),
        };
        contract::check(&method, path, status, &body);
        (status, body)
    }

    /// Asks for a path that the contract does not have.
    pub async fn get_unknown(&self, who: &str, path: &str) -> (StatusCode, Value) {
        let request = Request::get(format!("/api/v1{path}"))
            .header(AUTHORIZATION, format!("Bearer {}", self.issuer.token(who)))
            .body(Body::empty())
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    pub async fn create_project(&self, who: &str, name: &str) -> (StatusCode, Value) {
        let project = json!({"organization": "exemple", "name": name});
        self.post(who, "/projects", project).await
    }

    /// A project that Karim owns, where Léa is a developer and Paul a viewer.
    pub async fn open_project(&self, name: &str) {
        let (status, project) = self.create_project("karim", name).await;
        assert_eq!(status, StatusCode::CREATED);
        self.share(project["id"].as_str().unwrap()).await;
    }

    /// Gives a project to Léa and Paul, without any entry in the audit log.
    pub async fn share(&self, project: &str) {
        let sql = "INSERT INTO directory.project_people (project_id, person_id, role)
                   VALUES ($1, 'lea', 'developer'), ($1, 'paul', 'viewer')";
        let done = sqlx::query(sql).bind(project).execute(&self.pool).await;
        assert_eq!(done.unwrap().rows_affected(), 2);
    }

    /// Boutique, shared by Karim, with 16 cores, 32Gi, 500Gi and databases of 16Gi at most.
    /// Statistiques, of Samira only, with 8 cores, 64Gi and 1Ti.
    pub async fn open_projects(&self) {
        self.open_project("Boutique").await;
        let (status, _) = self.create_project("samira", "Statistiques").await;
        assert_eq!(status, StatusCode::CREATED);
        self.enlarge("boutique").await;
        let sql = "UPDATE quotas.limits SET cpu_millicores = 8000, memory_mib = 65536,
                       storage_mib = 1048576 WHERE project_id = 'statistiques'";
        sqlx::query(sql).execute(&self.pool).await.unwrap();
    }

    /// Gives a project 16 cores, 32Gi and 500Gi, for databases of 16Gi at most.
    pub async fn enlarge(&self, project: &str) {
        for sql in [
            "UPDATE quotas.limits SET cpu_millicores = 16000, memory_mib = 32768,
                 storage_mib = 512000 WHERE project_id = $1",
            "INSERT INTO quotas.rules (project_id, service_kind, mode, maximum_resource, maximum_amount)
             VALUES ($1, 'database', 'limited', 'memory', 16384)",
        ] {
            let done = sqlx::query(sql).bind(project).execute(&self.pool).await;
            assert_eq!(done.unwrap().rows_affected(), 1);
        }
    }

    pub async fn text(&self, sql: &'static str) -> String {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    /// Commits `change` once `waiting` is held by its locks, and gives the answer of `waiting`.
    pub async fn during<T>(&self, change: &[&str], waiting: impl Future<Output = T>) -> T {
        let mut tx = self.pool.begin().await.unwrap();
        for sql in change {
            sqlx::query(sql).execute(&mut *tx).await.unwrap();
        }
        let commit = async {
            let blocked = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                           WHERE datname = current_database() AND wait_event_type = 'Lock')";
            for _ in 0..500 {
                if sqlx::query_scalar(blocked)
                    .fetch_one(&self.pool)
                    .await
                    .unwrap()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            tx.commit().await.unwrap();
        };
        futures::future::join(waiting, commit).await.0
    }

    pub async fn pending(&self) -> i64 {
        let sql = "SELECT count(*) FROM provisioning.pending_creations";
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    pub async fn two_minutes_pass(&self) {
        let sql = "UPDATE provisioning.pending_creations SET created_at = created_at - INTERVAL '3 minutes'";
        sqlx::query(sql).execute(&self.pool).await.unwrap();
    }

    pub async fn audit(&self) -> Vec<Value> {
        let sql =
            "SELECT jsonb_build_object('actor', actor_id, 'action', action, 'outcome', outcome,
                       'team', team_id, 'project', project_id, 'service', service_name, 'changes', changes, 'error', error,
                       'beneficiary', beneficiary_name)
                   FROM audit.entries ORDER BY at, id";
        sqlx::query_scalar(sql).fetch_all(&self.pool).await.unwrap()
    }
}
