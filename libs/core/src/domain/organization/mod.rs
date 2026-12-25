pub mod ports;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrganizationRole {
    Owner,
    Member,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("the role is owner or member, not {0:?}")]
pub struct InvalidOrganizationRole(String);

impl OrganizationRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
        }
    }
}

impl TryFrom<String> for OrganizationRole {
    type Error = InvalidOrganizationRole;

    fn try_from(role: String) -> Result<Self, Self::Error> {
        [Self::Owner, Self::Member]
            .into_iter()
            .find(|known| known.as_str() == role)
            .ok_or(InvalidOrganizationRole(role))
    }
}
