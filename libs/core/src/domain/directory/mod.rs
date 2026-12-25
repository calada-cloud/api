pub mod file;
pub mod ports;

use super::{
    identifier::Identifier,
    person::Person,
    resources::{ResourceKind, Resources},
    team::{Role, Team},
};

/// Who works together, with which quota. Every team of the file is replaced as a whole.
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: usize,
    pub not_in_the_file: Vec<Identifier>,
}
