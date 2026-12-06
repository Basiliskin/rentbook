use crate::application::AppError;
use crate::billing::domain::BillingError;
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{Clock, LeaseId, LedgerEntryId, Money};

use super::ports::LeaseLedgerRepository;

/// Writes off debt on a lease, dated today. Only an Ended lease may be written off, and a
/// lease with no ledger owes nothing. The ledger is saved only when the WriteOff is posted.
pub fn write_off(
    terms: &dyn LeaseTermsQuery,
    ledgers: &mut dyn LeaseLedgerRepository,
    clock: &dyn Clock,
    lease_id: LeaseId,
    amount: Money,
    reason: &str,
) -> Result<LedgerEntryId, AppError> {
    let standing = terms
        .lease_standing(lease_id)
        .ok_or(AppError::LeaseNotFound(lease_id))?;
    let mut ledger = ledgers
        .get(lease_id)
        .ok_or(AppError::Billing(BillingError::NoOpenCharge))?;
    let entry = ledger.post_write_off(standing.ended, amount, reason, clock.today())?;
    ledgers.save(ledger);
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::date;
    use time::Date;

    use super::*;
    use crate::billing::domain::{EntryKind, LeaseLedger};
    use crate::leasing::application::{LeaseStanding, LeaseToPost};
    use crate::shared::{Currency, FixedClock, RentPeriod};

    const TODAY: Date = date!(2026 - 12 - 06);
    const REASON: &str = "tenant left the country";

    struct Terms(Vec<LeaseStanding>);

    impl LeaseTermsQuery for Terms {
        fn leases_to_post(&self, _today: Date) -> Vec<LeaseToPost> {
            Vec::new()
        }

        fn lease_standing(&self, lease_id: LeaseId) -> Option<LeaseStanding> {
            self.0
                .iter()
                .find(|standing| standing.lease_id == lease_id)
                .cloned()
        }
    }

    #[derive(Default)]
    struct Ledgers {
        stored: BTreeMap<LeaseId, LeaseLedger>,
        saves: usize,
    }

    impl LeaseLedgerRepository for Ledgers {
        fn get(&self, lease_id: LeaseId) -> Option<LeaseLedger> {
            self.stored.get(&lease_id).cloned()
        }

        fn save(&mut self, ledger: LeaseLedger) {
            self.saves += 1;
            self.stored.insert(ledger.lease_id(), ledger);
        }

        fn all(&self) -> Vec<LeaseLedger> {
            self.stored.values().cloned().collect()
        }
    }

    fn lease_id() -> LeaseId {
        LeaseId::from_raw(1)
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn terms(ended: bool) -> Terms {
        Terms(vec![LeaseStanding {
            lease_id: lease_id(),
            due_day: 1,
            ended,
        }])
    }

    fn ledgers_owing_two_months() -> Ledgers {
        let mut ledger = LeaseLedger::new(lease_id(), ils());
        for (month, due) in [
            ("2026-03", date!(2026 - 03 - 01)),
            ("2026-04", date!(2026 - 04 - 01)),
        ] {
            ledger
                .post_rent_charge(RentPeriod::parse(month).unwrap(), due, shekels(450_000))
                .unwrap();
        }
        let mut ledgers = Ledgers::default();
        ledgers.stored.insert(lease_id(), ledger);
        ledgers
    }

    fn write_off_with(
        terms: &Terms,
        ledgers: &mut Ledgers,
        lease_id: LeaseId,
        amount: Money,
    ) -> Result<LedgerEntryId, AppError> {
        write_off(
            terms,
            ledgers,
            &FixedClock::new(TODAY),
            lease_id,
            amount,
            REASON,
        )
    }

    fn assert_store_unchanged(ledgers: &Ledgers) {
        let stored = ledgers.get(lease_id()).unwrap();
        assert_eq!(stored.entries().len(), 2);
        assert_eq!(stored.allocations().len(), 0);
        assert_eq!(ledgers.saves, 0);
    }

    #[test]
    fn inv_b9_write_off_use_case_rejected_on_active_lease() {
        let mut ledgers = ledgers_owing_two_months();

        let result = write_off_with(&terms(false), &mut ledgers, lease_id(), shekels(450_000));

        assert_eq!(result, Err(AppError::Billing(BillingError::LeaseNotEnded)));
        assert_store_unchanged(&ledgers);
    }

    #[test]
    fn inv_b9_write_off_use_case_writes_off_full_outstanding_on_ended_lease() {
        let mut ledgers = ledgers_owing_two_months();
        let credit_before = ledgers.get(lease_id()).unwrap().credit().unwrap();

        let written_off =
            write_off_with(&terms(true), &mut ledgers, lease_id(), shekels(900_000)).unwrap();

        let stored = ledgers.get(lease_id()).unwrap();
        assert_eq!(ledgers.saves, 1);
        assert_eq!(stored.total_outstanding(), Ok(shekels(0)));
        assert_eq!(stored.credit(), Ok(credit_before));
        let entry = stored
            .entries()
            .iter()
            .find(|entry| entry.id() == written_off)
            .unwrap();
        assert_eq!(entry.kind(), EntryKind::WriteOff);
        assert_eq!(entry.date(), TODAY);
        assert_eq!(entry.note(), Some(REASON));
    }

    #[test]
    fn unknown_lease_is_not_found() {
        let mut ledgers = ledgers_owing_two_months();
        let unknown = LeaseId::from_raw(42);

        let result = write_off_with(&terms(true), &mut ledgers, unknown, shekels(450_000));

        assert_eq!(result, Err(AppError::LeaseNotFound(unknown)));
        assert_store_unchanged(&ledgers);
    }

    #[test]
    fn ended_lease_without_a_ledger_has_no_open_charge() {
        let mut ledgers = Ledgers::default();

        let result = write_off_with(&terms(true), &mut ledgers, lease_id(), shekels(450_000));

        assert_eq!(result, Err(AppError::Billing(BillingError::NoOpenCharge)));
        assert!(ledgers.get(lease_id()).is_none());
        assert_eq!(ledgers.saves, 0);
    }

    #[test]
    fn write_off_above_outstanding_leaves_the_stored_ledger_unchanged() {
        let mut ledgers = ledgers_owing_two_months();

        let result = write_off_with(&terms(true), &mut ledgers, lease_id(), shekels(900_001));

        assert_eq!(
            result,
            Err(AppError::Billing(BillingError::ExceedsOutstanding {
                amount: shekels(900_001),
                outstanding: shekels(900_000),
            }))
        );
        assert_store_unchanged(&ledgers);
    }
}
