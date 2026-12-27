use calada_core::domain::audit::{
    Change,
    reading::{AuditPage, AuditRecord, AuditSummary, FacetValue, Facets, Named, OutcomeCount},
};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = AuditPage)]
pub struct AuditPageResponse {
    items: Vec<AuditEntryResponse>,
    /// `null` on the last page
    #[schema(required)]
    next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = AuditEntry)]
pub struct AuditEntryResponse {
    id: String,
    #[schema(format = DateTime)]
    at: String,
    actor: NamedResponse,
    action: String,
    outcome: String,
    #[schema(required)]
    organization: Option<NamedResponse>,
    /// Set when the change is about a team, or about its role on a project
    #[schema(required)]
    team: Option<NamedResponse>,
    /// `null` when the change is about a team or an organization
    #[schema(required)]
    project: Option<NamedResponse>,
    /// `null` when the change is about a project or a team
    #[schema(required)]
    service: Option<ServiceRefResponse>,
    /// Set when an access is given or removed
    #[schema(required)]
    beneficiary: Option<BeneficiaryResponse>,
    /// Set when a person joins or leaves a team or an organization, or when their role changes
    #[schema(required)]
    member: Option<NamedResponse>,
    changes: Vec<ChangeResponse>,
    /// Why the change was refused or failed
    #[schema(value_type = Option<Object>, required)]
    error: Option<Value>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Named)]
pub struct NamedResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ServiceRef)]
pub struct ServiceRefResponse {
    kind: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = AuditBeneficiary)]
pub struct BeneficiaryResponse {
    kind: String,
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Change)]
pub struct ChangeResponse {
    /// JSON Pointer to the field of the request
    path: String,
    #[schema(value_type = Value, required)]
    before: Value,
    #[schema(value_type = Value, required)]
    after: Value,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = AuditSummary)]
pub struct AuditSummaryResponse {
    #[schema(format = DateTime)]
    from: String,
    #[schema(format = DateTime)]
    to: String,
    total: OutcomeCountResponse,
    /// The period cut in equal parts, oldest first
    timeline: Vec<OutcomeCountResponse>,
    facets: FacetsResponse,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OutcomeCount)]
pub struct OutcomeCountResponse {
    allowed: i64,
    refused: i64,
    failed: i64,
}

/// How many entries each value of a filter would keep. A filter does not change its own counts.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Facets)]
pub struct FacetsResponse {
    outcome: Vec<FacetValueResponse>,
    error: Vec<FacetValueResponse>,
    action: Vec<FacetValueResponse>,
    organization: Vec<FacetValueResponse>,
    project: Vec<FacetValueResponse>,
    team: Vec<FacetValueResponse>,
    actor: Vec<FacetValueResponse>,
    resource: Vec<FacetValueResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = FacetValue)]
pub struct FacetValueResponse {
    /// The value to send in the filter
    value: String,
    /// `null` when the value is a fixed word
    #[schema(required)]
    name: Option<String>,
    count: i64,
}

impl From<AuditPage> for AuditPageResponse {
    fn from(page: AuditPage) -> Self {
        Self {
            items: page.entries.into_iter().map(Into::into).collect(),
            next_cursor: page.next.map(|next| next.to_string()),
        }
    }
}

impl From<AuditRecord> for AuditEntryResponse {
    fn from(entry: AuditRecord) -> Self {
        Self {
            id: entry.id.to_string(),
            at: format!("{:.3}", entry.at),
            actor: entry.actor.into(),
            action: entry.action,
            outcome: entry.outcome,
            organization: entry.organization.map(Into::into),
            team: entry.team.map(Into::into),
            project: entry.project.map(Into::into),
            service: entry.service.map(|service| ServiceRefResponse {
                kind: service.kind,
                name: service.name,
            }),
            beneficiary: entry.beneficiary.map(|beneficiary| BeneficiaryResponse {
                kind: beneficiary.kind,
                id: beneficiary.who.id,
                name: beneficiary.who.name,
            }),
            member: entry.member.map(Into::into),
            changes: entry.changes.into_iter().map(Into::into).collect(),
            error: entry.error,
        }
    }
}

impl From<Named> for NamedResponse {
    fn from(Named { id, name }: Named) -> Self {
        Self { id, name }
    }
}

impl From<Change> for ChangeResponse {
    fn from(change: Change) -> Self {
        Self {
            path: change.path,
            before: change.before,
            after: change.after,
        }
    }
}

impl From<AuditSummary> for AuditSummaryResponse {
    fn from(summary: AuditSummary) -> Self {
        Self {
            from: summary.from.to_string(),
            to: summary.to.to_string(),
            total: summary.total().into(),
            timeline: summary.timeline.into_iter().map(Into::into).collect(),
            facets: summary.facets.into(),
        }
    }
}

impl From<OutcomeCount> for OutcomeCountResponse {
    fn from(count: OutcomeCount) -> Self {
        Self {
            allowed: count.allowed,
            refused: count.refused,
            failed: count.failed,
        }
    }
}

impl From<Facets> for FacetsResponse {
    fn from(facets: Facets) -> Self {
        let values = |values: Vec<FacetValue>| values.into_iter().map(Into::into).collect();
        let outcomes = facets.outcome;
        let outcome = [
            ("allowed", outcomes.allowed),
            ("refused", outcomes.refused),
            ("failed", outcomes.failed),
        ];
        Self {
            outcome: outcome
                .map(|(value, count)| FacetValueResponse {
                    value: value.to_owned(),
                    name: None,
                    count,
                })
                .into(),
            error: values(facets.error),
            action: values(facets.action),
            organization: values(facets.organization),
            project: values(facets.project),
            team: values(facets.team),
            actor: values(facets.actor),
            resource: values(facets.resource),
        }
    }
}

impl From<FacetValue> for FacetValueResponse {
    fn from(FacetValue { value, name, count }: FacetValue) -> Self {
        Self { value, name, count }
    }
}
