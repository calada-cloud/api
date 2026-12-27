use std::fmt::Display;

use axum::{
    extract::{FromRequestParts, Query},
    http::request::Parts,
};
use calada_common::CoreError;
use calada_core::domain::audit::reading::{ACTIONS, AuditFilter, ERRORS, OUTCOMES};
use calada_handlers::{ApiError, body::Problems};
use jiff::Timestamp;

const SEARCH_MAX_LENGTH: usize = 200;

/// The query of a request. Every problem is told at once, with the name of the parameter.
pub struct Parameters {
    left: Vec<(String, String)>,
    problems: Problems,
}

impl<S: Send + Sync> FromRequestParts<S> for Parameters {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let Query(left) = Query::try_from_uri(&parts.uri)
            .map_err(|error| CoreError::invalid("", error.body_text()))?;
        Ok(Self {
            left,
            problems: Problems::default(),
        })
    }
}

impl Parameters {
    pub fn many<T, E: Display>(
        &mut self,
        name: &str,
        parse: impl Fn(String) -> Result<T, E>,
    ) -> Vec<T> {
        let mut parsed = Vec::new();
        for (_, value) in self.left.extract_if(.., |(key, _)| key == name) {
            let value = match value.contains('\0') {
                true => Err("Remove the NUL character.".to_owned()),
                false => parse(value).map_err(|error| error.to_string()),
            };
            parsed.extend(self.problems.check(name, value));
        }
        parsed
    }

    pub fn one<T, E: Display>(
        &mut self,
        name: &str,
        parse: impl Fn(String) -> Result<T, E>,
    ) -> Option<T> {
        let mut parsed = self.many(name, parse);
        if parsed.len() > 1 {
            self.problems.check(name, Err::<(), _>("Use it only once."));
        }
        parsed.pop()
    }

    pub fn number(&mut self, name: &str, most: u16, default: u16) -> u16 {
        let number = self.one(name, |value| {
            let number = value.parse().ok();
            number
                .filter(|number| (1..=most).contains(number))
                .ok_or_else(|| format!("Use a whole number from 1 to {most}."))
        });
        number.unwrap_or(default)
    }

    pub fn moment(&mut self, name: &str) -> Option<Timestamp> {
        self.one(name, moment)
    }

    pub fn filter(&mut self) -> AuditFilter {
        let text = |value: String| Ok::<_, String>(value);
        AuditFilter {
            words: self.one("search", words).unwrap_or_default(),
            outcomes: self.many("outcome", |value| known(&OUTCOMES, &value)),
            errors: self.many("error", |value| known(&ERRORS, &value)),
            actions: self.many("action", |value| known(&ACTIONS, &value)),
            organizations: self.many("organization", text),
            projects: self.many("project", text),
            teams: self.many("team", text),
            actors: self.many("actor", text),
            resources: self.many("resource", text),
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.left.iter().any(|(key, _)| key == name)
    }

    pub fn missing(&mut self, name: &str) {
        self.problems.check(name, Err::<(), _>("Give a value."));
    }

    pub fn finish(mut self) -> Result<(), CoreError> {
        for (name, _) in &self.left {
            self.problems
                .check(name, Err::<(), _>("Unknown parameter."));
        }
        self.problems.into_result()
    }
}

fn known(words: &[&'static str], value: &str) -> Result<&'static str, String> {
    let found = words.iter().find(|word| **word == value);
    found
        .copied()
        .ok_or_else(|| format!("Use one of: {}.", words.join(", ")))
}

fn words(search: String) -> Result<Vec<String>, String> {
    if search.chars().count() > SEARCH_MAX_LENGTH {
        return Err(format!("Use {SEARCH_MAX_LENGTH} characters at most."));
    }
    Ok(search.split_whitespace().map(str::to_owned).collect())
}

fn moment(value: String) -> Result<Timestamp, &'static str> {
    let shape = value
        .bytes()
        .map(|byte| if byte.is_ascii_digit() { b'0' } else { byte })
        .collect::<Vec<_>>();
    let shape = shape
        .strip_prefix(b"0000-00-00T00:00:00")
        .and_then(|rest| rest.strip_suffix(b"Z"));
    let fraction = shape.is_some_and(|rest| match rest {
        [] => true,
        [b'.', digits @ ..] => !digits.is_empty() && digits.iter().all(|digit| *digit == b'0'),
        _ => false,
    });
    let time = value.parse().ok().filter(|_| fraction);
    time.ok_or("Use a UTC time such as 2026-12-24T09:00:00Z.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_written_as_in_the_contract() {
        for valid in ["2026-12-24T09:00:00Z", "2026-12-24T09:00:00.123456Z"] {
            assert!(moment(valid.to_owned()).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "yesterday",
            "2026-12-24",
            "2026-12-24T09:00Z",
            "2026-12-24T09:00:00",
            "2026-12-24T09:00:00.Z",
            "2026-12-24T09:00:00+01:00",
            "2026-12-24 09:00:00Z",
            "2026-02-30T09:00:00Z",
        ] {
            assert!(moment(invalid.to_owned()).is_err(), "{invalid}");
        }
    }
}
