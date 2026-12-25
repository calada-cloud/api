use calada_common::CoreError;

use super::Machine;

pub trait Machines: Send + Sync {
    /// Sorted by name.
    fn machines(&self) -> impl Future<Output = Result<Vec<Machine>, CoreError>> + Send;
}
