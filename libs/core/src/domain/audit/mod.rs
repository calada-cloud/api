pub mod ports;
pub mod reading;

use calada_common::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{
    creation::ProjectRef,
    person::Person,
    service::access::Beneficiary,
    team::{Organization, Team},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditAction {
    ProjectCreate,
    ProjectDelete,
    ProjectRoleSet,
    ProjectRoleRemove,
    ServiceCreate,
    ServiceUpdate,
    ServiceDelete,
    ServiceRestore,
    ServiceRecover,
    AccessGrant,
    AccessRevoke,
    QuotaUpdate,
    RuleUpdate,
    OrganizationQuotaUpdate,
    OrganizationCreate,
    OrganizationUpdate,
    OrganizationDelete,
    TeamCreate,
    TeamDelete,
    MemberSet,
    MemberRemove,
    OrganizationMemberSet,
    OrganizationMemberRemove,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectCreate => "project.create",
            Self::ProjectDelete => "project.delete",
            Self::ProjectRoleSet => "project_role.set",
            Self::ProjectRoleRemove => "project_role.remove",
            Self::ServiceCreate => "service.create",
            Self::ServiceUpdate => "service.update",
            Self::ServiceDelete => "service.delete",
            Self::ServiceRestore => "service.restore",
            Self::ServiceRecover => "service.recover",
            Self::AccessGrant => "access.grant",
            Self::AccessRevoke => "access.revoke",
            Self::QuotaUpdate => "quota.update",
            Self::RuleUpdate => "rule.update",
            Self::OrganizationQuotaUpdate => "organization_quota.update",
            Self::OrganizationCreate => "organization.create",
            Self::OrganizationUpdate => "organization.update",
            Self::OrganizationDelete => "organization.delete",
            Self::TeamCreate => "team.create",
            Self::TeamDelete => "team.delete",
            Self::MemberSet => "member.set",
            Self::MemberRemove => "member.remove",
            Self::OrganizationMemberSet => "organization_member.set",
            Self::OrganizationMemberRemove => "organization_member.remove",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    Allowed,
    Refused(CoreError),
    Failed(CoreError),
}

impl AuditOutcome {
    pub fn of<T>(result: &Result<T, CoreError>) -> Self {
        match result {
            Ok(_) => Self::Allowed,
            Err(error @ (CoreError::Unavailable(_) | CoreError::Internal(_))) => {
                Self::Failed(error.clone())
            }
            Err(error) => Self::Refused(error.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

impl Change {
    pub fn between(path: &str, before: Value, after: Value) -> Self {
        Self {
            path: path.to_owned(),
            before,
            after,
        }
    }

    pub fn set(path: &str, after: impl Into<Value>) -> Self {
        Self {
            path: path.to_owned(),
            before: Value::Null,
            after: after.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditedBeneficiary<'a> {
    pub beneficiary: &'a Beneficiary,
    /// The name to display
    pub name: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry<'a> {
    pub id: Uuid,
    pub actor: &'a Person,
    pub action: AuditAction,
    pub outcome: AuditOutcome,
    /// `None` when an organization could not be created
    pub organization: Option<&'a Organization>,
    /// Set when the change is about a team, or about its role on a project
    pub team: Option<&'a Team>,
    /// `None` when the change is about a team or an organization
    pub project: Option<&'a ProjectRef>,
    pub database: Option<&'a str>,
    pub beneficiary: Option<AuditedBeneficiary<'a>>,
    pub member: Option<&'a Person>,
    pub changes: &'a [Change],
}

#[derive(Debug, Clone, Copy)]
pub struct MembershipChange<'a> {
    pub actor: &'a Person,
    pub organization: &'a Organization,
    pub member: &'a Person,
}

impl<'a> MembershipChange<'a> {
    pub fn entry(
        self,
        action: AuditAction,
        team: Option<&'a Team>,
        outcome: AuditOutcome,
        changes: &'a [Change],
    ) -> AuditEntry<'a> {
        AuditEntry {
            id: Uuid::now_v7(),
            actor: self.actor,
            action,
            outcome,
            organization: Some(self.organization),
            team,
            project: None,
            database: None,
            beneficiary: None,
            member: Some(self.member),
            changes,
        }
    }
}
