use thiserror::Error;

pub const MOST_ACCESSES: usize = 100;
const ID_MAX_LENGTH: usize = 253;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeneficiaryKind {
    User,
    Group,
    Application,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessRole {
    Read,
    Write,
    Admin,
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum InvalidAccess {
    #[error("Use User, Group, Application or Agent.")]
    Kind,
    #[error("Use 1 to 253 characters.")]
    Id,
    #[error("Use read, write or admin.")]
    Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beneficiary {
    kind: BeneficiaryKind,
    id: String,
}

impl Beneficiary {
    pub fn new(kind: BeneficiaryKind, id: String) -> Result<Self, InvalidAccess> {
        let valid = (1..=ID_MAX_LENGTH).contains(&id.chars().count());
        valid.then_some(Self { kind, id }).ok_or(InvalidAccess::Id)
    }

    pub fn kind(&self) -> BeneficiaryKind {
        self.kind
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

impl BeneficiaryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Group => "Group",
            Self::Application => "Application",
            Self::Agent => "Agent",
        }
    }
}

impl TryFrom<&str> for BeneficiaryKind {
    type Error = InvalidAccess;

    fn try_from(kind: &str) -> Result<Self, Self::Error> {
        [Self::User, Self::Group, Self::Application, Self::Agent]
            .into_iter()
            .find(|known| known.as_str() == kind)
            .ok_or(InvalidAccess::Kind)
    }
}

impl AccessRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Admin => "admin",
        }
    }
}

impl TryFrom<&str> for AccessRole {
    type Error = InvalidAccess;

    fn try_from(role: &str) -> Result<Self, Self::Error> {
        [Self::Read, Self::Write, Self::Admin]
            .into_iter()
            .find(|known| known.as_str() == role)
            .ok_or(InvalidAccess::Role)
    }
}
