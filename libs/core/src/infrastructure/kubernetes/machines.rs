use std::collections::BTreeMap;

use calada_common::CoreError;
use k8s_openapi::{api::core::v1::Node, apimachinery::pkg::api::resource::Quantity};
use kube::{Api, ResourceExt, api::ListParams};

use super::{KubernetesPlatform, REQUEST_TIMEOUT, error::within};
use crate::domain::{
    platform::{Machine, ports::Machines},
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
            capacity: Resources {
                cpu_millicores: amount(&offers, "cpu", 0.001),
                memory_mib: amount(&offers, "memory", MEBIBYTE),
                storage_mib: amount(&offers, "ephemeral-storage", MEBIBYTE),
            },
        }
    }
}

/// Rounded down to whole `unit`s: the platform never offers more than it has.
fn amount(offers: &BTreeMap<String, Quantity>, resource: &str, unit: f64) -> i64 {
    let quantity = offers.get(resource).and_then(|found| parse(&found.0));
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
