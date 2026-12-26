use calada_common::CoreError;
use jiff::Timestamp;
use uuid::Uuid;

use super::{
    AuditEntry,
    reading::{AuditFilter, AuditRecord, AuditSummary, Cursor},
};
use crate::domain::identifier::Identifier;

#[derive(Debug, Clone, Copy)]
pub enum AuditScope<'a> {
    Everything,
    Organization(&'a Identifier),
    Project(&'a Identifier),
}

impl<'a> AuditScope<'a> {
    pub fn organization(self) -> Option<&'a Identifier> {
        match self {
            Self::Organization(organization) => Some(organization),
            Self::Everything | Self::Project(_) => None,
        }
    }

    pub fn project(self) -> Option<&'a Identifier> {
        match self {
            Self::Project(project) => Some(project),
            Self::Everything | Self::Organization(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Selection<'a> {
    pub filter: &'a AuditFilter,
    pub scope: AuditScope<'a>,
    pub from: Timestamp,
    /// Only what is older than this place
    pub before: Cursor,
    pub most: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct Period {
    pub from: Timestamp,
    /// After `from`
    pub to: Timestamp,
    pub parts: u16,
}

pub trait AuditRepository: Send {
    fn append(
        &mut self,
        entry: &AuditEntry<'_>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn erase_expired(&mut self) -> impl Future<Output = Result<u64, CoreError>> + Send;

    /// The clock that dates the entries.
    fn now(&mut self) -> impl Future<Output = Result<Timestamp, CoreError>> + Send;

    /// The most recent first.
    fn list(
        &mut self,
        selection: Selection<'_>,
    ) -> impl Future<Output = Result<Vec<AuditRecord>, CoreError>> + Send;

    fn find(
        &mut self,
        entry: Uuid,
    ) -> impl Future<Output = Result<Option<AuditRecord>, CoreError>> + Send;

    fn summarize(
        &mut self,
        scope: AuditScope<'_>,
        filter: &AuditFilter,
        period: Period,
    ) -> impl Future<Output = Result<AuditSummary, CoreError>> + Send;
}
