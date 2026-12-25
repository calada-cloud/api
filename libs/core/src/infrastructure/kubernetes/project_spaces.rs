use std::collections::BTreeMap;

use calada_common::CoreError;
use k8s_openapi::api::core::v1::Namespace;
use kube::api::{ObjectMeta, PostParams};
use uuid::Uuid;

use super::{
    KubernetesPlatform, REQUEST_TIMEOUT,
    error::{CreationFailure, within},
    namespaces::{PROJECT_LABEL, is_owned},
};
use crate::domain::{
    creation::CreationOutcome, identifier::Identifier, project::ports::ProjectSpaces,
};

impl ProjectSpaces for KubernetesPlatform {
    async fn create(&self, project: &Identifier, uid: Uuid) -> CreationOutcome {
        let namespace = Namespace {
            metadata: ObjectMeta {
                name: Some(project.to_string()),
                labels: Some(BTreeMap::from([(
                    PROJECT_LABEL.to_owned(),
                    uid.to_string(),
                )])),
                ..ObjectMeta::default()
            },
            ..Namespace::default()
        };
        let namespaces = self.namespaces();
        let params = PostParams::default();
        let creation = within(REQUEST_TIMEOUT, namespaces.create(&params, &namespace)).await;
        match creation.map_err(CreationFailure::from) {
            Ok(_) => CreationOutcome::Created(()),
            Err(CreationFailure::Other(outcome)) => outcome,
            Err(CreationFailure::AlreadyExists) => match self.namespace(project).await {
                Ok(Some(namespace)) if is_owned(&namespace, uid) => CreationOutcome::Created(()),
                Ok(_) => CreationOutcome::Taken,
                Err(error) => CreationOutcome::Unknown(CoreError::from(error).to_string()),
            },
        }
    }

    async fn outcome(&self, project: &Identifier, uid: Uuid) -> Result<CreationOutcome, CoreError> {
        Ok(match self.namespace(project).await? {
            Some(namespace) if is_owned(&namespace, uid) => CreationOutcome::Created(()),
            Some(_) => CreationOutcome::Taken,
            None => {
                let cause = format!("kubernetes never created the namespace {project}");
                CreationOutcome::NotCreated(CoreError::Unavailable(cause))
            }
        })
    }
}
