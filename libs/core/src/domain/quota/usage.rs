use std::slice;

use calada_common::CoreError;

use crate::domain::{
    creation::{PendingDatabase, ports::CreationRepository},
    identifier::Identifier,
    project::Project,
    resources::Resources,
    service::{Database, DeletedDatabase, Inventory, ports::Databases},
};

pub struct Consumer<'a> {
    pub name: &'a str,
    /// All copies included
    pub total: Resources,
    pub deleted: bool,
}

/// What a project uses: its databases, and those that are being created.
pub struct Usage {
    existing: Vec<Database>,
    deleted: Vec<DeletedDatabase>,
    /// Only those that the platform does not have yet
    pending: Vec<PendingDatabase>,
}

impl Usage {
    /// The creations are read before the platform: one that ends in between is then counted by one
    /// of the two, and never by none.
    pub async fn read(
        project: &Project,
        creations: &mut impl CreationRepository,
        databases: &impl Databases,
    ) -> Result<Self, CoreError> {
        let pending = creations.databases_of(&project.id).await?;
        let inventory = databases.inventory(slice::from_ref(project)).await?;
        Ok(Self::from_inventory(inventory, pending))
    }

    pub fn from_inventory(inventory: Inventory, mut pending: Vec<PendingDatabase>) -> Self {
        let Inventory {
            databases: existing,
            deleted,
        } = inventory;
        pending.retain(|database| {
            find(&existing, &database.name).is_none()
                && find_deleted(&deleted, &database.name).is_none()
        });
        Self {
            existing,
            deleted,
            pending,
        }
    }

    /// Sorted by name.
    pub fn consumers(&self) -> Vec<Consumer<'_>> {
        let existing = self.existing.iter().map(|database| Consumer {
            name: &database.name,
            total: database.total(),
            deleted: false,
        });
        let deleted = self.deleted.iter().map(|database| Consumer {
            name: &database.name,
            total: database.total(),
            deleted: true,
        });
        let pending = self.pending.iter().map(|database| Consumer {
            name: database.name.as_str(),
            total: database.total,
            deleted: false,
        });
        let mut consumers = existing.chain(deleted).chain(pending).collect::<Vec<_>>();
        consumers.sort_by_key(|consumer| consumer.name);
        consumers
    }

    pub fn total(&self) -> Resources {
        let existing = self.existing.iter().map(Database::total);
        let pending = self.pending.iter().map(|database| database.total);
        let deleted = self.deleted.iter().map(DeletedDatabase::total);
        existing
            .chain(deleted)
            .chain(pending)
            .fold(Resources::default(), Resources::plus)
    }

    pub fn existing(&self) -> usize {
        self.existing.len()
    }

    pub fn find(&self, name: &Identifier) -> Option<&Database> {
        find(&self.existing, name)
    }

    pub fn find_deleted(&self, name: &Identifier) -> Option<&DeletedDatabase> {
        find_deleted(&self.deleted, name)
    }

    pub fn is_pending(&self, name: &Identifier) -> bool {
        self.pending.iter().any(|database| database.name == *name)
    }
}

fn find<'a>(databases: &'a [Database], name: &Identifier) -> Option<&'a Database> {
    databases
        .iter()
        .find(|database| database.name == name.as_str())
}

fn find_deleted<'a>(
    deleted: &'a [DeletedDatabase],
    name: &Identifier,
) -> Option<&'a DeletedDatabase> {
    deleted
        .iter()
        .find(|database| database.name == name.as_str())
}
