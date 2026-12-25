use axum_extra::routing::TypedPath;
use calada_common::CoreError;
use calada_core::domain::{
    identifier::Identifier,
    service::access::{Beneficiary, BeneficiaryKind},
};
use calada_handlers::ApiError;
use serde::Deserialize;

use crate::identifier;

#[derive(TypedPath, Deserialize)]
#[typed_path(
    "/projects/{project}/services/{name}/access/{kind}/{id}",
    rejection(ApiError)
)]
pub struct AccessPath {
    project: String,
    name: String,
    kind: String,
    id: String,
}

pub struct AccessTarget {
    pub project: Identifier,
    pub name: Identifier,
    pub beneficiary: Beneficiary,
}

impl TryFrom<AccessPath> for AccessTarget {
    type Error = CoreError;

    fn try_from(path: AccessPath) -> Result<Self, Self::Error> {
        let kind = BeneficiaryKind::try_from(path.kind.as_str())
            .map_err(|problem| CoreError::invalid("kind", problem.to_string()))?;
        Ok(Self {
            project: identifier(path.project)?,
            name: identifier(path.name)?,
            beneficiary: Beneficiary::new(kind, path.id)
                .map_err(|problem| CoreError::invalid("id", problem.to_string()))?,
        })
    }
}
