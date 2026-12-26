pub mod file;
pub mod ports;

use super::{
    identifier::Identifier,
    organization::OrganizationRole,
    person::Person,
    resources::{ResourceKind, Resources},
    team::{Organization, Role, Team},
};

/// Who works together, with which quota. An import adds and updates: it never removes anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    pub organizations: Vec<DirectoryOrganization>,
    pub teams: Vec<DirectoryTeam>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryOrganization {
    pub organization: Organization,
    pub members: Vec<(Person, OrganizationRole)>,
    pub quota: Option<Resources>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryTeam {
    pub team: Team,
    pub members: Vec<(Person, Role)>,
    pub projects: Vec<DirectoryProject>,
}

/// What a project that already exists receives. An import does not create a project: this needs
/// Kubernetes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryProject {
    pub id: Identifier,
    pub quota: Resources,
    pub database_maximum: Option<(ResourceKind, i64)>,
}
