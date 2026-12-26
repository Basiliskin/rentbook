use thiserror::Error;
use time::Date;

use crate::billing::domain::{DepositAccount, DepositEntryId, LeaseLedger, LeaseTracking};
use crate::shared::{DocumentId, LeaseId, Money};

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
    /// Read-only: every Pending record as its lease, tracking start and opening balance, ordered
    /// by `LeaseId`, including records put or removed earlier in the current unit of work. Held
    /// records are never listed.
    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DepositAccountRepositoryError {
    #[error("deposit storage failed: {0}")]
    Storage(String),
}

pub trait DepositAccountRepository {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<DepositAccount>, DepositAccountRepositoryError>;
    fn save(&mut self, account: DepositAccount) -> Result<(), DepositAccountRepositoryError>;
    /// Stores the Documents that prove a Deduction, beside its append-only entry. Adding one
    /// again changes nothing.
    fn add_evidence(
        &mut self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
        documents: &[DocumentId],
    ) -> Result<(), DepositAccountRepositoryError>;
    /// The Documents that prove one Deduction, ordered by `DocumentId`.
    fn evidence_of(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
    ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError>;
    /// Every Deduction the Document proves, on any lease, undone ones included.
    fn deductions_proved_by(
        &self,
        document: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError>;
    /// Every Document that proves at least one Deduction not undone, on any lease, each once and
    /// ordered by `DocumentId`.
    fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError>;
    /// Forgets a deleted Document as evidence of every Deduction, so a later Document reusing its
    /// id proves nothing.
    fn remove_evidence(
        &mut self,
        document: DocumentId,
    ) -> Result<(), DepositAccountRepositoryError>;
}
