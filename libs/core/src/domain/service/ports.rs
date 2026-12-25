use calada_common::CoreError;
use uuid::Uuid;

use super::{CreateDatabase, CreationMark, Database};
use crate::domain::{creation::CreationOutcome, identifier::Identifier, project::Project};

/// The platform is the only source of truth about services: nothing here is stored in the database.
pub trait Databases: Send + Sync {
    /// An error when the platform does not answer, and never an incomplete list.
    fn list(
        &self,
        projects: &[Project],
    ) -> impl Future<Output = Result<Vec<Database>, CoreError>> + Send;

    fn find(
        &self,
        project: &Project,
        name: &Identifier,
    ) -> impl Future<Output = Result<Option<Database>, CoreError>> + Send;

    fn create(
        &self,
        project: &Project,
        database: &CreateDatabase,
        mark: &CreationMark,
    ) -> impl Future<Output = CreationOutcome<Database>> + Send;

    fn outcome(
        &self,
        project: &Project,
        name: &Identifier,
        creation: Uuid,
    ) -> impl Future<Output = Result<CreationOutcome<Database>, CoreError>> + Send;
}
