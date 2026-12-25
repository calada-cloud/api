use calada_core::domain::{
    resources::{ResourceKind, Resources},
    service::BackupSettings,
};
use calada_handlers::body::Problems;
use serde::Deserialize;
use utoipa::ToSchema;

const VERSIONS: [&str; 2] = ["17", "18"];
const SCHEDULE_MAX_LENGTH: usize = 64;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourcesRequest {
    cpu: String,
    memory: String,
    storage: String,
}

impl ResourcesRequest {
    pub fn read(&self, problems: &mut Problems) -> Option<Resources> {
        let mut amount = |path: &str, kind: ResourceKind, quantity: &str| {
            problems.check(path, amount(kind, quantity))
        };
        let cpu = amount("/resources/cpu", ResourceKind::Cpu, &self.cpu);
        let memory = amount("/resources/memory", ResourceKind::Memory, &self.memory);
        let storage = amount("/resources/storage", ResourceKind::Storage, &self.storage);
        Some(Resources {
            cpu_millicores: cpu?,
            memory_mib: memory?,
            storage_mib: storage?,
        })
    }
}

pub fn backup_settings(
    problems: &mut Problems,
    enabled: bool,
    text: String,
    retention_days: i64,
) -> Option<BackupSettings> {
    let schedule = problems.check("/backupSettings/schedule", schedule(text));
    let retention_days = problems.check(
        "/backupSettings/retentionDays",
        between(1, 365, retention_days),
    );
    Some(BackupSettings {
        enabled,
        schedule: schedule?,
        retention_days: retention_days?,
    })
}

pub fn between(least: i64, most: i64, value: i64) -> Result<i64, String> {
    let valid = (least..=most).contains(&value);
    valid
        .then_some(value)
        .ok_or_else(|| format!("Use a number from {least} to {most}."))
}

pub fn version(version: String) -> Result<String, &'static str> {
    let known = VERSIONS.contains(&version.as_str());
    known.then_some(version).ok_or("Use \"17\" or \"18\".")
}

fn schedule(schedule: String) -> Result<String, &'static str> {
    let fields = schedule.split(' ');
    let valid = schedule.len() <= SCHEDULE_MAX_LENGTH
        && fields.clone().count() == 5
        && fields
            .clone()
            .all(|field| !field.is_empty() && !field.contains(char::is_whitespace));
    valid
        .then_some(schedule)
        .ok_or("Use a cron expression with five fields, for example \"0 3 * * *\".")
}

fn amount(kind: ResourceKind, quantity: &str) -> Result<i64, String> {
    match kind.parse(quantity) {
        // Kubernetes reads a limit of 0 as no limit.
        Ok(0) => Err("Use more than 0.".into()),
        result => result.map_err(|problem| problem.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_has_five_fields() {
        for valid in ["0 3 * * *", "*/5 0-6 1,15 * MON"] {
            assert!(schedule(valid.into()).is_ok(), "{valid}");
        }
        for invalid in [
            "",
            "0 3 * *",
            "0 3 * * * *",
            "0  3 * *",
            "0 3 * * \n",
            &"1".repeat(65),
        ] {
            assert!(schedule(invalid.into()).is_err(), "{invalid:?}");
        }
    }
}
