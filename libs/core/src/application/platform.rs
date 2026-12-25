use calada_common::CoreError;
use calada_macros::transactional;
use jiff::Timestamp;

use super::CaladaUseCase;
use crate::domain::{
    person::Caller,
    platform::{
        MachineUse, PlatformState,
        history::{DAYS_KEPT, MemoryRecord, Midnight, Schedule},
        ports::{Machines, MemoryHistoryRepository},
    },
    project::{Project, ports::ProjectRepository},
    resources::Resources,
    service::{Database, ports::Databases},
};

impl CaladaUseCase {
    pub async fn get_platform(
        &self,
        caller: &Caller,
        now: Timestamp,
    ) -> Result<PlatformState, CoreError> {
        if !caller.infra {
            return Err(CoreError::Forbidden);
        }
        let first = Midnight::before(now).plus_days(1 - DAYS_KEPT);
        let (projects, memory_history) = self.projects_and_history(first).await?;
        let machines = self.platform.machines().await?;
        let mut used = self.platform.reservations(&projects).await?;
        Ok(PlatformState {
            machines: machines
                .into_iter()
                .map(|machine| MachineUse {
                    used: used.remove(&machine.name).unwrap_or_default(),
                    machine,
                })
                .collect(),
            memory_history,
        })
    }

    /// Records the memory that is reserved at midnight, when it is time to. To call often.
    pub async fn record_memory(
        &self,
        schedule: &mut Schedule,
        now: Timestamp,
    ) -> Result<(), CoreError> {
        let Some(at) = schedule.due(now) else {
            return Ok(());
        };
        let projects = self.every_project().await?;
        let databases = Databases::list(&self.platform, &projects).await?;
        let used = databases
            .iter()
            .map(Database::total)
            .fold(Resources::default(), Resources::plus);
        let used_mib = used.memory_mib;
        self.keep(MemoryRecord { at, used_mib }).await?;
        schedule.recorded(at);
        tracing::info!(at = %at.timestamp(), used_mib, "memory recorded");
        Ok(())
    }

    #[transactional(project, memory_history)]
    async fn projects_and_history(
        &self,
        first: Midnight,
    ) -> Result<(Vec<Project>, Vec<MemoryRecord>), CoreError> {
        let projects = project_repository.every().await?;
        Ok((projects, memory_history_repository.since(first).await?))
    }

    #[transactional(project)]
    async fn every_project(&self) -> Result<Vec<Project>, CoreError> {
        project_repository.every().await
    }

    #[transactional(memory_history)]
    async fn keep(&self, record: MemoryRecord) -> Result<(), CoreError> {
        memory_history_repository.record(record).await
    }
}
