pub mod file;
pub mod ports;

use super::{
    person::Person,
    resources::{ResourceKind, Resources},
    team::{Role, Team},
};

/// Who works together, with which quota. An import adds and updates: it never removes anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    pub teams: Vec<DirectoryTeam>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryTeam {
    pub team: Team,
    pub members: Vec<(Person, Role)>,
    pub quota: Resources,
    pub database_maximum: Option<(ResourceKind, i64)>,
}
