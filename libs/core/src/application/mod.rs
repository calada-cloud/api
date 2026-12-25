use std::sync::Arc;

use calada_common::CoreError;
use sqlx::PgPool;

use crate::{
    domain::person::{Caller, InfraTeam, Person},
    infrastructure::postgres,
};

#[derive(Clone)]
pub struct CaladaUseCase {
    pool: PgPool,
    infra: Arc<InfraTeam>,
}

impl CaladaUseCase {
    pub fn new(pool: PgPool, infra: InfraTeam) -> Self {
        Self {
            pool,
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
