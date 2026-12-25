use axum::{
    body::Bytes,
    extract::{FromRequest, Request},
};
use calada_common::{CoreError, FieldProblem};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_path_to_error::{Path, Segment};

use crate::ApiError;

/// A JSON body, whatever its content type. A refusal names the field to correct.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(request, state)
            .await
            .map_err(|error| CoreError::invalid("", error.body_text()))?;
        parse(&bytes).map(Self).map_err(ApiError::from)
    }
}

/// For a field that can be left out, but not be `null`.
pub fn not_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    field: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(field).map(Some)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, CoreError> {
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let value = serde_path_to_error::deserialize(&mut json)
        .map_err(|error| CoreError::invalid(pointer(error.path()), error.inner().to_string()))?;
    json.end()
        .map_err(|error| CoreError::invalid("", error.to_string()))?;
    Ok(value)
}

fn pointer(path: &Path) -> String {
    path.iter()
        .filter_map(|segment| match segment {
            Segment::Seq { index } => Some(format!("/{index}")),
            Segment::Map { key } => Some(format!("/{}", key.replace('~', "~0").replace('/', "~1"))),
            Segment::Enum { .. } | Segment::Unknown => None,
        })
        .collect()
}

/// Collects every problem of a request, so that all of them are told at once.
#[derive(Default)]
pub struct Problems(Vec<FieldProblem>);

impl Problems {
    pub fn check<T, E: ToString>(&mut self, path: &str, field: Result<T, E>) -> Option<T> {
        field
            .map_err(|problem| {
                self.0.push(FieldProblem {
                    path: path.to_owned(),
                    problem: problem.to_string(),
                });
            })
            .ok()
    }
}

impl Problems {
    pub fn into_result(self) -> Result<(), CoreError> {
        if self.0.is_empty() {
            return Ok(());
        }
        Err(self.into())
    }
}

impl From<Problems> for CoreError {
    fn from(problems: Problems) -> Self {
        Self::InvalidRequest(problems.0)
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        #[allow(dead_code)]
        size: Size,
    }

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Size {
        #[allow(dead_code)]
        cpu: String,
    }

    #[test]
    fn a_problem_names_its_field() {
        for (body, path, problem) in [
            (r#"{"size": {"cpu": 2}}"#, "/size/cpu", "invalid type"),
            (r#"{"size": {}}"#, "/size", "missing field `cpu`"),
            (
                r#"{"size": {"cpu": "2", "gpu": "1"}}"#,
                "/size/gpu",
                "unknown field `gpu`",
            ),
            (r#"{"a/b": 1}"#, "/a~1b", "unknown field"),
            ("", "", "EOF"),
            (r#"{"size": {"cpu": "2"}} {}"#, "", "trailing characters"),
        ] {
            let Err(CoreError::InvalidRequest(fields)) = parse::<Request>(body.as_bytes()) else {
                panic!("{body} was accepted");
            };
            assert_eq!(fields[0].path, path, "{body}");
            assert!(fields[0].problem.contains(problem), "{fields:?}");
        }
    }
}
