use calada_common::CoreError;
use calada_macros::transactional;
use sqlx::PgPool;

use crate::domain::directory::{Directory, ports::DirectoryRepository};

/// Apart from [`super::CaladaUseCase`]: an import needs neither Kubernetes nor FerrisKey.
pub struct ImportUseCase {
    pool: PgPool,
}

impl ImportUseCase {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    #[transactional(directory)]
    pub async fn import(&self, directory: &Directory) -> Result<(), CoreError> {
        for team in &directory.teams {
            directory_repository.save(team).await?;
        }
        Ok(())
    }
}
