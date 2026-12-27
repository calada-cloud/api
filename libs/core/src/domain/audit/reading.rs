use std::{fmt, str::FromStr};

use jiff::Timestamp;
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use super::Change;

/// Every word that the contract allows, also the ones that this version never writes.
pub const OUTCOMES: [&str; 3] = ["allowed", "refused", "failed"];
pub const ACTIONS: [&str; 23] = [
    "service.create",
    "service.restore",
    "service.update",
    "service.delete",
    "service.recover",
    "access.grant",
    "access.revoke",
    "project.create",
    "project.delete",
    "project_role.set",
    "project_role.remove",
    "organization.create",
    "organization.update",
    "organization.delete",
    "organization_member.set",
    "organization_member.remove",
    "organization_quota.update",
    "team.create",
    "team.delete",
    "member.set",
    "member.remove",
    "quota.update",
    "rule.update",
];
pub const ERRORS: [&str; 15] = [
    "invalid_request",
    "unauthenticated",
    "forbidden",
    "not_found",
    "name_taken",
    "quota_exceeded",
    "maximum_exceeded",
    "storage_shrink",
    "backup_missing",
    "limit_below_usage",
    "capacity_exceeded",
    // Only in the entries written when a team had owners.
    "last_owner",
    "not_empty",
    "internal",
    "unavailable",
];

/// The values of one field add up, the fields narrow down. An empty field lets everything pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    pub words: Vec<String>,
    pub outcomes: Vec<&'static str>,
    pub errors: Vec<&'static str>,
    pub actions: Vec<&'static str>,
    pub organizations: Vec<String>,
    pub projects: Vec<String>,
    pub teams: Vec<String>,
    pub actors: Vec<String>,
    pub resources: Vec<String>,
}

/// The place of an entry in the log. What comes later in time is not after it in the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cursor {
    pub at: Timestamp,
    pub id: Uuid,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("Use the `nextCursor` of the previous page.")]
pub struct InvalidCursor;

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:x}-{}", self.at.as_microsecond(), self.id.simple())
    }
}

impl FromStr for Cursor {
    type Err = InvalidCursor;

    fn from_str(cursor: &str) -> Result<Self, Self::Err> {
        let (at, id) = cursor.split_once('-').ok_or(InvalidCursor)?;
        let at = u64::from_str_radix(at, 16).map_err(|_| InvalidCursor)?;
        let at = i64::try_from(at).map_err(|_| InvalidCursor)?;
        Ok(Self {
            at: Timestamp::from_microsecond(at).map_err(|_| InvalidCursor)?,
            id: Uuid::try_parse(id).map_err(|_| InvalidCursor)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSearch {
    pub filter: AuditFilter,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub cursor: Option<Cursor>,
    pub limit: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditCount {
    pub filter: AuditFilter,
    pub from: Timestamp,
    pub to: Option<Timestamp>,
    pub parts: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// An entry as it was written: what it names may have another name now, or be gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRecord {
    pub id: Uuid,
    pub at: Timestamp,
    pub actor: Named,
    pub action: String,
    pub outcome: String,
    pub organization: Option<Named>,
    pub team: Option<Named>,
    pub project: Option<Named>,
    pub service: Option<ServiceRecord>,
    pub beneficiary: Option<BeneficiaryRecord>,
    pub member: Option<Named>,
    pub changes: Vec<Change>,
    pub error: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRecord {
    pub kind: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeneficiaryRecord {
    pub kind: String,
    pub who: Named,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditPage {
    pub entries: Vec<AuditRecord>,
    pub next: Option<Cursor>,
}

impl AuditPage {
    /// From one more entry than the page holds, which tells whether there is a next page.
    pub fn cut(mut entries: Vec<AuditRecord>, limit: u16) -> Self {
        let limit = usize::from(limit);
        let more = entries.len() > limit;
        entries.truncate(limit);
        let last = entries.last().filter(|_| more);
        let next = last.map(|last| Cursor {
            at: last.at,
            id: last.id,
        });
        Self { entries, next }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutcomeCount {
    pub allowed: i64,
    pub refused: i64,
    pub failed: i64,
}

impl OutcomeCount {
    pub fn add(&mut self, outcome: &str, count: i64) {
        match outcome {
            "allowed" => self.allowed += count,
            "refused" => self.refused += count,
            _ => self.failed += count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacetValue {
    pub value: String,
    /// `None` when the value is a fixed word
    pub name: Option<String>,
    pub count: i64,
}

/// How many entries each value of a filter would keep, with the other filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facets {
    pub outcome: OutcomeCount,
    pub error: Vec<FacetValue>,
    pub action: Vec<FacetValue>,
    pub organization: Vec<FacetValue>,
    pub project: Vec<FacetValue>,
    pub team: Vec<FacetValue>,
    pub actor: Vec<FacetValue>,
    pub resource: Vec<FacetValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditSummary {
    pub from: Timestamp,
    pub to: Timestamp,
    /// The period in equal parts, oldest first
    pub timeline: Vec<OutcomeCount>,
    pub facets: Facets,
}

impl AuditSummary {
    pub fn total(&self) -> OutcomeCount {
        let mut total = OutcomeCount::default();
        for part in &self.timeline {
            total.allowed += part.allowed;
            total.refused += part.refused;
            total.failed += part.failed;
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_is_read_back_and_nothing_else_is() {
        let cursor = Cursor {
            at: "2026-12-25T08:48:03.120456Z".parse().unwrap(),
            id: Uuid::now_v7(),
        };
        assert_eq!(cursor.to_string().parse(), Ok(cursor));
        let id = Uuid::nil().simple();
        for malformed in [
            "",
            "MDFqZng5ZDJrNw",
            "1f-2",
            &format!("-1-{id}"),
            &format!("ffffffffffffffff-{id}"),
            &format!("7fffffffffffffff-{id}"),
        ] {
            assert_eq!(
                malformed.parse::<Cursor>(),
                Err(InvalidCursor),
                "{malformed}"
            );
        }
    }
}
