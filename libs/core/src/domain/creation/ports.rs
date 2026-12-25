use calada_common::CoreError;
use uuid::Uuid;

use super::PendingCreation;

pub trait CreationRepository: Send {
    /// `false` when the same name is already being created.
    fn insert(
        &mut self,
        creation: &PendingCreation,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// `false` when it was already removed.
    fn remove(&mut self, id: Uuid) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Those old enough for Kubernetes to have given up on them.
    fn abandoned(&mut self)
    -> impl Future<Output = Result<Vec<PendingCreation>, CoreError>> + Send;
}
