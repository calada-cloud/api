use std::fmt;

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
