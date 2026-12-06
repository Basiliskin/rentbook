use crate::billing::domain::LeaseLedger;
use crate::shared::LeaseId;

pub trait LeaseLedgerRepository {
    fn get(&self, lease_id: LeaseId) -> Option<LeaseLedger>;
    fn save(&mut self, ledger: LeaseLedger);
    /// Every ledger, ordered by `LeaseId`, including ledgers saved earlier in the current unit of
    /// work.
    fn all(&self) -> Vec<LeaseLedger>;
}
