use calada_core::domain::{
    platform::{MachineUse, PlatformState, history::MemoryRecord},
    resources::ResourceKind,
};
use calada_handlers::resources::ResourcesResponse;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = Platform)]
pub struct PlatformResponse {
    /// Sorted by name
    machines: Vec<MachineResponse>,
    /// The memory reserved by the services at 00:00 UTC, oldest first. A day that was not recorded
    /// is missing
    memory_history: Vec<MemoryResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Machine)]
pub struct MachineResponse {
    name: String,
    online: bool,
    /// What it offers when it is online
    capacity: ResourcesResponse,
    /// What the services reserve on it
    used: ResourcesResponse,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemoryResponse {
    at: String,
    used: String,
}

impl From<PlatformState> for PlatformResponse {
    fn from(platform: PlatformState) -> Self {
        Self {
            machines: platform.machines.into_iter().map(Into::into).collect(),
            memory_history: platform
                .memory_history
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }
}

impl From<MachineUse> for MachineResponse {
    fn from(MachineUse { machine, used }: MachineUse) -> Self {
        Self {
            name: machine.name,
            online: machine.online,
            capacity: machine.capacity.into(),
            used: used.into(),
        }
    }
}

impl From<MemoryRecord> for MemoryResponse {
    fn from(record: MemoryRecord) -> Self {
        Self {
            at: record.at.timestamp().to_string(),
            used: ResourceKind::Memory.format(record.used_mib),
        }
    }
}
