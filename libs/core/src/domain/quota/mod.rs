pub mod ports;
pub mod usage;

use calada_common::{CoreError, OneResource, QuotaShortage, ResourcesTotal};

use super::{
    resources::{RESOURCE_KINDS, ResourceKind, Resources},
    team::Team,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamLimits {
    pub quota: Resources,
    /// The most one database can use, all copies included
    pub database_maximum: Option<(ResourceKind, i64)>,
}

impl TeamLimits {
    /// Checks only what a change adds. `before` and `after` are what the database uses, all copies
    /// included, and `used` what the team uses before the change.
    pub fn check(
        &self,
        team: &Team,
        used: Resources,
        before: Resources,
        after: Resources,
    ) -> Result<(), CoreError> {
        let added = after.minus(before);
        self.check_maximum(added, after)?;
        let missing = used.plus(added).minus(self.quota).only_where(added);
        if missing == Resources::default() {
            return Ok(());
        }
        let lacks = RESOURCE_KINDS
            .into_iter()
            .filter(|kind| missing.get(*kind) > 0)
            .map(|kind| format!("{} of {}", kind.format(missing.get(kind)), kind.as_str()))
            .collect::<Vec<_>>()
            .join(" and ");
        Err(CoreError::QuotaExceeded {
            message: format!("The quota of the team {} lacks {lacks}.", team.name),
            shortage: Box::new(QuotaShortage {
                limit: total(self.quota),
                used: total(used),
                requested: total(added),
                missing: total(missing),
            }),
        })
    }

    fn check_maximum(&self, added: Resources, requested: Resources) -> Result<(), CoreError> {
        let Some((kind, maximum)) = self.database_maximum else {
            return Ok(());
        };
        if added.get(kind) == 0 || requested.get(kind) <= maximum {
            return Ok(());
        }
        Err(CoreError::MaximumExceeded {
            message: format!(
                "A database of this team can use {} of {} at most, all copies included.",
                kind.format(maximum),
                kind.as_str()
            ),
            maximum: one(kind, maximum),
            requested: one(kind, requested.get(kind)),
        })
    }
}

fn total(resources: Resources) -> ResourcesTotal {
    let [cpu, memory, storage] = RESOURCE_KINDS.map(|kind| kind.format(resources.get(kind)));
    ResourcesTotal {
        cpu,
        memory,
        storage,
    }
}

fn one(kind: ResourceKind, amount: i64) -> OneResource {
    let amount = kind.format(amount);
    match kind {
        ResourceKind::Cpu => OneResource::Cpu(amount),
        ResourceKind::Memory => OneResource::Memory(amount),
        ResourceKind::Storage => OneResource::Storage(amount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{identifier::Identifier, team::Organization};

    const GIB: i64 = 1024;
    const NONE: Resources = Resources {
        cpu_millicores: 0,
        memory_mib: 0,
        storage_mib: 0,
    };

    fn team() -> Team {
        let id = Identifier::try_from("produit-web".to_owned()).unwrap();
        let organization = Organization {
            id: id.clone(),
            name: "Exemple".into(),
        };
        Team {
            id,
            name: "Produit web".into(),
            organization,
        }
    }

    fn resources(cores: i64, memory: i64, storage: i64) -> Resources {
        Resources {
            cpu_millicores: cores * 1000,
            memory_mib: memory * GIB,
            storage_mib: storage * GIB,
        }
    }

    fn limits(database_maximum: Option<(ResourceKind, i64)>) -> TeamLimits {
        TeamLimits {
            quota: resources(16, 32, 500),
            database_maximum,
        }
    }

    #[test]
    fn a_quota_can_be_used_entirely_but_not_exceeded() {
        let used = resources(10, 20, 180);
        let fits = resources(6, 12, 320);
        assert_eq!(limits(None).check(&team(), used, NONE, fits), Ok(()));

        let error = limits(None)
            .check(&team(), used, NONE, resources(4, 16, 200))
            .unwrap_err();
        assert_eq!(
            error.public_message(),
            "The quota of the team Produit web lacks 4Gi of memory."
        );
        let total = |cpu: &str, memory: &str, storage: &str| ResourcesTotal {
            cpu: cpu.into(),
            memory: memory.into(),
            storage: storage.into(),
        };
        assert_eq!(
            error.details().quota,
            Some(QuotaShortage {
                limit: total("16", "32Gi", "500Gi"),
                used: total("10", "20Gi", "180Gi"),
                requested: total("4", "16Gi", "200Gi"),
                missing: total("0", "4Gi", "0"),
            })
        );
    }

    #[test]
    fn a_team_above_its_quota_creates_nothing_more() {
        let used = resources(20, 1, 1);
        let error = limits(None).check(&team(), used, NONE, resources(1, 1, 1));
        assert!(matches!(error, Err(CoreError::QuotaExceeded { .. })));
    }

    #[test]
    fn only_what_grows_is_checked() {
        let used = resources(20, 40, 100);
        let before = resources(4, 24, 50);
        let limits = limits(Some((ResourceKind::Memory, 16 * GIB)));
        let check = |after| limits.check(&team(), used, before, after);
        assert_eq!(check(before), Ok(()));
        assert_eq!(check(resources(4, 20, 50)), Ok(()));
        assert_eq!(check(resources(2, 24, 60)), Ok(()));
        assert!(matches!(
            check(resources(4, 25, 50)),
            Err(CoreError::MaximumExceeded { .. })
        ));

        let error = check(resources(5, 20, 60)).unwrap_err();
        let shortage = error.details().quota.unwrap();
        assert_eq!(
            (&*shortage.requested.cpu, &*shortage.missing.cpu),
            ("1", "5")
        );
        assert_eq!(
            (&*shortage.requested.memory, &*shortage.missing.memory),
            ("0", "0")
        );
        assert_eq!(
            (&*shortage.requested.storage, &*shortage.missing.storage),
            ("10Gi", "0")
        );
    }

    #[test]
    fn a_maximum_counts_every_copy() {
        let limits = limits(Some((ResourceKind::Memory, 16 * GIB)));
        let copy = resources(1, 12, 10);
        assert_eq!(limits.check(&team(), NONE, NONE, copy), Ok(()));
        assert_eq!(
            limits.check(&team(), NONE, NONE, copy.times(2)),
            Err(CoreError::MaximumExceeded {
                message:
                    "A database of this team can use 16Gi of memory at most, all copies included."
                        .into(),
                maximum: OneResource::Memory("16Gi".into()),
                requested: OneResource::Memory("24Gi".into()),
            })
        );
    }

    #[test]
    fn a_huge_request_does_not_wrap_around() {
        let huge = Resources {
            cpu_millicores: i64::MAX,
            memory_mib: i64::MAX,
            storage_mib: i64::MAX,
        };
        let error = limits(None).check(&team(), huge, NONE, huge.times(5));
        assert!(matches!(error, Err(CoreError::QuotaExceeded { .. })));
    }
}
