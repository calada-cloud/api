use calada_common::CoreError;
use calada_macros::transactional;
use jiff::Timestamp;
use uuid::Uuid;

use super::CaladaUseCase;
use crate::domain::{
    audit::{
        ports::{AuditRepository, Period, Selection},
        reading::{
            AuditCount, AuditFilter, AuditPage, AuditRecord, AuditSearch, AuditSummary, Cursor,
        },
    },
    identifier::Identifier,
    person::Caller,
};

impl CaladaUseCase {
    pub async fn list_audit_entries(
        &self,
        caller: &Caller,
        search: &AuditSearch,
    ) -> Result<AuditPage, CoreError> {
        only_for_infra(caller)?;
        self.audit_page(None, search).await
    }

    /// Only the changes that were made.
    pub async fn list_project_audit_entries(
        &self,
        caller: &Caller,
        project: &Identifier,
        cursor: Option<Cursor>,
        limit: u16,
    ) -> Result<AuditPage, CoreError> {
        let project = self.visible_project(caller, project).await?;
        let search = AuditSearch {
            filter: AuditFilter {
                outcomes: vec!["allowed"],
                ..AuditFilter::default()
            },
            from: None,
            to: None,
            cursor,
            limit,
        };
        self.audit_page(Some(&project.id), &search).await
    }

    pub async fn get_audit_entry(
        &self,
        caller: &Caller,
        entry: Uuid,
    ) -> Result<AuditRecord, CoreError> {
        only_for_infra(caller)?;
        self.audit_entry(entry).await?.ok_or(CoreError::NotFound)
    }

    #[transactional(audit)]
    pub async fn summarize_audit_log(
        &self,
        caller: &Caller,
        count: &AuditCount,
    ) -> Result<AuditSummary, CoreError> {
        only_for_infra(caller)?;
        let to = match count.to {
            Some(to) => to,
            None => audit_repository.now().await?,
        };
        if to <= count.from {
            return Err(CoreError::invalid("from", "Use a time before the end."));
        }
        let period = Period {
            from: count.from,
            to,
            parts: count.parts,
        };
        audit_repository.summarize(&count.filter, period).await
    }

    #[transactional(audit)]
    pub async fn erase_expired_audit_entries(&self) -> Result<u64, CoreError> {
        audit_repository.erase_expired().await
    }

    #[transactional(audit)]
    async fn audit_page(
        &self,
        project: Option<&Identifier>,
        search: &AuditSearch,
    ) -> Result<AuditPage, CoreError> {
        let end = Cursor {
            at: search.to.unwrap_or(Timestamp::MAX),
            id: Uuid::nil(),
        };
        let selection = Selection {
            filter: &search.filter,
            project,
            from: search.from.unwrap_or(Timestamp::UNIX_EPOCH),
            before: search.cursor.map_or(end, |cursor| cursor.min(end)),
            most: search.limit + 1,
        };
        let entries = audit_repository.list(selection).await?;
        Ok(AuditPage::cut(entries, search.limit))
    }

    #[transactional(audit)]
    async fn audit_entry(&self, entry: Uuid) -> Result<Option<AuditRecord>, CoreError> {
        audit_repository.find(entry).await
    }
}

fn only_for_infra(caller: &Caller) -> Result<(), CoreError> {
    caller.infra.then_some(()).ok_or(CoreError::Forbidden)
}
