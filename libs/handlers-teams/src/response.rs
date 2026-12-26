use calada_core::domain::{
    creation::ProjectRef,
    person::Person,
    team::{Member, TeamDetails},
};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Team)]
pub struct TeamResponse {
    id: String,
    name: String,
    organization: OrganizationRefResponse,
    projects: Vec<ProjectRefResponse>,
    members: Vec<MemberResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = OrganizationRef)]
pub struct OrganizationRefResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = ProjectRef)]
pub struct ProjectRefResponse {
    id: String,
    name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Member)]
pub struct MemberResponse {
    person: PersonResponse,
    #[schema(value_type = RoleSchema)]
    role: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = Person)]
pub struct PersonResponse {
    id: String,
    name: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = Role)]
#[allow(dead_code)]
pub enum RoleSchema {
    Owner,
    Developer,
    Viewer,
}

impl From<Person> for PersonResponse {
    fn from(person: Person) -> Self {
        Self {
            id: person.id.to_string(),
            name: person.name,
        }
    }
}

impl From<ProjectRef> for ProjectRefResponse {
    fn from(project: ProjectRef) -> Self {
        Self {
            id: project.id.to_string(),
            name: project.name,
        }
    }
}

impl From<Member> for MemberResponse {
    fn from(member: Member) -> Self {
        Self {
            person: member.person.into(),
            role: member.role.as_str(),
        }
    }
}

impl From<TeamDetails> for TeamResponse {
    fn from(details: TeamDetails) -> Self {
        let organization = details.team.organization;
        Self {
            id: details.team.id.to_string(),
            name: details.team.name,
            organization: OrganizationRefResponse {
                id: organization.id.to_string(),
                name: organization.name,
            },
            projects: details.projects.into_iter().map(Into::into).collect(),
            members: details.members.into_iter().map(Into::into).collect(),
        }
    }
}
