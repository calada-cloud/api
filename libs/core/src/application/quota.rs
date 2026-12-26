use calada_common::CoreError;
use calada_macros::transactional;

use super::CaladaUseCase;
use crate::domain::{
    creation::Decision,
    identifier::Identifier,
    organization::{OrganizationRole, may_list_quotas, ports::OrganizationRepository},
    person::Caller,
    project::{Project, ports::ProjectRepository},
    quota::{
        OrganizationQuota, ProjectQuota, Rule, RuleChange,
        ports::QuotaRepository,
        service::{QuotaChange, project_quotas},
        usage::Usage,
    },
    resources::Resources,
    team::{may_see_organization, may_see_quotas},
};

impl CaladaUseCase {
    pub async fn list_quotas(&self, caller: &Caller) -> Result<Vec<ProjectQuota>, CoreError> {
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
        project: &Identifier,
    ) -> Result<ProjectQuota, CoreError> {
        let project = self.quota_project(caller, project).await?;
        self.quota_of(project).await
    }

    pub async fn set_quota(
        &self,
        caller: &Caller,
        project: &Identifier,
        limit: Resources,
    ) -> Result<ProjectQuota, CoreError> {
        self.change_limit(caller, project, limit)
            .await?
            .into_result()
    }

    pub async fn get_rule(&self, caller: &Caller, project: &Identifier) -> Result<Rule, CoreError> {
        let project = self.quota_project(caller, project).await?;
        self.rule_of(&project).await
    }

    pub async fn set_rule(
        &self,
        caller: &Caller,
        project: &Identifier,
        change: RuleChange,
    ) -> Result<Rule, CoreError> {
        self.change_rule(caller, project, change)
            .await?
            .into_result()
    }

    #[transactional(project, organization)]
    async fn quota_project(
        &self,
        caller: &Caller,
        project: &Identifier,
    ) -> Result<Project, CoreError> {
        let person = &caller.person.id;
        let found = project_repository.find(project, person).await?;
        let project = found.ok_or(CoreError::NotFound)?;
        let found = organization_repository
            .find(&project.team.organization.id, person)
            .await?;
        let organization_role = found.and_then(|(_, role)| role);
        may_see_quotas(caller, project.role, organization_role).into_result()?;
        Ok(project)
    }

    #[transactional(quota)]
    async fn rule_of(&self, project: &Project) -> Result<Rule, CoreError> {
        quota_repository.rule(&project.id).await
    }

    #[transactional(quota, creation)]
    async fn quota_of(&self, project: Project) -> Result<ProjectQuota, CoreError> {
        Ok(ProjectQuota {
            limit: quota_repository.limit(&project.id).await?,
            usage: Usage::read(&project, &mut creation_repository, &self.platform).await?,
            project,
        })
    }

    #[transactional(project, quota, creation)]
    async fn every_quota(&self) -> Result<Vec<ProjectQuota>, CoreError> {
        project_quotas(
            project_repository.every().await?,
            &mut quota_repository,
            &mut creation_repository,
            &self.platform,
        )
        .await
    }

    #[transactional(organization, project, quota, creation)]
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
        let mut projects = match role {
            Some(OrganizationRole::Owner) => project_repository.every().await?,
            Some(OrganizationRole::Member) | None => project_repository.list(caller).await?,
        };
        projects.retain(|project| project.team.organization.id == organization.id);
        Ok(OrganizationQuota {
            limit: quota_repository
                .organization_limit(&organization.id)
                .await?,
            given: quota_repository.given(&organization.id).await?,
            projects: project_quotas(
                projects,
                &mut quota_repository,
                &mut creation_repository,
                &self.platform,
            )
            .await?,
            organization,
        })
    }

    #[transactional(organization, project, quota, creation)]
    async fn every_organization_quota(
        &self,
        caller: &Caller,
    ) -> Result<Vec<OrganizationQuota>, CoreError> {
        let organizations = organization_repository.list(caller).await?;
        let mut projects = project_quotas(
            project_repository.every().await?,
            &mut quota_repository,
            &mut creation_repository,
            &self.platform,
        )
        .await?;
        let mut quotas = Vec::new();
        for (organization, _) in organizations {
            let is_ours =
                |quota: &mut ProjectQuota| quota.project.team.organization.id == organization.id;
            quotas.push(OrganizationQuota {
                limit: quota_repository
                    .organization_limit(&organization.id)
                    .await?,
                given: quota_repository.given(&organization.id).await?,
                projects: projects.extract_if(.., is_ours).collect(),
                organization,
            });
        }
        Ok(quotas)
    }

    #[transactional(organization, project, quota, creation, audit)]
    async fn change_limit(
        &self,
        caller: &Caller,
        project: &Identifier,
        limit: Resources,
    ) -> Result<Decision<ProjectQuota>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            platform: &self.platform,
        }
        .set_limit(caller, project, limit)
        .await
    }

    #[transactional(organization, project, quota, creation, audit)]
    async fn change_rule(
        &self,
        caller: &Caller,
        project: &Identifier,
        change: RuleChange,
    ) -> Result<Decision<Rule>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
            projects: project_repository,
            quotas: quota_repository,
            creations: creation_repository,
            audit: audit_repository,
            platform: &self.platform,
        }
        .set_rule(caller, project, change)
        .await
    }

    #[transactional(organization, project, quota, creation, audit)]
    async fn change_organization_limit(
        &self,
        caller: &Caller,
        organization: &Identifier,
        limit: Resources,
    ) -> Result<Decision<OrganizationQuota>, CoreError> {
        QuotaChange {
            organizations: organization_repository,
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
