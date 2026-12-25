use calada_common::CoreError;
use kube::{
    Api, ResourceExt,
    api::{DeleteParams, ListParams, Patch, PatchParams, PostParams},
};
use uuid::Uuid;

use super::{
    KubernetesPlatform, REQUEST_TIMEOUT,
    error::{CreationFailure, within},
    namespaces::ManagedNamespace,
    postgres::Postgres,
};
use crate::domain::{
    creation::CreationOutcome,
    identifier::Identifier,
    project::Project,
    service::{
        CreateDatabase, CreationMark, Database, DatabasePatch,
        ports::{ChangeFailure, Databases},
    },
};

const NOT_FOUND: u16 = 404;
const CONFLICT: u16 = 409;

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
}

impl Databases for KubernetesPlatform {
    async fn list(&self, projects: &[Project]) -> Result<Vec<Database>, CoreError> {
        let everything = ListParams::default();
        let found = match projects {
            [] => return Ok(Vec::new()),
            [project] => {
                let namespace = self.managed(project).await?;
                let namespace = namespace.ok_or_else(|| lost(project))?;
                let postgreses = self.postgreses(&namespace);
                let found = within(REQUEST_TIMEOUT, postgreses.list(&everything)).await?;
                let found = found.items.into_iter();
                found
                    .map(|postgres| (project.id.clone(), postgres))
                    .collect::<Vec<_>>()
            }
            projects => {
                let managed = self.all_managed(projects).await?;
                let postgreses = Api::<Postgres>::all(self.client.clone());
                let found = within(REQUEST_TIMEOUT, postgreses.list(&everything)).await?;
                let found = found.items.into_iter();
                found
                    .filter_map(|postgres| {
                        let namespace = managed.get(&postgres.namespace()?)?;
                        Some((namespace.name().clone(), postgres))
                    })
                    .collect()
            }
        };
        let mut databases = found
            .into_iter()
            .map(|(project, postgres)| postgres.into_database(project))
            .collect::<Vec<_>>();
        databases.sort_by(|a, b| (&a.project, &a.name).cmp(&(&b.project, &b.name)));
        Ok(databases)
    }

    async fn find(
        &self,
        project: &Project,
        name: &Identifier,
    ) -> Result<Option<Database>, CoreError> {
        let namespace = self.managed(project).await?;
        let namespace = namespace.ok_or_else(|| lost(project))?;
        let found = self.postgres(&namespace, name).await?;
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
