use calada_common::CoreError;

use crate::domain::{
    creation::{PendingDatabase, ports::CreationRepository},
    identifier::Identifier,
    project::ports::ProjectRepository,
    resources::Resources,
    service::{Database, ports::Databases},
};

pub struct Consumer<'a> {
    pub project: &'a Identifier,
    pub name: &'a str,
    /// All copies included
    pub total: Resources,
}

/// What a team uses: its databases, and those that are being created.
pub struct TeamUsage {
    existing: Vec<Database>,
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
        let existing = databases.list(&projects).await?;
        Ok(Self::new(existing, pending))
    }

    pub fn new(existing: Vec<Database>, mut pending: Vec<(Identifier, PendingDatabase)>) -> Self {
        pending.retain(|(project, database)| find(&existing, project, &database.name).is_none());
        Self { existing, pending }
    }

    /// Sorted by project, then by name.
    pub fn consumers(&self) -> Vec<Consumer<'_>> {
        let existing = self.existing.iter().map(|database| Consumer {
            project: &database.project,
            name: &database.name,
            total: database.total(),
        });
        let pending = self.pending.iter().map(|(project, database)| Consumer {
            project,
            name: database.name.as_str(),
            total: database.total,
        });
        let mut consumers = existing.chain(pending).collect::<Vec<_>>();
        consumers.sort_by_key(|consumer| (consumer.project.as_str(), consumer.name));
        consumers
    }

    pub fn total(&self) -> Resources {
        let existing = self.existing.iter().map(Database::total);
        let pending = self.pending.iter().map(|(_, database)| database.total);
        existing
            .chain(pending)
            .fold(Resources::default(), Resources::plus)
    }

    pub fn find(&self, project: &Identifier, name: &Identifier) -> Option<&Database> {
        find(&self.existing, project, name)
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
