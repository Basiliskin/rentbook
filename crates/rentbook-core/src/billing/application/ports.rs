use thiserror::Error;

use crate::billing::domain::LeaseLedger;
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
