use calada_common::CoreError;

use super::{OrganizationMember, OrganizationRole};
use crate::domain::{
    identifier::Identifier,
    person::{Caller, PersonId},
    team::Organization,
};

pub trait OrganizationRepository: Send {
    fn list(
        &mut self,
        caller: &Caller,
    ) -> impl Future<Output = Result<Vec<(Organization, Option<OrganizationRole>)>, CoreError>> + Send;

    /// With the role of the person in it, if they have one.
    fn find(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<(Organization, Option<OrganizationRole>)>, CoreError>> + Send;

    fn insert(
        &mut self,
        organization: &Organization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn rename(
        &mut self,
        organization: &Organization,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// With its memberships. Its quota is deleted first.
    fn delete(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn lock_member(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<OrganizationRole>, CoreError>> + Send;

    fn join(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn set_member(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
        role: OrganizationRole,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn remove_member(
        &mut self,
        organization: &Identifier,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Sorted by name.
    fn members(
        &mut self,
        organization: &Identifier,
    ) -> impl Future<Output = Result<Vec<OrganizationMember>, CoreError>> + Send;
}
