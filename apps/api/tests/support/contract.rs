use std::sync::LazyLock;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

static CONTRACT: LazyLock<Value> = LazyLock::new(|| {
    serde_yaml_ng::from_str(include_str!("../../../../contract/calada.yaml")).unwrap()
});

/// Fails when an answer is not one that the contract announces for this operation.
pub fn check(method: &Method, path: &str, status: StatusCode, body: &Value) {
    let operation = &operation_path(path)[method.as_str().to_lowercase()];
    let responses = operation["responses"]
        .as_object()
        .unwrap_or_else(|| panic!("{method} {path} is not in the contract"));
    let response = responses
        .get(status.as_str())
        .or_else(|| {
            responses
                .get("default")
                .filter(|_| status.is_server_error())
        })
        .unwrap_or_else(|| panic!("{method} {path} never answers {status}"));
    let schema = resolve(response)["content"]["application/json"]["schema"].clone();
    if schema.is_null() {
        assert_eq!(*body, Value::Null, "{method} {path} {status} has no body");
        return;
    }
    let schema = json!({"components": CONTRACT["components"], "allOf": [schema]});
    let validator = jsonschema::draft202012::new(&schema).unwrap();
    let problems = validator
        .iter_errors(body)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect::<Vec<_>>();
    assert!(
        problems.is_empty(),
        "{method} {path} {status}: {problems:#?}\n{body:#}"
    );
}

fn operation_path(path: &str) -> &'static Value {
    let path = path.split('?').next().unwrap();
    let matches = |template: &str| {
        let (template, path) = (template.split('/'), path.split('/'));
        template.clone().count() == path.clone().count()
            && template
                .zip(path)
                .all(|(expected, found)| expected.starts_with('{') || expected == found)
    };
    let paths = CONTRACT["paths"].as_object().unwrap();
    paths
        .iter()
        .find(|(template, _)| matches(template))
        .map_or(&Value::Null, |(_, operations)| operations)
}

fn resolve(value: &'static Value) -> &'static Value {
    match value["$ref"].as_str() {
        Some(reference) => CONTRACT.pointer(reference.trim_start_matches('#')).unwrap(),
        None => value,
    }
}
