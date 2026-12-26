use crate::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError, LeaseLedgerRepository,
    LedgerRepositoryError,
};
use crate::billing::domain::{DepositAccount, DepositEntryId, LeaseLedger};
use crate::expenses::application::{ExpenseRepository, ExpenseRepositoryError};
use crate::expenses::domain::Expense;
use crate::leasing::application::{
    LeaseRepository, LeaseRepositoryError, TenantRepository, TenantRepositoryError,
};
use crate::leasing::domain::{Lease, Tenant};
use crate::properties::application::{
    PropertyRepository, PropertyRepositoryError, UnitLookup, UnitLookupError,
};
use crate::properties::domain::Property;
use crate::shared::{
    DocumentId, ExpenseCategoryId, ExpenseId, LeaseId, PropertyId, TenantId, UnitId, VendorId,
};

use super::AppError;

const FAULT: &str = "disk unplugged";

pub fn storage_fault() -> AppError {
    AppError::Storage(FAULT.into())
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenLeases;

impl LeaseRepository for BrokenLeases {
    fn get(&self, _: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn insert(&mut self, _: Lease) -> Result<(), LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: Lease) -> Result<(), LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn remove(&mut self, _: LeaseId) -> Result<(), LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn leases_on_unit(&self, _: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
        Err(LeaseRepositoryError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenLedgers;

impl LeaseLedgerRepository for BrokenLedgers {
    fn get(&self, _: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
        Err(LedgerRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: LeaseLedger) -> Result<(), LedgerRepositoryError> {
        Err(LedgerRepositoryError::Storage(FAULT.into()))
    }
    fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
        Err(LedgerRepositoryError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenDeposits;

impl DepositAccountRepository for BrokenDeposits {
    fn get(&self, _: LeaseId) -> Result<Option<DepositAccount>, DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: DepositAccount) -> Result<(), DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn add_evidence(
        &mut self,
        _: LeaseId,
        _: DepositEntryId,
        _: &[DocumentId],
    ) -> Result<(), DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn evidence_of(
        &self,
        _: LeaseId,
        _: DepositEntryId,
    ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn deductions_proved_by(
        &self,
        _: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
    fn remove_evidence(&mut self, _: DocumentId) -> Result<(), DepositAccountRepositoryError> {
        Err(DepositAccountRepositoryError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenExpenses;

impl ExpenseRepository for BrokenExpenses {
    fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn get(&self, _: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: &Expense) -> Result<(), ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn remove(&mut self, _: ExpenseId) -> Result<(), ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn names_vendor(&self, _: VendorId) -> Result<bool, ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
    fn names_category(&self, _: ExpenseCategoryId) -> Result<bool, ExpenseRepositoryError> {
        Err(ExpenseRepositoryError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenUnitLookup;

impl UnitLookup for BrokenUnitLookup {
    fn unit_exists(&self, _: UnitId) -> Result<bool, UnitLookupError> {
        Err(UnitLookupError::Storage(FAULT.into()))
    }
    fn unit_property(&self, _: UnitId) -> Result<Option<PropertyId>, UnitLookupError> {
        Err(UnitLookupError::Storage(FAULT.into()))
    }
    fn property_exists(&self, _: PropertyId) -> Result<bool, UnitLookupError> {
        Err(UnitLookupError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenTenants;

impl TenantRepository for BrokenTenants {
    fn get(&self, _: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        Err(TenantRepositoryError::Storage(FAULT.into()))
    }
    fn insert(&mut self, _: Tenant) -> Result<(), TenantRepositoryError> {
        Err(TenantRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: Tenant) -> Result<(), TenantRepositoryError> {
        Err(TenantRepositoryError::Storage(FAULT.into()))
    }
    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        Err(TenantRepositoryError::Storage(FAULT.into()))
    }
    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        Err(TenantRepositoryError::Storage(FAULT.into()))
    }
}

/// Fails every call, as a database that cannot be reached would.
pub struct BrokenProperties;

impl PropertyRepository for BrokenProperties {
    fn get(&self, _: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn insert(&mut self, _: Property) -> Result<(), PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn save(&mut self, _: Property) -> Result<(), PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn property_with_unit(&self, _: UnitId) -> Result<Option<Property>, PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        Err(PropertyRepositoryError::Storage(FAULT.into()))
    }
}
