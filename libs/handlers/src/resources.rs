use calada_core::domain::resources::{ResourceKind, Resources};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Resources)]
pub struct ResourcesResponse {
    cpu: String,
    memory: String,
    storage: String,
}

impl From<Resources> for ResourcesResponse {
    fn from(resources: Resources) -> Self {
        Self {
            cpu: ResourceKind::Cpu.format(resources.cpu_millicores),
            memory: ResourceKind::Memory.format(resources.memory_mib),
            storage: ResourceKind::Storage.format(resources.storage_mib),
        }
    }
}
