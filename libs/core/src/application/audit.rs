use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::audit::ports::AuditRepository;

impl CaladaUseCase {
    #[transactional(audit)]
    pub async fn erase_expired_audit_entries(&self) -> Result<u64, CoreError> {
        audit_repository.erase_expired().await
    }
}
