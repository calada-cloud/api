use calada_common::CoreError;
use sqlx::PgPool;

use crate::infrastructure::postgres;

#[derive(Clone)]
pub struct CaladaUseCase {
    pool: PgPool,
}

impl CaladaUseCase {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn readiness(&self) -> Result<(), CoreError> {
        postgres::ping(&self.pool).await
    }
}
