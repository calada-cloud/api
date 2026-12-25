use std::collections::HashMap;

use calada_common::CoreError;

use super::{
    Machine,
    history::{MemoryRecord, Midnight},
};
use crate::domain::{project::Project, resources::Resources};

pub trait Machines: Send + Sync {
    /// Sorted by name.
    fn machines(&self) -> impl Future<Output = Result<Vec<Machine>, CoreError>> + Send;

    /// What the services of these projects reserve on each machine, by name.
    fn reservations(
        &self,
        projects: &[Project],
    ) -> impl Future<Output = Result<HashMap<String, Resources>, CoreError>> + Send;
}

pub trait MemoryHistoryRepository: Send {
    /// Keeps the value that is already there for this midnight, and erases what is too old.
    fn record(
        &mut self,
        record: MemoryRecord,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Oldest first.
    fn since(
        &mut self,
        first: Midnight,
    ) -> impl Future<Output = Result<Vec<MemoryRecord>, CoreError>> + Send;
}
