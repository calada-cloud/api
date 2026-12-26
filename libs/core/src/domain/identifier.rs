use std::{collections::HashSet, fmt};

use thiserror::Error;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const IDENTIFIER_MAX_LENGTH: usize = 63;
const NAME_MAX_LENGTH: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identifier(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayName {
    name: String,
    identifier: Identifier,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("Use 1 to {IDENTIFIER_MAX_LENGTH} lowercase letters, digits or hyphens.")]
pub struct InvalidIdentifier;

#[derive(Debug, PartialEq, Eq, Error)]
pub enum InvalidName {
    #[error("Use 1 to {NAME_MAX_LENGTH} characters, without line breaks.")]
    Text,
    #[error("Use at least one letter from a to z or one digit.")]
    NoLetter,
    #[error("Use a shorter name: its identifier has more than {IDENTIFIER_MAX_LENGTH} characters.")]
    LongIdentifier,
}

impl Identifier {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn suffixed(&self, number: usize) -> Self {
        let suffix = format!("-{number}");
        let kept = self.0.len().min(IDENTIFIER_MAX_LENGTH - suffix.len());
        let base = self.0[..kept].trim_end_matches('-');
        Self(format!("{base}{suffix}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identified {
    Organization,
    Team,
    Project,
}

impl Identified {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::Team => "team",
            Self::Project => "project",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Identifiers {
    pub held: Vec<(Identifier, String)>,
    pub used: HashSet<Identifier>,
}

impl Identifiers {
    pub fn is_taken(
        &self,
        kind: Identified,
        name: &DisplayName,
        except: Option<&Identifier>,
    ) -> bool {
        let wanted = name.identifier();
        let mut held = self.held.iter();
        held.any(|(id, held)| {
            let same_identifier = kind != Identified::Organization && id == wanted;
            Some(id) != except && (same_identifier || slug_of(held) == wanted.as_str())
        })
    }

    pub fn first_unused(&self, name: &DisplayName) -> Identifier {
        let wanted = name.identifier();
        if !self.used.contains(wanted) {
            return wanted.clone();
        }
        let mut number = 2;
        loop {
            let candidate = wanted.suffixed(number);
            if !self.used.contains(&candidate) {
                return candidate;
            }
            number += 1;
        }
    }
}

impl TryFrom<String> for Identifier {
    type Error = InvalidIdentifier;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-');
        let valid = (1..=IDENTIFIER_MAX_LENGTH).contains(&value.len())
            && value.bytes().all(allowed)
            && !value.starts_with('-')
            && !value.ends_with('-');
        valid.then_some(Self(value)).ok_or(InvalidIdentifier)
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl DisplayName {
    pub fn as_str(&self) -> &str {
        &self.name
    }

    pub fn identifier(&self) -> &Identifier {
        &self.identifier
    }
}

impl TryFrom<String> for DisplayName {
    type Error = InvalidName;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let name = value.trim();
        let length = name.chars().count();
        if !(1..=NAME_MAX_LENGTH).contains(&length) || name.chars().any(char::is_control) {
            return Err(InvalidName::Text);
        }
        let slug = slug_of(name);
        if slug.is_empty() {
            return Err(InvalidName::NoLetter);
        }
        Ok(Self {
            identifier: Identifier::try_from(slug).map_err(|_| InvalidName::LongIdentifier)?,
            name: name.to_owned(),
        })
    }
}

fn slug_of(name: &str) -> String {
    let plain = name
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect::<String>()
        .to_lowercase();
    plain
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_the_same_identifier_as_in_the_console() {
        for (name, identifier) in [
            ("Boutique été", "boutique-ete"),
            ("  L'équipe Été, 2027 ", "l-equipe-ete-2027"),
            ("Produit web", "produit-web"),
            ("--A--", "a"),
            ("42", "42"),
        ] {
            let name = DisplayName::try_from(name.to_owned()).unwrap();
            assert_eq!(name.identifier().as_str(), identifier);
        }
    }

    #[test]
    fn a_name_without_a_usable_identifier_is_refused() {
        for (name, problem) in [
            (String::new(), InvalidName::Text),
            ("   ".into(), InvalidName::Text),
            ("a\nb".into(), InvalidName::Text),
            ("a\0b".into(), InvalidName::Text),
            ("a".repeat(101), InvalidName::Text),
            ("a".repeat(64), InvalidName::LongIdentifier),
            ("!!!".into(), InvalidName::NoLetter),
            ("日本".into(), InvalidName::NoLetter),
        ] {
            assert_eq!(DisplayName::try_from(name), Err(problem));
        }
    }

    fn name(name: &str) -> DisplayName {
        DisplayName::try_from(name.to_owned()).unwrap()
    }

    fn identifiers(held: &[(&str, &str)], used: &[&str]) -> Identifiers {
        let id = |id: &str| Identifier::try_from(id.to_owned()).unwrap();
        Identifiers {
            held: held
                .iter()
                .map(|(held, name)| (id(held), (*name).to_owned()))
                .collect(),
            used: used.iter().map(|used| id(used)).collect(),
        }
    }

    #[test]
    fn a_used_identifier_is_never_given_twice() {
        for (used, expected) in [
            (vec![], "atelier"),
            (vec!["atelier"], "atelier-2"),
            (vec!["atelier", "atelier-2", "atelier-3"], "atelier-4"),
        ] {
            let found = identifiers(&[], &used).first_unused(&name("Atelier"));
            assert_eq!(found.as_str(), expected);
        }
    }

    #[test]
    fn a_suffix_fits_in_an_identifier() {
        let long = format!("{}-b", "a".repeat(60));
        let found = identifiers(&[], &[&long]).first_unused(&name(&long));
        assert_eq!(found.as_str(), format!("{}-2", "a".repeat(60)));
        assert!(Identifier::try_from(found.to_string()).is_ok());
    }

    #[test]
    fn a_name_is_taken_by_what_still_has_it() {
        let organizations = identifiers(&[("atelier", "Exemple Labo")], &["atelier"]);
        let taken = |kind, wanted: &str| organizations.is_taken(kind, &name(wanted), None);
        assert!(taken(Identified::Organization, "EXEMPLE labo"));
        assert!(!taken(Identified::Organization, "Atelier"));
        assert!(taken(Identified::Team, "Atelier"));
        let own = Identifier::try_from("atelier".to_owned()).unwrap();
        let wanted = name("Exemple Labo");
        assert!(!organizations.is_taken(Identified::Organization, &wanted, Some(&own)));
    }

    #[test]
    fn an_identifier_is_a_valid_namespace_name() {
        for valid in ["a", "0", "a-b", &"a".repeat(63)] {
            assert!(Identifier::try_from(valid.to_owned()).is_ok(), "{valid}");
        }
        for invalid in ["", "-a", "a-", "A", "a.b", "a/b", "é", &"a".repeat(64)] {
            assert!(
                Identifier::try_from(invalid.to_owned()).is_err(),
                "{invalid}"
            );
        }
    }
}
