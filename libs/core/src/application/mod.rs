mod audit;
mod directory;
mod organization;
mod person;
mod platform;
mod project;
mod quota;
mod service;
mod team;

use std::{collections::HashMap, sync::Arc};

use calada_common::CoreError;
use sqlx::PgPool;
use tokio::sync::RwLock;

use crate::{
    domain::{
        person::{InfraTeam, PersonId},
        resources::Resources,
    },
    infrastructure::{kubernetes::KubernetesPlatform, postgres},
};
pub use directory::ImportUseCase;

#[derive(Clone)]
pub struct CaladaUseCase {
    pool: PgPool,
    platform: KubernetesPlatform,
    infra: Arc<InfraTeam>,
    /// What a new team starts with
    team_quota: Resources,
    /// The names already written, so that a request does not cost a write.
    signed_in: Arc<RwLock<HashMap<PersonId, String>>>,
}

impl CaladaUseCase {
    pub fn new(
        pool: PgPool,
        platform: KubernetesPlatform,
        infra: InfraTeam,
        team_quota: Resources,
    ) -> Self {
        Self {
            pool,
            platform,
            infra: Arc::new(infra),
            team_quota,
            signed_in: Arc::default(),
        }
    }

    pub async fn readiness(&self) -> Result<(), CoreError> {
        postgres::ping(&self.pool).await
    }
}
