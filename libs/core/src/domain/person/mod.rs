pub mod ports;

use std::{collections::HashSet, fmt};

use thiserror::Error;

const ID_MAX_LENGTH: usize = 253;
const SEARCH_MAX_LENGTH: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PersonId(String);

#[derive(Debug, PartialEq, Eq, Error)]
#[error("a person id has 1 to {ID_MAX_LENGTH} characters")]
pub struct InvalidPersonId;

impl PersonId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PersonId {
    type Error = InvalidPersonId;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let blank = id.trim().is_empty();
        if blank || id.chars().count() > ID_MAX_LENGTH {
            return Err(InvalidPersonId);
        }
        Ok(Self(id))
    }
}

impl fmt::Display for PersonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeopleSearch(String);

#[derive(Debug, PartialEq, Eq, Error)]
#[error("Use at most {SEARCH_MAX_LENGTH} characters, without the NUL character.")]
pub struct InvalidPeopleSearch;

impl PeopleSearch {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PeopleSearch {
    type Error = InvalidPeopleSearch;

    fn try_from(search: String) -> Result<Self, Self::Error> {
        if search.contains('\0') || search.chars().count() > SEARCH_MAX_LENGTH {
            return Err(InvalidPeopleSearch);
        }
        Ok(Self(search))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub person: Person,
    pub infra: bool,
}

#[derive(Debug, Clone, Default)]
pub struct InfraTeam(HashSet<PersonId>);

impl InfraTeam {
    pub fn identify(&self, person: Person) -> Caller {
        Caller {
            infra: self.0.contains(&person.id),
            person,
        }
    }
}

impl FromIterator<PersonId> for InfraTeam {
    fn from_iter<T: IntoIterator<Item = PersonId>>(ids: T) -> Self {
        Self(ids.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str) -> Person {
        Person {
            id: PersonId::try_from(id.to_owned()).unwrap(),
            name: "Marc Lefort".into(),
        }
    }

    #[test]
    fn only_the_listed_people_are_in_the_infra_team() {
        let team = InfraTeam::from_iter([person("marc").id]);
        assert!(team.identify(person("marc")).infra);
        assert!(!team.identify(person("Marc")).infra);
        assert!(!InfraTeam::default().identify(person("marc")).infra);
    }

    #[test]
    fn a_person_id_is_never_blank_nor_longer_than_the_contract_allows() {
        assert!(PersonId::try_from("a".repeat(253)).is_ok());
        for id in [String::new(), "  ".into(), "a".repeat(254)] {
            assert_eq!(PersonId::try_from(id), Err(InvalidPersonId));
        }
    }
}
