use crate::application::AppError;
use crate::shared::{LeaseId, RentPeriod};

use super::ports::LeaseLedgerRepository;

/// Read-only view of which rent periods Billing has already charged a lease for.
pub trait LastPostedRentPeriodQuery {
    fn last_posted_period(&self, lease_id: LeaseId) -> Result<Option<RentPeriod>, AppError>;
}

pub struct LedgerLastPostedRentPeriod<'a>(pub &'a dyn LeaseLedgerRepository);

impl LastPostedRentPeriodQuery for LedgerLastPostedRentPeriod<'_> {
    fn last_posted_period(&self, lease_id: LeaseId) -> Result<Option<RentPeriod>, AppError> {
        Ok(self
            .0
            .get(lease_id)?
            .and_then(|ledger| ledger.last_posted_rent_period()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::date;

    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLedgers};
    use crate::billing::application::LedgerRepositoryError;
    use crate::billing::domain::{LeaseLedger, PostOutcome};
    use crate::shared::{Currency, Money};

    #[derive(Default)]
    struct Ledgers(BTreeMap<LeaseId, LeaseLedger>);

    impl LeaseLedgerRepository for Ledgers {
        fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
            Ok(self.0.get(&lease_id).cloned())
        }

        fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError> {
            self.0.insert(ledger.lease_id(), ledger);
            Ok(())
        }

        fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
            Ok(self.0.values().cloned().collect())
        }
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    fn post(ledger: &mut LeaseLedger, month: &str) {
        let rent = Money::new(5_000, ils(), ils()).unwrap();
        let outcome = ledger
            .post_rent_charge(period(month), date!(2026 - 01 - 01), rent)
            .unwrap();
        assert!(matches!(outcome, PostOutcome::Posted(_)));
    }

    #[test]
    fn lease_without_a_ledger_has_no_posted_period() {
        let ledgers = Ledgers::default();
        let query = LedgerLastPostedRentPeriod(&ledgers);

        assert_eq!(query.last_posted_period(LeaseId::from_raw(7)), Ok(None));
    }

    #[test]
    fn ledger_with_only_an_opening_balance_has_no_posted_period() {
        let lease_id = LeaseId::from_raw(1);
        let mut ledger = LeaseLedger::new(lease_id, ils());
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), Money::zero(ils()), None)
            .unwrap();
        let mut ledgers = Ledgers::default();
        ledgers.save(ledger).unwrap();

        let query = LedgerLastPostedRentPeriod(&ledgers);

        assert_eq!(query.last_posted_period(lease_id), Ok(None));
    }

    #[test]
    fn returns_the_latest_charged_period_through_the_port() {
        let lease_id = LeaseId::from_raw(1);
        let mut ledger = LeaseLedger::new(lease_id, ils());
        post(&mut ledger, "2026-02");
        post(&mut ledger, "2026-04");
        post(&mut ledger, "2026-03");
        let mut ledgers = Ledgers::default();
        ledgers.save(ledger).unwrap();
        ledgers
            .save(LeaseLedger::new(LeaseId::from_raw(2), ils()))
            .unwrap();

        let query: &dyn LastPostedRentPeriodQuery = &LedgerLastPostedRentPeriod(&ledgers);

        assert_eq!(
            query.last_posted_period(lease_id),
            Ok(Some(period("2026-04")))
        );
        assert_eq!(query.last_posted_period(LeaseId::from_raw(2)), Ok(None));
    }

    #[test]
    fn storage_fault_is_reported_not_read_as_nothing_posted() {
        let query = LedgerLastPostedRentPeriod(&BrokenLedgers);

        assert_eq!(
            query.last_posted_period(LeaseId::from_raw(1)),
            Err(storage_fault())
        );
    }
}
