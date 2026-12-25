use std::collections::HashMap;

use calada_common::CoreError;
use k8s_openapi::api::core::v1::Namespace;
use kube::{Api, ResourceExt, api::ListParams};
use uuid::Uuid;

use super::{
    KubernetesPlatform, REQUEST_TIMEOUT,
    error::{KubernetesError, within},
};
use crate::domain::{identifier::Identifier, project::Project};

pub const PROJECT_LABEL: &str = "calada.cloud/project";

/// The namespace of a project, once its label was compared with the database.
pub struct ManagedNamespace(Identifier);

impl ManagedNamespace {
    pub fn name(&self) -> &Identifier {
        &self.0
    }
}

impl KubernetesPlatform {
    pub fn namespaces(&self) -> Api<Namespace> {
        Api::all(self.client.clone())
    }

    pub async fn namespace(&self, name: &Identifier) -> Result<Option<Namespace>, KubernetesError> {
        let namespaces = self.namespaces();
        within(REQUEST_TIMEOUT, namespaces.get_opt(name.as_str())).await
    }

    /// `None` when the namespace is gone, or is not the one that Calada created.
    pub async fn managed(&self, project: &Project) -> Result<Option<ManagedNamespace>, CoreError> {
        let namespace = self.namespace(&project.id).await?;
        let owned = namespace.is_some_and(|namespace| is_owned(&namespace, project.uid));
        Ok(owned.then(|| ManagedNamespace(project.id.clone())))
    }

    pub async fn all_managed(
        &self,
        projects: &[Project],
    ) -> Result<HashMap<String, ManagedNamespace>, CoreError> {
        let namespaces = self.namespaces();
        let labelled = ListParams::default().labels(PROJECT_LABEL);
        let found = within(REQUEST_TIMEOUT, namespaces.list(&labelled)).await?;
        let found = found.items.iter();
        let found = found
            .map(|namespace| (namespace.name_any(), namespace))
            .collect::<HashMap<_, _>>();
        let mut managed = HashMap::new();
        for project in projects {
            let namespace = found.get(project.id.as_str());
            if namespace.is_some_and(|namespace| is_owned(namespace, project.uid)) {
                managed.insert(project.id.to_string(), ManagedNamespace(project.id.clone()));
            } else {
                tracing::warn!(project = %project.id, "the namespace is gone or is not ours");
            }
        }
        Ok(managed)
    }
}

pub fn is_owned(namespace: &Namespace, uid: Uuid) -> bool {
    let label = namespace.labels().get(PROJECT_LABEL);
    label.is_some_and(|label| *label == uid.to_string())
        && namespace.metadata.deletion_timestamp.is_none()
}
