use crate::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use crate::billing::domain::LeaseLedger;
use crate::leasing::application::{LeaseRepository, LeaseRepositoryError};
use crate::leasing::domain::Lease;
use crate::shared::{LeaseId, UnitId};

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
