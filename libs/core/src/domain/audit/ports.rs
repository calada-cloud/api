use calada_common::CoreError;

use super::AuditEntry;

pub trait AuditRepository: Send {
    fn append(
        &mut self,
        entry: &AuditEntry<'_>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn erase_expired(&mut self) -> impl Future<Output = Result<u64, CoreError>> + Send;
}
