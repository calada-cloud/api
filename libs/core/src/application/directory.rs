use calada_common::CoreError;
use calada_macros::transactional;
use sqlx::PgPool;

use crate::domain::directory::{Directory, ImportReport, ports::DirectoryRepository};

/// Apart from [`super::CaladaUseCase`]: an import needs neither Kubernetes nor FerrisKey.
pub struct ImportUseCase {
    pool: PgPool,
}

impl ImportUseCase {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    #[transactional(directory)]
    pub async fn import(&self, directory: &Directory) -> Result<ImportReport, CoreError> {
        for team in &directory.teams {
            directory_repository.replace(team).await?;
        }
        let teams = &directory.teams;
        let ids = teams.iter().map(|entry| entry.team.id.clone());
        let ids = ids.collect::<Vec<_>>();
        Ok(ImportReport {
            imported: ids.len(),
            not_in_the_file: directory_repository.teams_other_than(&ids).await?,
        })
    }
}
