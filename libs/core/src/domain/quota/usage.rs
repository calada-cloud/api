use calada_common::CoreError;

use crate::domain::{
    creation::{PendingDatabase, ports::CreationRepository},
    identifier::Identifier,
    project::ports::ProjectRepository,
    resources::Resources,
    service::{Database, DeletedDatabase, Inventory, ports::Databases},
};

pub struct Consumer<'a> {
    pub project: &'a Identifier,
    pub name: &'a str,
    /// All copies included
    pub total: Resources,
    pub deleted: bool,
}

/// What a team uses: its databases, and those that are being created.
pub struct TeamUsage {
    existing: Vec<Database>,
    deleted: Vec<DeletedDatabase>,
    /// Only those that the platform does not have yet
    pending: Vec<(Identifier, PendingDatabase)>,
}

impl TeamUsage {
    /// The creations are read before the platform: one that ends in between is then counted by one
    /// of the two, and never by none.
    pub async fn read(
        team: &Identifier,
        creations: &mut impl CreationRepository,
        projects: &mut impl ProjectRepository,
        databases: &impl Databases,
    ) -> Result<Self, CoreError> {
        let pending = creations.databases_of(team).await?;
        let projects = projects.of_team(team).await?;
        let inventory = databases.inventory(&projects).await?;
        Ok(Self::from_inventory(inventory, pending))
    }

    pub fn from_inventory(
        inventory: Inventory,
        mut pending: Vec<(Identifier, PendingDatabase)>,
    ) -> Self {
        let Inventory {
            databases: existing,
            deleted,
        } = inventory;
        pending.retain(|(project, database)| {
            find(&existing, project, &database.name).is_none()
                && find_deleted(&deleted, project, &database.name).is_none()
        });
        Self {
            existing,
            deleted,
            pending,
        }
    }

    /// Sorted by project, then by name.
    pub fn consumers(&self) -> Vec<Consumer<'_>> {
        let existing = self.existing.iter().map(|database| Consumer {
            project: &database.project,
            name: &database.name,
            total: database.total(),
            deleted: false,
        });
        let deleted = self.deleted.iter().map(|database| Consumer {
            project: &database.project,
            name: &database.name,
            total: database.total(),
            deleted: true,
        });
        let pending = self.pending.iter().map(|(project, database)| Consumer {
            project,
            name: database.name.as_str(),
            total: database.total,
            deleted: false,
        });
        let mut consumers = existing.chain(deleted).chain(pending).collect::<Vec<_>>();
        consumers.sort_by_key(|consumer| (consumer.project.as_str(), consumer.name));
        consumers
    }

    pub fn total(&self) -> Resources {
        let existing = self.existing.iter().map(Database::total);
        let pending = self.pending.iter().map(|(_, database)| database.total);
        let deleted = self.deleted.iter().map(DeletedDatabase::total);
        existing
            .chain(deleted)
            .chain(pending)
            .fold(Resources::default(), Resources::plus)
    }

    pub fn existing(&self) -> usize {
        self.existing.len()
    }

    pub fn find(&self, project: &Identifier, name: &Identifier) -> Option<&Database> {
        find(&self.existing, project, name)
    }

    pub fn find_deleted(
        &self,
        project: &Identifier,
        name: &Identifier,
    ) -> Option<&DeletedDatabase> {
        find_deleted(&self.deleted, project, name)
    }

    pub fn is_pending(&self, project: &Identifier, name: &Identifier) -> bool {
        let mut pending = self.pending.iter();
        pending.any(|(found, database)| found == project && database.name == *name)
    }
}

fn find<'a>(
    databases: &'a [Database],
    project: &Identifier,
    name: &Identifier,
) -> Option<&'a Database> {
    databases
        .iter()
        .find(|database| database.project == *project && database.name == name.as_str())
}

fn find_deleted<'a>(
    deleted: &'a [DeletedDatabase],
    project: &Identifier,
    name: &Identifier,
) -> Option<&'a DeletedDatabase> {
    deleted
        .iter()
        .find(|database| database.project == *project && database.name == name.as_str())
}
