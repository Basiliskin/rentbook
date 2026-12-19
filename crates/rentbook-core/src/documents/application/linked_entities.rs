use crate::application::AppError;
use crate::documents::domain::{DocumentLink, EntityKind};
use crate::expenses::application::{ExpenseRepository, VendorRepository};
use crate::leasing::application::{LeaseRepository, TenantRepository};
use crate::properties::application::PropertyRepository;
use crate::shared::{ExpenseId, LeaseId, PropertyId, TenantId, UnitId, VendorId};

/// Whether the record a document link names is on file.
pub trait LinkedEntityLookup {
    fn exists(&self, link: DocumentLink) -> Result<bool, AppError>;
}

pub struct RepositoryLinkedEntities<'a> {
    pub properties: &'a dyn PropertyRepository,
    pub leases: &'a dyn LeaseRepository,
    pub tenants: &'a dyn TenantRepository,
    pub expenses: &'a dyn ExpenseRepository,
    pub vendors: &'a dyn VendorRepository,
}

impl LinkedEntityLookup for RepositoryLinkedEntities<'_> {
    fn exists(&self, link: DocumentLink) -> Result<bool, AppError> {
        let id = link.entity_id;
        Ok(match link.kind {
            EntityKind::Property => self.properties.get(PropertyId::from_raw(id))?.is_some(),
            EntityKind::Unit => self
                .properties
                .property_with_unit(UnitId::from_raw(id))?
                .is_some(),
            EntityKind::Lease => self.leases.get(LeaseId::from_raw(id))?.is_some(),
            EntityKind::Tenant => self.tenants.get(TenantId::from_raw(id))?.is_some(),
            EntityKind::Expense => self.expenses.get(ExpenseId::from_raw(id))?.is_some(),
            EntityKind::Vendor => self.vendors.get(VendorId::from_raw(id))?.is_some(),
        })
    }
}
