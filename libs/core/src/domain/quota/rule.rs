use thiserror::Error;

use crate::domain::{audit::Change, resources::ResourceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleMode {
    /// Only the quota limits the project
    Free,
    /// The maximum applies too
    Limited,
}

#[derive(Debug, PartialEq, Eq, Error)]
#[error("Use free or limited.")]
pub struct InvalidRuleMode;

/// What the members of a project can create alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub mode: RuleMode,
    /// The most one database can use, all copies included
    pub maximum: (ResourceKind, i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleChange {
    pub mode: RuleMode,
    /// `None` does not change
    pub maximum: Option<(ResourceKind, i64)>,
}

/// The rule of a project that never had one.
impl Default for Rule {
    fn default() -> Self {
        Self {
            mode: RuleMode::Free,
            maximum: (ResourceKind::Memory, 16 * 1024),
        }
    }
}

impl Rule {
    pub fn applied_maximum(&self) -> Option<(ResourceKind, i64)> {
        (self.mode == RuleMode::Limited).then_some(self.maximum)
    }

    pub fn changes_to(self, after: Self) -> Vec<Change> {
        let mut changes = Vec::new();
        if self.mode != after.mode {
            let (before, after) = (self.mode.as_str(), after.mode.as_str());
            changes.push(Change::between("/mode", before.into(), after.into()));
        }
        if self.maximum == after.maximum {
            return changes;
        }
        let amount = |(kind, amount): (ResourceKind, i64)| kind.format(amount);
        let path = |(kind, _): (ResourceKind, i64)| format!("/maximum/{}", kind.as_str());
        let (before, after) = (self.maximum, after.maximum);
        if before.0 == after.0 {
            let (path, before, after) = (path(after), amount(before), amount(after));
            changes.push(Change::between(&path, before.into(), after.into()));
        } else {
            let removed =
                Change::between(&path(before), amount(before).into(), None::<&str>.into());
            changes.push(removed);
            changes.push(Change::set(&path(after), amount(after)));
        }
        changes
    }
}

impl RuleChange {
    pub fn applied_to(self, current: Rule) -> Rule {
        Rule {
            mode: self.mode,
            maximum: self.maximum.unwrap_or(current.maximum),
        }
    }

    pub fn requested(self) -> Vec<Change> {
        let maximum = self.maximum.map(|(kind, amount)| {
            let path = format!("/maximum/{}", kind.as_str());
            Change::set(&path, kind.format(amount))
        });
        let mode = Change::set("/mode", self.mode.as_str());
        [mode].into_iter().chain(maximum).collect()
    }
}

impl RuleMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Limited => "limited",
        }
    }
}

impl TryFrom<&str> for RuleMode {
    type Error = InvalidRuleMode;

    fn try_from(mode: &str) -> Result<Self, Self::Error> {
        [Self::Free, Self::Limited]
            .into_iter()
            .find(|known| known.as_str() == mode)
            .ok_or(InvalidRuleMode)
    }
}
