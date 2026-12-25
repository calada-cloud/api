use std::{collections::HashMap, sync::Arc};

use calada_common::CoreError;
use sqlx::PgPool;
use tokio::sync::RwLock;

use crate::{
    domain::person::{Caller, InfraTeam, Person, PersonId},
    infrastructure::postgres,
};

#[derive(Clone)]
pub struct CaladaUseCase {
    pool: PgPool,
    infra: Arc<InfraTeam>,
    /// The names already written, so that a request does not cost a write.
    signed_in: Arc<RwLock<HashMap<PersonId, String>>>,
}

impl CaladaUseCase {
    pub fn new(pool: PgPool, infra: InfraTeam) -> Self {
        Self {
            pool,
            infra: Arc::new(infra),
            signed_in: Arc::default(),
        }
    }

    pub async fn readiness(&self) -> Result<(), CoreError> {
        postgres::ping(&self.pool).await
    }

    pub async fn sign_in(&self, person: Person) -> Result<Caller, CoreError> {
        let known = self.signed_in.read().await.get(&person.id) == Some(&person.name);
        if !known {
            postgres::save_person(&self.pool, &person).await?;
            let mut signed_in = self.signed_in.write().await;
            signed_in.insert(person.id.clone(), person.name.clone());
        }
        Ok(self.infra.identify(person))
    }
}
