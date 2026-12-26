use calada_common::CoreError;
use calada_macros::transactional;
use jiff::Timestamp;
use uuid::Uuid;

use super::CaladaUseCase;
use crate::domain::{
    audit::{
        ports::{AuditRepository, AuditScope, Period, Selection},
        reading::{
            AuditCount, AuditFilter, AuditPage, AuditRecord, AuditSearch, AuditSummary, Cursor,
        },
    },
    identifier::Identifier,
    organization::{may_read_audit, ports::OrganizationRepository},
    person::Caller,
};

impl CaladaUseCase {
    pub async fn list_audit_entries(
        &self,
        caller: &Caller,
        search: &AuditSearch,
    ) -> Result<AuditPage, CoreError> {
        only_for_infra(caller)?;
        self.audit_page(AuditScope::Everything, search).await
    }

    pub async fn list_organization_audit_entries(
        &self,
        caller: &Caller,
        organization: &Identifier,
        search: &AuditSearch,
    ) -> Result<AuditPage, CoreError> {
        self.readable_organization_audit(caller, organization)
            .await?;
        self.audit_page(AuditScope::Organization(organization), search)
            .await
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
        self.audit_page(AuditScope::Project(&project.id), &search)
            .await
    }

    pub async fn get_audit_entry(
        &self,
        caller: &Caller,
        entry: Uuid,
    ) -> Result<AuditRecord, CoreError> {
        let record = self.audit_entry(entry).await?.ok_or(CoreError::NotFound)?;
        if !caller.infra {
            let organization = record.organization.as_ref();
            let organization = organization.ok_or(CoreError::NotFound)?.id.clone();
            let organization = Identifier::try_from(organization)
                .map_err(|error| CoreError::Internal(error.to_string()))?;
            self.readable_organization_audit(caller, &organization)
                .await?;
        }
        Ok(record)
    }

    pub async fn summarize_audit_log(
        &self,
        caller: &Caller,
        count: &AuditCount,
    ) -> Result<AuditSummary, CoreError> {
        only_for_infra(caller)?;
        self.audit_summary(AuditScope::Everything, count).await
    }

    pub async fn summarize_organization_audit_log(
        &self,
        caller: &Caller,
        organization: &Identifier,
        count: &AuditCount,
    ) -> Result<AuditSummary, CoreError> {
        self.readable_organization_audit(caller, organization)
            .await?;
        self.audit_summary(AuditScope::Organization(organization), count)
            .await
    }

    #[transactional(audit)]
    pub async fn erase_expired_audit_entries(&self) -> Result<u64, CoreError> {
        audit_repository.erase_expired().await
    }

    #[transactional(audit)]
    async fn audit_page(
        &self,
        scope: AuditScope<'_>,
        search: &AuditSearch,
    ) -> Result<AuditPage, CoreError> {
        let end = Cursor {
            at: search.to.unwrap_or(Timestamp::MAX),
            id: Uuid::nil(),
        };
        let selection = Selection {
            filter: &search.filter,
            scope,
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

    #[transactional(audit)]
    async fn audit_summary(
        &self,
        scope: AuditScope<'_>,
        count: &AuditCount,
    ) -> Result<AuditSummary, CoreError> {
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
        audit_repository
            .summarize(scope, &count.filter, period)
            .await
    }

    #[transactional(organization)]
    async fn readable_organization_audit(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<(), CoreError> {
        let found = organization_repository
            .find(organization, &caller.person.id)
            .await?;
        let (_, role) = found.ok_or(CoreError::NotFound)?;
        may_read_audit(caller, role).into_result()
    }
}

fn only_for_infra(caller: &Caller) -> Result<(), CoreError> {
    caller.infra.then_some(()).ok_or(CoreError::Forbidden)
}
