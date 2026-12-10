use thiserror::Error;

use crate::billing::domain::{LeaseLedger, LeaseTracking};
use crate::shared::LeaseId;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LedgerRepositoryError {
    #[error("ledger storage failed: {0}")]
    Storage(String),
}

pub trait LeaseLedgerRepository {
    fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError>;
    fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError>;
    /// Every ledger, ordered by `LeaseId`, including ledgers saved earlier in the current unit of
    /// work.
    fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LeaseTrackingRepositoryError {
    #[error("lease tracking storage failed: {0}")]
    Storage(String),
}

/// Billing's per-lease tracking record, kept only until the lease's ledger has its first entry.
pub trait LeaseTrackingRepository {
    fn get(&self, lease_id: LeaseId)
        -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError>;
    fn put(
        &mut self,
        lease_id: LeaseId,
        tracking: LeaseTracking,
    ) -> Result<(), LeaseTrackingRepositoryError>;
    fn remove(&mut self, lease_id: LeaseId) -> Result<(), LeaseTrackingRepositoryError>;
    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError>;
}
