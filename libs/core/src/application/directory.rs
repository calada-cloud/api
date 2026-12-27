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
        for organization in &directory.organizations {
            directory_repository.save_organization(organization).await?;
        }
        for team in &directory.teams {
            directory_repository.save(team).await?;
        }
        for entry in &directory.organizations {
            for project in &entry.projects {
                directory_repository
                    .save_project(&entry.organization.id, project)
                    .await?;
            }
        }
        for organization in &directory.organizations {
            directory_repository
                .save_organization_limit(organization)
                .await?;
        }
        Ok(())
    }
}
