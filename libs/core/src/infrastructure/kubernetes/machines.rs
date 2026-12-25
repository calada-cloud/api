use std::collections::{BTreeMap, HashMap};

use calada_common::CoreError;
use k8s_openapi::{
    api::core::v1::{Node, PersistentVolumeClaim, Pod, PodSpec},
    apimachinery::pkg::api::resource::Quantity,
};
use kube::{Api, ResourceExt, api::ListParams};

use super::{KubernetesPlatform, REQUEST_TIMEOUT, error::within};
use crate::domain::{
    platform::{Machine, ports::Machines},
    project::Project,
    resources::Resources,
};

const MEBIBYTE: f64 = 1024.0 * 1024.0;

impl Machines for KubernetesPlatform {
    async fn machines(&self) -> Result<Vec<Machine>, CoreError> {
        let nodes = Api::<Node>::all(self.client.clone());
        let found = within(REQUEST_TIMEOUT, nodes.list(&ListParams::default())).await?;
        let mut machines = found
            .items
            .into_iter()
            .map(Machine::from)
            .collect::<Vec<_>>();
        machines.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(machines)
    }

    async fn reservations(
        &self,
        projects: &[Project],
    ) -> Result<HashMap<String, Resources>, CoreError> {
        let mut reserved = HashMap::<_, Resources>::new();
        if projects.is_empty() {
            return Ok(reserved);
        }
        let everything = ListParams::default();
        let managed = self.all_managed(projects).await?;
        let pods = Api::<Pod>::all(self.client.clone());
        let pods = within(REQUEST_TIMEOUT, pods.list(&everything)).await?;
        let claims = Api::<PersistentVolumeClaim>::all(self.client.clone());
        let claims = within(REQUEST_TIMEOUT, claims.list(&everything)).await?;
        let sizes = claims
            .items
            .iter()
            .map(|claim| ((claim.namespace(), claim.name_any()), size(claim)))
            .collect::<HashMap<_, _>>();
        for pod in pods.items {
            let namespace = pod.namespace();
            let ours = namespace
                .as_ref()
                .is_some_and(|name| managed.contains_key(name));
            let ended = pod.status.as_ref().and_then(|status| status.phase.as_ref());
            let ended = ended.is_some_and(|phase| phase == "Succeeded" || phase == "Failed");
            let Some(spec) = pod.spec.filter(|_| ours && !ended) else {
                continue;
            };
            let storage_mib = claims_of(&spec)
                .filter_map(|claim| sizes.get(&(namespace.clone(), claim)))
                .sum();
            let requests = spec
                .containers
                .iter()
                .filter_map(|container| container.resources.as_ref()?.requests.as_ref())
                .map(|requests| Resources {
                    storage_mib: 0,
                    ..read(requests)
                });
            let storage = Resources {
                storage_mib,
                ..Resources::default()
            };
            let total = requests.fold(storage, Resources::plus);
            if let Some(machine) = spec.node_name {
                let on_machine = reserved.entry(machine).or_default();
                *on_machine = on_machine.plus(total);
            }
        }
        Ok(reserved)
    }
}

impl From<Node> for Machine {
    fn from(node: Node) -> Self {
        let name = node.name_any();
        let status = node.status.unwrap_or_default();
        let conditions = status.conditions.unwrap_or_default();
        let offers = status.allocatable.unwrap_or_default();
        Self {
            name,
            online: conditions
                .iter()
                .any(|condition| condition.type_ == "Ready" && condition.status == "True"),
            capacity: read(&offers),
        }
    }
}

fn read(quantities: &BTreeMap<String, Quantity>) -> Resources {
    Resources {
        cpu_millicores: amount(quantities, "cpu", 0.001),
        memory_mib: amount(quantities, "memory", MEBIBYTE),
        storage_mib: amount(quantities, "ephemeral-storage", MEBIBYTE),
    }
}

fn claims_of(pod: &PodSpec) -> impl Iterator<Item = String> {
    let volumes = pod.volumes.iter().flatten();
    volumes.filter_map(|volume| Some(volume.persistent_volume_claim.as_ref()?.claim_name.clone()))
}

fn size(claim: &PersistentVolumeClaim) -> i64 {
    let resources = claim.spec.as_ref().and_then(|spec| spec.resources.as_ref());
    let requests = resources.and_then(|resources| resources.requests.as_ref());
    requests.map_or(0, |requests| amount(requests, "storage", MEBIBYTE))
}

/// Rounded down to whole `unit`s: the platform never offers more than it has.
fn amount(quantities: &BTreeMap<String, Quantity>, resource: &str, unit: f64) -> i64 {
    let quantity = quantities.get(resource).and_then(|found| parse(&found.0));
    let units = quantity.unwrap_or_default() / unit;
    // 0.29 / 0.001 is 289.99999999999994.
    (units + 1e-6).floor() as i64
}

/// Kubernetes writes `4`, `3920m`, `16393248Ki`, `48294789041` or `12e6`.
fn parse(quantity: &str) -> Option<f64> {
    let digits = quantity
        .find(|character: char| !character.is_ascii_digit() && character != '.')
        .unwrap_or(quantity.len());
    let (number, suffix) = quantity.split_at(digits);
    let factor = match suffix {
        "" => 1.0,
        "n" => 1e-9,
        "u" => 1e-6,
        "m" => 1e-3,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        "Ki" => 1024.0,
        "Mi" => MEBIBYTE,
        "Gi" => MEBIBYTE * 1024.0,
        "Ti" => MEBIBYTE * MEBIBYTE,
        "Pi" => MEBIBYTE * MEBIBYTE * 1024.0,
        "Ei" => MEBIBYTE * MEBIBYTE * MEBIBYTE,
        exponent => {
            let exponent = exponent.strip_prefix(['e', 'E'])?;
            10f64.powi(exponent.parse().ok()?)
        }
    };
    Some(number.parse::<f64>().ok()? * factor)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_capacity_of_a_node_is_read_whatever_its_units() {
        for (cpu, memory, millicores, mebibytes) in [
            ("8", "16393248Ki", 8000, 16009),
            ("3920m", "48294789041", 3920, 46057),
            ("0.29", "12e6", 290, 11),
            ("1", "2Gi", 1000, 2048),
            ("1", "1G", 1000, 953),
            ("many", "", 0, 0),
        ] {
            let node = json!({
                "metadata": {"name": "lame-1"},
                "status": {"allocatable": {"cpu": cpu, "memory": memory}},
            });
            let machine = Machine::from(serde_json::from_value::<Node>(node).unwrap());
            assert_eq!(machine.capacity.cpu_millicores, millicores, "{cpu}");
            assert_eq!(machine.capacity.memory_mib, mebibytes, "{memory}");
            assert_eq!(machine.capacity.storage_mib, 0);
        }
    }

    #[test]
    fn a_machine_is_online_when_its_node_is_ready() {
        for (status, online) in [("True", true), ("False", false), ("Unknown", false)] {
            let node = json!({
                "metadata": {"name": "lame-1"},
                "status": {"conditions": [
                    {"type": "MemoryPressure", "status": "False"},
                    {"type": "Ready", "status": status},
                ]},
            });
            let machine = Machine::from(serde_json::from_value::<Node>(node).unwrap());
            assert_eq!(machine.online, online, "{status}");
        }
    }
}
