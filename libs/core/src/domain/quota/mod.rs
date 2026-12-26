pub mod ports;
pub mod rule;
pub mod service;
pub mod usage;

use calada_common::{CapacityShortage, CoreError, OneResource, QuotaShortage, ResourcesTotal};

pub use self::rule::{Rule, RuleChange, RuleMode};
use self::usage::Usage;
use super::{
    project::Project,
    resources::{RESOURCE_KINDS, ResourceKind, Resources},
    team::Organization,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectLimits {
    pub quota: Resources,
    /// The most one database can use, all copies included
    pub database_maximum: Option<(ResourceKind, i64)>,
}

impl ProjectLimits {
    /// Checks only what a change adds. `before` and `after` are what the database uses, all copies
    /// included, and `used` what the project uses before the change.
    pub fn check(
        &self,
        project: &Project,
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
        Err(CoreError::QuotaExceeded {
            message: format!(
                "The quota of the project {} lacks {}.",
                project.name,
                sentence(missing)
            ),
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
                "A database of this project can use {} of {} at most, all copies included.",
                kind.format(maximum),
                kind.as_str()
            ),
            maximum: one(kind, maximum),
            requested: one(kind, requested.get(kind)),
        })
    }
}

pub struct ProjectQuota {
    pub project: Project,
    pub limit: Resources,
    pub usage: Usage,
}

pub struct OrganizationQuota {
    pub organization: Organization,
    pub limit: Resources,
    /// What all its projects received, those that are not in `projects` included
    pub given: Resources,
    pub projects: Vec<ProjectQuota>,
}

/// A limit that stays the same is accepted, even below what is used.
fn check_usage(
    current: Resources,
    limit: Resources,
    used: Resources,
    already: &str,
) -> Result<(), CoreError> {
    let is_below = |kind: &ResourceKind| {
        limit.get(*kind) != current.get(*kind) && limit.get(*kind) < used.get(*kind)
    };
    let mut below = RESOURCE_KINDS.into_iter().filter(is_below).peekable();
    if below.peek().is_none() {
        return Ok(());
    }
    let amounts = below.map(|kind| format!("{} of {}", kind.format(used.get(kind)), kind.as_str()));
    let amounts = amounts.collect::<Vec<_>>().join(" and ");
    Err(CoreError::LimitBelowUsage {
        message: format!("{already} {amounts}."),
        used: Box::new(total(used)),
    })
}

/// `available` is what `holder` has not given yet.
pub(crate) fn check_growth(
    added: Resources,
    available: Resources,
    holder: &str,
) -> Result<(), CoreError> {
    let missing = added.minus(available);
    if missing == Resources::default() {
        return Ok(());
    }
    Err(CoreError::CapacityExceeded {
        message: format!("{holder} lacks {}.", sentence(missing)),
        shortage: Box::new(CapacityShortage {
            available: total(available),
            requested: total(added),
            missing: total(missing),
        }),
    })
}

fn sentence(resources: Resources) -> String {
    RESOURCE_KINDS
        .into_iter()
        .filter(|kind| resources.get(*kind) > 0)
        .map(|kind| format!("{} of {}", kind.format(resources.get(kind)), kind.as_str()))
        .collect::<Vec<_>>()
        .join(" and ")
}

fn total(resources: Resources) -> ResourcesTotal {
    let [cpu, memory, storage] = resources.formatted();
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
    use uuid::Uuid;

    use crate::domain::{identifier::Identifier, team::Team};

    const GIB: i64 = 1024;
    const NONE: Resources = Resources {
        cpu_millicores: 0,
        memory_mib: 0,
        storage_mib: 0,
    };

    const USES: &str = "The project already uses";

    fn project() -> Project {
        let id = Identifier::try_from("boutique".to_owned()).unwrap();
        let organization = Organization {
            id: id.clone(),
            name: "Exemple".into(),
        };
        Project {
            uid: Uuid::nil(),
            name: "Boutique".into(),
            team: Team {
                id: id.clone(),
                name: "Produit web".into(),
                organization,
            },
            role: None,
            id,
        }
    }

    fn resources(cores: i64, memory: i64, storage: i64) -> Resources {
        Resources {
            cpu_millicores: cores * 1000,
            memory_mib: memory * GIB,
            storage_mib: storage * GIB,
        }
    }

    fn limits(database_maximum: Option<(ResourceKind, i64)>) -> ProjectLimits {
        ProjectLimits {
            quota: resources(16, 32, 500),
            database_maximum,
        }
    }

    #[test]
    fn a_quota_can_be_used_entirely_but_not_exceeded() {
        let used = resources(10, 20, 180);
        let fits = resources(6, 12, 320);
        assert_eq!(limits(None).check(&project(), used, NONE, fits), Ok(()));

        let error = limits(None)
            .check(&project(), used, NONE, resources(4, 16, 200))
            .unwrap_err();
        assert_eq!(
            error.public_message(),
            "The quota of the project Boutique lacks 4Gi of memory."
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
    fn a_project_above_its_quota_creates_nothing_more() {
        let used = resources(20, 1, 1);
        let error = limits(None).check(&project(), used, NONE, resources(1, 1, 1));
        assert!(matches!(error, Err(CoreError::QuotaExceeded { .. })));
    }

    #[test]
    fn only_what_grows_is_checked() {
        let used = resources(20, 40, 100);
        let before = resources(4, 24, 50);
        let limits = limits(Some((ResourceKind::Memory, 16 * GIB)));
        let check = |after| limits.check(&project(), used, before, after);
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
        assert_eq!(limits.check(&project(), NONE, NONE, copy), Ok(()));
        assert_eq!(
            limits.check(&project(), NONE, NONE, copy.times(2)),
            Err(CoreError::MaximumExceeded {
                message:
                    "A database of this project can use 16Gi of memory at most, all copies included."
                        .into(),
                maximum: OneResource::Memory("16Gi".into()),
                requested: OneResource::Memory("24Gi".into()),
            })
        );
    }

    #[test]
    fn a_limit_goes_below_the_usage_only_if_it_does_not_change() {
        let (current, used) = (resources(16, 16, 100), resources(4, 20, 50));
        for (limit, fits) in [
            (resources(16, 16, 100), true),
            (resources(4, 16, 50), true),
            (resources(16, 20, 100), true),
            (resources(16, 18, 100), false),
            (resources(3, 16, 100), false),
        ] {
            let checked = check_usage(current, limit, used, USES);
            assert_eq!(checked.is_ok(), fits, "{limit:?}");
        }
        let error = check_usage(current, resources(3, 8, 100), used, USES).unwrap_err();
        let message = "The project already uses 4 of cpu and 20Gi of memory.";
        assert_eq!(error.public_message(), message);
    }

    #[test]
    fn a_limit_grows_within_what_the_platform_has_left() {
        let check = |added, available| check_growth(added, available, "The platform");
        assert_eq!(check(resources(0, 24, 0), resources(12, 24, 0)), Ok(()));
        let error = check(resources(0, 32, 0), resources(12, 24, 2048)).unwrap_err();
        assert_eq!(error.public_message(), "The platform lacks 8Gi of memory.");
        let shortage = error.details().capacity.unwrap();
        assert_eq!(shortage.available, total(resources(12, 24, 2048)));
        assert_eq!(shortage.requested, total(resources(0, 32, 0)));
        assert_eq!(shortage.missing, total(resources(0, 8, 0)));
    }

    #[test]
    fn a_huge_request_does_not_wrap_around() {
        let huge = Resources {
            cpu_millicores: i64::MAX,
            memory_mib: i64::MAX,
            storage_mib: i64::MAX,
        };
        let error = limits(None).check(&project(), huge, NONE, huge.times(5));
        assert!(matches!(error, Err(CoreError::QuotaExceeded { .. })));
    }
}
