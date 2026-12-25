pub mod history;
pub mod ports;

use self::history::MemoryRecord;
use super::resources::Resources;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub name: String,
    pub online: bool,
    /// What it offers when it is online
    pub capacity: Resources,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineUse {
    pub machine: Machine,
    /// What the services reserve on it
    pub used: Resources,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformState {
    pub machines: Vec<MachineUse>,
    pub memory_history: Vec<MemoryRecord>,
}

/// What the platform offers now.
pub fn capacity(machines: &[Machine]) -> Resources {
    machines
        .iter()
        .filter(|machine| machine.online)
        .map(|machine| machine.capacity)
        .fold(Resources::default(), Resources::plus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_that_is_offline_offers_nothing() {
        let machine = |online, cpu_millicores| Machine {
            name: "lame".into(),
            online,
            capacity: Resources {
                cpu_millicores,
                ..Resources::default()
            },
        };
        let machines = [
            machine(true, 4000),
            machine(false, 8000),
            machine(true, 2000),
        ];
        assert_eq!(capacity(&machines).cpu_millicores, 6000);
    }
}
