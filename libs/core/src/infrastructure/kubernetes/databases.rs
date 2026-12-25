use std::{collections::HashMap, fmt::Debug};

use calada_common::CoreError;
use k8s_openapi::NamespaceResourceScope;
use kube::{
    Api, Resource, ResourceExt,
    api::{DeleteParams, ListParams, Patch, PatchParams, PostParams},
};
use serde::de::DeserializeOwned;
use serde_json::json;
use uuid::Uuid;

use super::{
    KubernetesPlatform, REQUEST_TIMEOUT,
    deleted_services::{self, DeletedService},
    error::{CreationFailure, within},
    namespaces::ManagedNamespace,
    postgres::Postgres,
};
use crate::domain::{
    creation::CreationOutcome,
    identifier::Identifier,
    project::Project,
    service::{
        CreateDatabase, CreationMark, Database, DatabasePatch, Inventory,
        ports::{ChangeFailure, Databases},
    },
};

const NOT_FOUND: u16 = 404;
const CONFLICT: u16 = 409;

enum Scope {
    Nowhere,
    Namespace(ManagedNamespace),
    Cluster(HashMap<String, ManagedNamespace>),
}

impl KubernetesPlatform {
    fn postgreses(&self, namespace: &ManagedNamespace) -> Api<Postgres> {
        Api::namespaced(self.client.clone(), namespace.name().as_str())
    }

    async fn postgres(
        &self,
        namespace: &ManagedNamespace,
        name: &Identifier,
    ) -> Result<Option<Postgres>, CoreError> {
        let postgreses = self.postgreses(namespace);
        let found = within(REQUEST_TIMEOUT, postgreses.get_opt(name.as_str())).await;
        found.map_err(CoreError::from)
    }

    async fn scope(&self, projects: &[Project]) -> Result<Scope, CoreError> {
        Ok(match projects {
            [] => Scope::Nowhere,
            [project] => {
                let namespace = self.managed(project).await?;
                Scope::Namespace(namespace.ok_or_else(|| lost(project))?)
            }
            projects => Scope::Cluster(self.all_managed(projects).await?),
        })
    }

    async fn listed<K>(&self, scope: &Scope) -> Result<Vec<(Identifier, K)>, CoreError>
    where
        K: Resource<DynamicType = (), Scope = NamespaceResourceScope>,
        K: Clone + Debug + DeserializeOwned + Send,
    {
        let everything = ListParams::default();
        Ok(match scope {
            Scope::Nowhere => Vec::new(),
            Scope::Namespace(namespace) => {
                let project = namespace.name();
                let api = Api::<K>::namespaced(self.client.clone(), project.as_str());
                let found = within(REQUEST_TIMEOUT, api.list(&everything)).await?;
                let found = found.items.into_iter();
                found.map(|item| (project.clone(), item)).collect()
            }
            Scope::Cluster(managed) => {
                let api = Api::<K>::all(self.client.clone());
                let found = within(REQUEST_TIMEOUT, api.list(&everything)).await?;
                let found = found.items.into_iter();
                found
                    .filter_map(|item| {
                        let namespace = managed.get(&item.namespace()?)?;
                        Some((namespace.name().clone(), item))
                    })
                    .collect()
            }
        })
    }
}

impl Databases for KubernetesPlatform {
    async fn list(&self, projects: &[Project]) -> Result<Vec<Database>, CoreError> {
        let scope = self.scope(projects).await?;
        let postgreses = self.listed::<Postgres>(&scope).await?;
        Ok(deleted_services::existing(postgreses))
    }

    async fn inventory(&self, projects: &[Project]) -> Result<Inventory, CoreError> {
        let scope = self.scope(projects).await?;
        let postgreses = self.listed::<Postgres>(&scope).await?;
        let deleted = self.listed::<DeletedService>(&scope).await?;
        Ok(deleted_services::inventory(postgreses, deleted))
    }

    async fn recover(
        &self,
        project: &Project,
        name: &Identifier,
    ) -> Result<Option<Database>, CoreError> {
        let namespace = self.managed(project).await?;
        let namespace = namespace.ok_or_else(|| lost(project))?;
        let deleted =
            Api::<DeletedService>::namespaced(self.client.clone(), namespace.name().as_str());
        let resource = deleted_services::resource_name(name.as_str());
        let body = Patch::Merge(json!({"spec": {"recover": true}}));
        let params = PatchParams::default();
        match within(REQUEST_TIMEOUT, deleted.patch(&resource, &params, &body)).await {
            Ok(deleted) => deleted.into_recovered(project.id.clone()).map(Some),
            Err(error) if error.code() == Some(NOT_FOUND) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn find(
        &self,
        project: &Project,
        name: &Identifier,
    ) -> Result<Option<Database>, CoreError> {
        let namespace = self.managed(project).await?;
        let namespace = namespace.ok_or_else(|| lost(project))?;
        let found = self.postgres(&namespace, name).await?;
        let found = found.filter(|postgres| !deleted_services::is_deleting(postgres));
        Ok(found.map(|postgres| postgres.into_database(project.id.clone())))
    }

    async fn create(
        &self,
        project: &Project,
        database: &CreateDatabase,
        mark: &CreationMark,
    ) -> CreationOutcome<Database> {
        let namespace = match self.managed(project).await {
            Ok(Some(namespace)) => namespace,
            Ok(None) => return CreationOutcome::NotCreated(lost(project)),
            Err(error) => return CreationOutcome::NotCreated(error),
        };
        let postgreses = self.postgreses(&namespace);
        let postgres = Postgres::requested(database, mark);
        let params = PostParams::default();
        let creation = within(REQUEST_TIMEOUT, postgreses.create(&params, &postgres)).await;
        match creation.map_err(CreationFailure::from) {
            Ok(postgres) => CreationOutcome::Created(postgres.into_database(project.id.clone())),
            Err(CreationFailure::Other(CreationOutcome::NotCreated(cause))) => {
                CreationOutcome::NotCreated(cause)
            }
            Err(CreationFailure::Other(CreationOutcome::Unknown(cause))) => {
                CreationOutcome::Unknown(cause)
            }
            Err(_) => self
                .outcome(project, &database.name, mark.id)
                .await
                .unwrap_or_else(|error| CreationOutcome::Unknown(error.to_string())),
        }
    }

    async fn change(
        &self,
        project: &Project,
        current: &Database,
        patch: &DatabasePatch,
    ) -> Result<Database, ChangeFailure> {
        let namespace = self.managed(project).await.map_err(ChangeFailure::Failed)?;
        let namespace = namespace.ok_or_else(|| ChangeFailure::Failed(lost(project)))?;
        let postgreses = self.postgreses(&namespace);
        let body = Patch::Merge(Postgres::change(current.revision.as_deref(), patch));
        let params = PatchParams::default();
        let changed = postgreses.patch(&current.name, &params, &body);
        let error = match within(REQUEST_TIMEOUT, changed).await {
            Ok(postgres) => return Ok(postgres.into_database(project.id.clone())),
            Err(error) => error,
        };
        match error.code() {
            Some(CONFLICT) => return Err(ChangeFailure::Outdated),
            Some(NOT_FOUND) => return Err(ChangeFailure::Gone),
            _ => {}
        }
        let error = CoreError::from(error);
        if !matches!(error, CoreError::Unavailable(_)) {
            return Err(ChangeFailure::Failed(error));
        }
        // The change may have been made although its answer was lost.
        let found = within(REQUEST_TIMEOUT, postgreses.get(&current.name)).await;
        found
            .map(|postgres| postgres.into_database(project.id.clone()))
            .ok()
            .filter(|found| found.revision != current.revision && patch.is_applied_to(found))
            .ok_or(ChangeFailure::Failed(error))
    }

    async fn delete(&self, project: &Project, name: &Identifier) -> Result<bool, CoreError> {
        let namespace = self.managed(project).await?;
        let namespace = namespace.ok_or_else(|| lost(project))?;
        let postgreses = self.postgreses(&namespace);
        let params = DeleteParams::default();
        let deleted = within(REQUEST_TIMEOUT, postgreses.delete(name.as_str(), &params)).await;
        let error = match deleted {
            Ok(_) => return Ok(true),
            Err(error) if error.code() == Some(NOT_FOUND) => return Ok(false),
            Err(error) => CoreError::from(error),
        };
        match self.postgres(&namespace, name).await {
            Ok(None) => Ok(true),
            Ok(Some(postgres)) if deleted_services::is_deleting(&postgres) => Ok(true),
            Ok(Some(_)) | Err(_) => Err(error),
        }
    }

    async fn outcome(
        &self,
        project: &Project,
        name: &Identifier,
        creation: Uuid,
    ) -> Result<CreationOutcome<Database>, CoreError> {
        let found = match self.managed(project).await? {
            Some(namespace) => self.postgres(&namespace, name).await?,
            None => None,
        };
        Ok(match found {
            Some(postgres) if postgres.comes_from(creation) => {
                CreationOutcome::Created(postgres.into_database(project.id.clone()))
            }
            Some(_) => CreationOutcome::Taken,
            None => {
                let cause = format!("kubernetes never created the database {name}");
                CreationOutcome::NotCreated(CoreError::Unavailable(cause))
            }
        })
    }
}

fn lost(project: &Project) -> CoreError {
    let project = &project.id;
    CoreError::Internal(format!("the namespace {project} is gone or is not ours"))
}
