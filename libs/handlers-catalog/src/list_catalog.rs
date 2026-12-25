use axum::Json;
use axum_extra::routing::TypedPath;
use calada_core::domain::catalog::{CATALOG, CatalogEntry, Category, ChoiceField, Offer, Sizes};
use calada_handlers::{ApiErrorResponse, Items, resources::ResourcesResponse};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath, Deserialize)]
#[typed_path("/catalog")]
pub struct CatalogPath;

#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
#[schema(as = CatalogEntry)]
pub enum CatalogEntryResponse {
    Available(Box<AvailableEntryResponse>),
    Unavailable(UnavailableEntryResponse),
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = AvailableEntry)]
pub struct AvailableEntryResponse {
    availability: &'static str,
    id: &'static str,
    #[serde(flatten)]
    text: CatalogTextResponse,
    suggested_name: &'static str,
    sizes: SizesResponse,
    fields: Vec<CatalogFieldResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = UnavailableEntry)]
pub struct UnavailableEntryResponse {
    availability: &'static str,
    id: &'static str,
    #[serde(flatten)]
    text: CatalogTextResponse,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = CatalogText)]
pub struct CatalogTextResponse {
    category: &'static str,
    title: &'static str,
    summary: &'static str,
    keywords: &'static [&'static str],
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = CatalogSizes)]
pub struct SizesResponse {
    small: ResourcesResponse,
    medium: ResourcesResponse,
    large: ResourcesResponse,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[schema(as = CatalogField)]
pub enum CatalogFieldResponse {
    Choice {
        path: &'static str,
        label: &'static str,
        initial: &'static str,
        options: Vec<OptionResponse>,
    },
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = CatalogOption)]
pub struct OptionResponse {
    value: &'static str,
    label: &'static str,
}

impl From<&'static CatalogEntry> for CatalogEntryResponse {
    fn from(entry: &'static CatalogEntry) -> Self {
        let text = CatalogTextResponse {
            category: category(entry.category),
            title: entry.title,
            summary: entry.summary,
            keywords: entry.keywords,
        };
        let unavailable = |availability, id, text| {
            Self::Unavailable(UnavailableEntryResponse {
                availability,
                id,
                text,
            })
        };
        match &entry.offer {
            Offer::Soon(id) => unavailable("soon", id, text),
            Offer::OnRequest(id) => unavailable("on_request", id, text),
            Offer::Database {
                suggested_name,
                sizes,
                fields,
            } => Self::Available(Box::new(AvailableEntryResponse {
                availability: "available",
                id: "database",
                text,
                suggested_name,
                sizes: sizes.into(),
                fields: fields.iter().map(Into::into).collect(),
            })),
        }
    }
}

impl From<&Sizes> for SizesResponse {
    fn from(sizes: &Sizes) -> Self {
        Self {
            small: sizes.small.into(),
            medium: sizes.medium.into(),
            large: sizes.large.into(),
        }
    }
}

impl From<&ChoiceField> for CatalogFieldResponse {
    fn from(field: &ChoiceField) -> Self {
        let options = field.options.iter();
        Self::Choice {
            path: field.path,
            label: field.label,
            initial: field.initial,
            options: options
                .map(|&(value, label)| OptionResponse { value, label })
                .collect(),
        }
    }
}

fn category(category: Category) -> &'static str {
    match category {
        Category::Data => "data",
        Category::Storage => "storage",
        Category::Applications => "applications",
        Category::Messaging => "messaging",
        Category::Ai => "ai",
        Category::Security => "security",
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog",
    operation_id = "listCatalog",
    tag = crate::TAG,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Every entry of the catalog", body = Items<CatalogEntryResponse>),
        (status = 401, description = "The token is missing, invalid or expired", body = ApiErrorResponse),
    )
)]
pub async fn handler(_: CatalogPath) -> Json<Items<CatalogEntryResponse>> {
    Json(CATALOG.iter().map(CatalogEntryResponse::from).collect())
}
