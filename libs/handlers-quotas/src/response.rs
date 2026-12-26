use calada_core::domain::{
    quota::{OrganizationQuota, Rule, TeamQuota},
    resources::ResourceKind,
};
use calada_handlers::resources::ResourcesResponse;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Quota)]
pub struct QuotaResponse {
    team: QuotaTeamResponse,
    limit: ResourcesResponse,
    /// The sum of the consumers
    used: ResourcesResponse,
    consumers: Vec<ConsumerResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = TeamRef)]
pub struct QuotaTeamResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Consumer)]
pub struct ConsumerResponse {
    project: String,
    kind: &'static str,
    name: String,
    deleted: bool,
    /// All copies included
    resources: ResourcesResponse,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Rule)]
pub struct RuleResponse {
    kind: &'static str,
    mode: &'static str,
    /// The most one service can use, all copies included. Ignored when the mode is `free`
    maximum: MaximumResponse,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = OneResource)]
pub enum MaximumResponse {
    Cpu(String),
    Memory(String),
    Storage(String),
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OrganizationQuota)]
pub struct OrganizationQuotaResponse {
    organization: QuotaOrganizationResponse,
    limit: ResourcesResponse,
    given: ResourcesResponse,
    teams: Vec<TeamShareResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OrganizationRef)]
pub struct QuotaOrganizationResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = TeamShare)]
pub struct TeamShareResponse {
    team: QuotaTeamResponse,
    limit: ResourcesResponse,
    used: ResourcesResponse,
    services: usize,
}

impl From<OrganizationQuota> for OrganizationQuotaResponse {
    fn from(quota: OrganizationQuota) -> Self {
        Self {
            given: quota.given().into(),
            limit: quota.limit.into(),
            organization: QuotaOrganizationResponse {
                id: quota.organization.id.to_string(),
                name: quota.organization.name,
            },
            teams: quota.teams.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<TeamQuota> for TeamShareResponse {
    fn from(quota: TeamQuota) -> Self {
        Self {
            used: quota.usage.total().into(),
            services: quota.usage.existing(),
            limit: quota.limit.into(),
            team: QuotaTeamResponse {
                id: quota.team.id.to_string(),
                name: quota.team.name,
            },
        }
    }
}

impl From<TeamQuota> for QuotaResponse {
    fn from(quota: TeamQuota) -> Self {
        let consumers = quota.usage.consumers().into_iter();
        Self {
            consumers: consumers
                .map(|consumer| ConsumerResponse {
                    project: consumer.project.to_string(),
                    kind: "database",
                    name: consumer.name.to_owned(),
                    deleted: consumer.deleted,
                    resources: consumer.total.into(),
                })
                .collect(),
            used: quota.usage.total().into(),
            limit: quota.limit.into(),
            team: QuotaTeamResponse {
                id: quota.team.id.to_string(),
                name: quota.team.name,
            },
        }
    }
}

impl From<Rule> for RuleResponse {
    fn from(rule: Rule) -> Self {
        let (kind, amount) = rule.maximum;
        let amount = kind.format(amount);
        Self {
            kind: "database",
            mode: rule.mode.as_str(),
            maximum: match kind {
                ResourceKind::Cpu => MaximumResponse::Cpu(amount),
                ResourceKind::Memory => MaximumResponse::Memory(amount),
                ResourceKind::Storage => MaximumResponse::Storage(amount),
            },
        }
    }
}
