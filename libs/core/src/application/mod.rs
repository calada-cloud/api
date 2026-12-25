mod audit;
mod directory;
mod project;

use std::sync::Arc;

use calada_common::CoreError;
use sqlx::PgPool;

use crate::{
    domain::person::{Caller, InfraTeam, Person},
    infrastructure::{kubernetes::KubernetesPlatform, postgres},
};
pub use directory::ImportUseCase;

#[derive(Clone)]
pub struct CaladaUseCase {
    pool: PgPool,
    platform: KubernetesPlatform,
    infra: Arc<InfraTeam>,
}

impl CaladaUseCase {
    pub fn new(pool: PgPool, platform: KubernetesPlatform, infra: InfraTeam) -> Self {
        Self {
            pool,
            platform,
            infra: Arc::new(infra),
        }
    }

    pub async fn readiness(&self) -> Result<(), CoreError> {
        postgres::ping(&self.pool).await
    }

    pub fn identify(&self, person: Person) -> Caller {
        self.infra.identify(person)
    }
}
