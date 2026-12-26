use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::{Decision, ports::CreationRepository},
    identifier::Identifier,
    person::Caller,
    project::ports::ProjectRepository,
    quota::{
        Rule, RuleChange, TeamQuota, ports::QuotaRepository, service::QuotaChange, usage::TeamUsage,
    },
    resources::Resources,
    service::{Inventory, ports::Databases},
    team::{Team, ports::TeamRepository},
};

impl CaladaUseCase {
    pub async fn list_quotas(&self, caller: &Caller) -> Result<Vec<TeamQuota>, CoreError> {
        if !caller.infra {
            return Err(CoreError::Forbidden);
        }
        self.every_quota(caller).await
    }

    pub async fn get_quota(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<TeamQuota, CoreError> {
        let team = self.visible_team(caller, team).await?;
        self.quota_of(team).await
    }

    pub async fn set_quota(
        &self,
        caller: &Caller,
        team: &Identifier,
        limit: Resources,
    ) -> Result<TeamQuota, CoreError> {
        self.change_limit(caller, team, limit).await?.into_result()
    }

    pub async fn get_rule(&self, caller: &Caller, team: &Identifier) -> Result<Rule, CoreError> {
        let team = self.visible_team(caller, team).await?;
        self.rule_of(&team).await
    }

    pub async fn set_rule(
        &self,
        caller: &Caller,
        team: &Identifier,
        change: RuleChange,
    ) -> Result<Rule, CoreError> {
        self.change_rule(caller, team, change).await?.into_result()
    }

    #[transactional(team)]
    pub(super) async fn visible_team(
        &self,
        caller: &Caller,
        team: &Identifier,
    ) -> Result<Team, CoreError> {
        let found = team_repository.find(team, &caller.person.id).await?;
        found
            .filter(|(_, role)| caller.infra || role.is_some())
            .map(|(team, _)| team)
            .ok_or(CoreError::NotFound)
    }

    #[transactional(quota)]
    async fn rule_of(&self, team: &Team) -> Result<Rule, CoreError> {
        quota_repository.rule(&team.id).await
    }

    #[transactional(quota, creation, project)]
    async fn quota_of(&self, team: Team) -> Result<TeamQuota, CoreError> {
        let creations = &mut creation_repository;
        let projects = &mut project_repository;
        let usage = TeamUsage::read(&team.id, creations, projects, &self.platform).await?;
        Ok(TeamQuota {
            limit: quota_repository.limit(&team.id).await?,
            team,
            usage,
        })
    }

    #[transactional(team, quota, creation, project)]
    async fn every_quota(&self, caller: &Caller) -> Result<Vec<TeamQuota>, CoreError> {
        let mut quotas = Vec::new();
        for team in team_repository.list().await? {
            let pending = creation_repository.databases_of(&team.id).await?;
            let limit = quota_repository.limit(&team.id).await?;
            quotas.push((team, limit, pending));
        }
        let projects = project_repository.list(caller).await?;
        let mut inventory = self.platform.inventory(&projects).await?;
        let quotas = quotas.into_iter().map(|(team, limit, pending)| {
            let is_ours = |project: &Identifier| {
                let mut projects = projects.iter();
                projects.any(|found| found.id == *project && found.team.id == team.id)
            };
            let ours = Inventory {
                databases: inventory
                    .databases
                    .extract_if(.., |database| is_ours(&database.project))
                    .collect(),
                deleted: inventory
                    .deleted
                    .extract_if(.., |database| is_ours(&database.project))
                    .collect(),
            };
            TeamQuota {
                usage: TeamUsage::from_inventory(ours, pending),
                team,
                limit,
            }
        });
        Ok(quotas.collect())
    }

    #[transactional(team, project, quota, creation, audit)]
    async fn change_limit(
        &self,
        caller: &Caller,
        team: &Identifier,
        limit: Resources,
    ) -> Result<Decision<TeamQuota>, CoreError> {
        QuotaChange {
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            platform: &self.platform,
        }
        .set_limit(caller, team, limit)
        .await
    }

    #[transactional(team, project, quota, creation, audit)]
    async fn change_rule(
        &self,
        caller: &Caller,
        team: &Identifier,
        change: RuleChange,
    ) -> Result<Decision<Rule>, CoreError> {
        QuotaChange {
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            platform: &self.platform,
        }
        .set_rule(caller, team, change)
        .await
    }
}
