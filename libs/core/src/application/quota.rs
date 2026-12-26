use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::Decision,
    identifier::Identifier,
    organization::{may_list_quotas, ports::OrganizationRepository},
    person::Caller,
    quota::{
        OrganizationQuota, Rule, RuleChange, TeamQuota,
        ports::QuotaRepository,
        service::{QuotaChange, team_quotas},
        usage::TeamUsage,
    },
    resources::Resources,
    team::{Team, may_see_organization, may_see_team, ports::TeamRepository},
};

impl CaladaUseCase {
    pub async fn list_quotas(&self, caller: &Caller) -> Result<Vec<TeamQuota>, CoreError> {
        if !caller.infra {
            return Err(CoreError::Forbidden);
        }
        self.every_quota().await
    }

    pub async fn list_organization_quotas(
        &self,
        caller: &Caller,
    ) -> Result<Vec<OrganizationQuota>, CoreError> {
        may_list_quotas(caller).into_result()?;
        self.every_organization_quota(caller).await
    }

    pub async fn set_organization_quota(
        &self,
        caller: &Caller,
        organization: &Identifier,
        limit: Resources,
    ) -> Result<OrganizationQuota, CoreError> {
        self.change_organization_limit(caller, organization, limit)
            .await?
            .into_result()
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

    #[transactional(team, organization)]
    async fn visible_team(&self, caller: &Caller, team: &Identifier) -> Result<Team, CoreError> {
        let found = team_repository.find(team, &caller.person.id).await?;
        let (team, role) = found.ok_or(CoreError::NotFound)?;
        let found = organization_repository
            .find(&team.organization.id, &caller.person.id)
            .await?;
        let organization_role = found.and_then(|(_, role)| role);
        may_see_team(caller, role, organization_role).into_result()?;
        Ok(team)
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
    async fn every_quota(&self) -> Result<Vec<TeamQuota>, CoreError> {
        team_quotas(
            team_repository.list().await?,
            &mut quota_repository,
            &mut creation_repository,
            &mut project_repository,
            &self.platform,
        )
        .await
    }

    #[transactional(organization, team, quota, creation, project)]
    pub async fn get_organization_quota(
        &self,
        caller: &Caller,
        organization: &Identifier,
    ) -> Result<OrganizationQuota, CoreError> {
        let found = organization_repository
            .find(organization, &caller.person.id)
            .await?;
        let (organization, role) = found.ok_or(CoreError::NotFound)?;
        may_see_organization(caller, role).into_result()?;
        let mut teams = team_repository.list().await?;
        teams.retain(|team| team.organization.id == organization.id);
        let teams = team_quotas(
            teams,
            &mut quota_repository,
            &mut creation_repository,
            &mut project_repository,
            &self.platform,
        )
        .await?;
        Ok(OrganizationQuota {
            limit: quota_repository
                .organization_limit(&organization.id)
                .await?,
            organization,
            teams,
        })
    }

    #[transactional(organization, team, quota, creation, project)]
    async fn every_organization_quota(
        &self,
        caller: &Caller,
    ) -> Result<Vec<OrganizationQuota>, CoreError> {
        let organizations = organization_repository.list(caller).await?;
        let mut teams = team_quotas(
            team_repository.list().await?,
            &mut quota_repository,
            &mut creation_repository,
            &mut project_repository,
            &self.platform,
        )
        .await?;
        let mut quotas = Vec::new();
        for (organization, _) in organizations {
            let limit = quota_repository
                .organization_limit(&organization.id)
                .await?;
            let is_ours = |quota: &mut TeamQuota| quota.team.organization.id == organization.id;
            quotas.push(OrganizationQuota {
                teams: teams.extract_if(.., is_ours).collect(),
                organization,
                limit,
            });
        }
        Ok(quotas)
    }

    #[transactional(organization, team, project, quota, creation, audit)]
    async fn change_limit(
        &self,
        caller: &Caller,
        team: &Identifier,
        limit: Resources,
    ) -> Result<Decision<TeamQuota>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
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

    #[transactional(organization, team, project, quota, creation, audit)]
    async fn change_rule(
        &self,
        caller: &Caller,
        team: &Identifier,
        change: RuleChange,
    ) -> Result<Decision<Rule>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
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

    #[transactional(organization, team, project, quota, creation, audit)]
    async fn change_organization_limit(
        &self,
        caller: &Caller,
        organization: &Identifier,
        limit: Resources,
    ) -> Result<Decision<OrganizationQuota>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
            teams: team_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            platform: &self.platform,
        }
        .set_organization_limit(caller, organization, limit)
        .await
    }
}
