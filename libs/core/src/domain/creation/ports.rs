use std::collections::HashMap;

use calada_common::CoreError;
use uuid::Uuid;

use super::{PendingCreation, PendingDatabase};
use crate::domain::identifier::Identifier;

pub trait CreationRepository: Send {
    /// `false` when the same name is already being created.
    fn insert(
        &mut self,
        creation: &PendingCreation,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// `false` when it was already removed.
    fn remove(&mut self, id: Uuid) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Whether anything is being created in the team.
    fn is_creating_in(
        &mut self,
        team: &Identifier,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Whether a team is being created in the organization.
    fn is_founding_in(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// The databases of the project that are being created.
    fn databases_of(
        &mut self,
        project: &Identifier,
    ) -> impl Future<Output = Result<Vec<PendingDatabase>, CoreError>> + Send;

    /// Every database that is being created, by project.
    fn every_database(
        &mut self,
    ) -> impl Future<Output = Result<HashMap<Identifier, Vec<PendingDatabase>>, CoreError>> + Send;

    /// Those old enough for Kubernetes to have given up on them.
    fn abandoned(&mut self)
    -> impl Future<Output = Result<Vec<PendingCreation>, CoreError>> + Send;
}
