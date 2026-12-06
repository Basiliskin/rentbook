use crate::billing::domain::LeaseLedger;
use crate::shared::LeaseId;

pub trait LeaseLedgerRepository {
    fn get(&self, lease_id: LeaseId) -> Option<LeaseLedger>;
    fn save(&mut self, ledger: LeaseLedger);
}
