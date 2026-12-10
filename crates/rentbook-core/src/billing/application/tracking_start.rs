use time::Date;

use crate::application::AppError;
use crate::billing::domain::{BillingError, LeaseLedger, LeaseTracking};
use crate::shared::{LeaseId, Money};

use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository};

/// Writes a lease's Pending opening balance as the ledger's first entry and drops the record,
/// so the ledger alone carries the tracking start from then on. Any other record is left as is.
pub fn apply_pending_opening_balance(
    ledger: &mut LeaseLedger,
    tracking: &mut dyn LeaseTrackingRepository,
    lease_id: LeaseId,
) -> Result<(), AppError> {
    if let Some(LeaseTracking::Pending {
        tracking_start,
        opening_balance,
    }) = tracking.get(lease_id)?
    {
        ledger.post_opening_balance(tracking_start, opening_balance, None)?;
        tracking.remove(lease_id)?;
    }
    Ok(())
}

/// Gives a Held lease its tracking start and opening balance (INV-B10: once, before the
/// ledger has any entry).
pub fn set_tracking_start(
    tracking: &mut dyn LeaseTrackingRepository,
    ledgers: &dyn LeaseLedgerRepository,
    lease_id: LeaseId,
    term_start: Date,
    tracking_start: Date,
    opening_balance: Money,
    today: Date,
) -> Result<(), AppError> {
    let held = tracking.get(lease_id)? == Some(LeaseTracking::Held);
    let ledger_empty = ledgers
        .get(lease_id)?
        .is_none_or(|ledger| ledger.entries().is_empty());
    if !held || !ledger_empty {
        return Err(BillingError::TrackingStartAlreadySet.into());
    }
    let pending = LeaseTracking::pending(term_start, tracking_start, opening_balance, today)?;
    tracking.put(lease_id, pending)?;
    Ok(())
}

/// Records the tracking start and opening balance entered with a new lease.
pub fn record_new_lease_tracking(
    tracking: &mut dyn LeaseTrackingRepository,
    lease_id: LeaseId,
    term_start: Date,
    tracking_start: Date,
    opening_balance: Money,
    today: Date,
) -> Result<(), AppError> {
    if tracking.get(lease_id)?.is_some() {
        return Err(BillingError::TrackingStartAlreadySet.into());
    }
    let pending = LeaseTracking::pending(term_start, tracking_start, opening_balance, today)?;
    tracking.put(lease_id, pending)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::application::InMemoryUnitOfWork;
    use crate::billing::application::fake_tracking::FakeLeaseTracking;
    use crate::shared::Currency;

    const TERM_START: Date = date!(2025 - 01 - 01);
    const TODAY: Date = date!(2026 - 12 - 10);

    fn lease_id() -> LeaseId {
        LeaseId::from_raw(1)
    }

    fn shekels(minor: i64) -> Money {
        let ils = Currency::new("ILS").unwrap();
        Money::new(minor, ils, ils).unwrap()
    }

    fn set_in(
        uow: &mut InMemoryUnitOfWork,
        tracking: &mut FakeLeaseTracking,
        tracking_start: Date,
    ) -> Result<(), AppError> {
        uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                set_tracking_start(
                    tracking,
                    &*ledgers,
                    lease_id(),
                    TERM_START,
                    tracking_start,
                    shekels(-30_000),
                    TODAY,
                )?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
    }

    fn save_ledger_with_opening_balance(uow: &mut InMemoryUnitOfWork) {
        uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                let mut ledger = LeaseLedger::new(lease_id(), shekels(0).currency());
                ledger.post_opening_balance(TERM_START, shekels(0), None)?;
                ledgers.save(ledger)?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
    }

    fn already_set() -> Result<(), AppError> {
        Err(BillingError::TrackingStartAlreadySet.into())
    }

    #[test]
    fn inv_b10_tracking_start_set_only_once() {
        let mut uow = InMemoryUnitOfWork::new();
        let mut tracking = FakeLeaseTracking::holding([lease_id()]);
        let start = date!(2026 - 06 - 01);

        assert_eq!(set_in(&mut uow, &mut tracking, start), Ok(()));
        assert_eq!(
            tracking.get(lease_id()),
            Ok(Some(LeaseTracking::Pending {
                tracking_start: start,
                opening_balance: shekels(-30_000),
            }))
        );
        assert_eq!(set_in(&mut uow, &mut tracking, start), already_set());
    }

    #[test]
    fn inv_b10_lease_with_no_record_or_a_started_ledger_is_refused() {
        let mut uow = InMemoryUnitOfWork::new();
        let mut no_record = FakeLeaseTracking::default();
        assert_eq!(set_in(&mut uow, &mut no_record, TODAY), already_set());
        assert_eq!(no_record.get(lease_id()), Ok(None));

        save_ledger_with_opening_balance(&mut uow);
        let mut held = FakeLeaseTracking::holding([lease_id()]);
        assert_eq!(set_in(&mut uow, &mut held, TODAY), already_set());
        assert_eq!(held.get(lease_id()), Ok(Some(LeaseTracking::Held)));
    }

    #[test]
    fn tracking_start_from_term_start_through_today_is_accepted() {
        for start in [TERM_START, TODAY] {
            let mut tracking = FakeLeaseTracking::holding([lease_id()]);
            assert_eq!(
                set_in(&mut InMemoryUnitOfWork::new(), &mut tracking, start),
                Ok(())
            );
        }
    }

    #[test]
    fn tracking_start_before_term_start_or_in_the_future_is_refused_and_stays_held() {
        for (start, refusal) in [
            (
                date!(2024 - 12 - 31),
                BillingError::TrackingStartBeforeTermStart,
            ),
            (date!(2026 - 12 - 11), BillingError::TrackingStartInFuture),
        ] {
            let mut tracking = FakeLeaseTracking::holding([lease_id()]);
            assert_eq!(
                set_in(&mut InMemoryUnitOfWork::new(), &mut tracking, start),
                Err(refusal.into())
            );
            assert_eq!(tracking.get(lease_id()), Ok(Some(LeaseTracking::Held)));
        }
    }

    #[test]
    fn new_lease_tracking_is_recorded_pending_once() {
        let mut tracking = FakeLeaseTracking::default();
        let record = |tracking: &mut FakeLeaseTracking| {
            record_new_lease_tracking(
                tracking,
                lease_id(),
                TERM_START,
                TERM_START,
                shekels(120_000),
                TODAY,
            )
        };

        assert_eq!(record(&mut tracking), Ok(()));
        assert_eq!(
            tracking.get(lease_id()),
            Ok(Some(LeaseTracking::Pending {
                tracking_start: TERM_START,
                opening_balance: shekels(120_000),
            }))
        );
        assert_eq!(record(&mut tracking), already_set());
    }

    #[test]
    fn applying_leaves_a_held_lease_and_its_ledger_untouched() {
        let mut tracking = FakeLeaseTracking::holding([lease_id()]);
        let mut ledger = LeaseLedger::new(lease_id(), shekels(0).currency());

        assert_eq!(
            apply_pending_opening_balance(&mut ledger, &mut tracking, lease_id()),
            Ok(())
        );

        assert!(ledger.entries().is_empty());
        assert_eq!(tracking.get(lease_id()), Ok(Some(LeaseTracking::Held)));
    }
}
