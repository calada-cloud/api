mod databases;
mod deleted_services;
mod error;
mod machines;
mod namespaces;
mod postgres;
mod project_spaces;

use std::time::Duration;

use calada_common::CoreError;
use kube::{
    Client, Config,
    config::{KubeConfigOptions, Kubeconfig},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct KubernetesPlatform {
    client: Client,
}

impl KubernetesPlatform {
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Without a context, the API must be running in the cluster: the current context of a
    /// workstation is never used, as it may be any cluster.
    pub async fn connect(context: Option<String>) -> Result<Self, CoreError> {
        let internal = |error: &dyn std::error::Error| {
            CoreError::Internal(format!("kubernetes configuration: {error}"))
        };
        let mut config = match context {
            None => Config::incluster().map_err(|error| internal(&error))?,
            Some(context) => {
                let file = Kubeconfig::read().map_err(|error| internal(&error))?;
                let options = KubeConfigOptions {
                    context: Some(context),
                    ..KubeConfigOptions::default()
                };
                Config::from_custom_kubeconfig(file, &options)
                    .await
                    .map_err(|error| internal(&error))?
            }
        };
        config.connect_timeout = Some(REQUEST_TIMEOUT / 3);
        config.read_timeout = Some(REQUEST_TIMEOUT);
        config.reset_reader_on_write = true;
        // A creation sent twice would find its own name taken.
        config.default_retry = false;
        tracing::info!(cluster = %config.cluster_url, "using kubernetes");
        Client::try_from(config)
            .map(Self::new)
            .map_err(|error| internal(&error))
    }
}
