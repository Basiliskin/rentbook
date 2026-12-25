use crate::application::AppError;
use crate::billing::domain::{LeaseLedger, LeaseTracking, PostOutcome};
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::Clock;

use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository};
use super::tracking_start::apply_pending_opening_balance;

/// Posts one rent charge per billable period of every lease the terms query lists, creating a
/// lease's ledger on its first post. Held leases are skipped (INV-B11); a Pending opening
/// balance becomes the ledger's first entry. Periods that start before the ledger's tracking
/// start are skipped. Returns how many charges were newly posted; running it again posts
/// nothing twice.
pub fn post_due_rent(
    terms: &dyn LeaseTermsQuery,
    ledgers: &mut dyn LeaseLedgerRepository,
    tracking: &mut dyn LeaseTrackingRepository,
    clock: &dyn Clock,
) -> Result<usize, AppError> {
    let mut posted = 0;
    for lease in terms.leases_to_post(clock.today())? {
        if tracking.get(lease.lease_id)? == Some(LeaseTracking::Held) {
            continue;
        }
        let mut ledger = ledgers
            .get(lease.lease_id)?
            .unwrap_or_else(|| LeaseLedger::new(lease.lease_id, lease.currency));
        apply_pending_opening_balance(&mut ledger, tracking, lease.lease_id)?;
        let tracking_start = ledger.tracking_start();
        for (period, rent) in lease.rents {
            if tracking_start.is_some_and(|start| period.first_day() < start) {
                continue;
            }
            let due = period.due_date(lease.due_day)?;
            if let PostOutcome::Posted(_) = ledger.post_rent_charge(period, due, rent)? {
                posted += 1;
            }
        }
        ledgers.save(ledger)?;
    }
    Ok(posted)
}

#[cfg(test)]
mod tests {
    use time::macros::date;
    use time::Date;

    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLeases, BrokenLedgers};
    use crate::application::contract::{InMemoryTenants, KnownUnits};
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::billing::application::fake_tracking::FakeLeaseTracking;
    use crate::billing::application::{arrears, set_tracking_start, LedgerLastPostedRentPeriod};
    use crate::billing::domain::{EntryKind, LeaseTracking};
    use crate::leasing::application::{
        activate_due_leases, change_rent, draft_lease, end_lease, sign_lease, RepositoryLeaseTerms,
    };
    use crate::leasing::domain::NewLease;
    use crate::shared::{
        Currency, DateRange, FixedClock, LeaseId, LedgerEntryId, Money, RentPeriod, TenantId,
        UnitId,
    };

    fn lease_id() -> LeaseId {
        LeaseId::from_raw(1)
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn usd() -> Currency {
        Currency::new("USD").unwrap()
    }

    fn money(minor: i64, currency: Currency) -> Money {
        Money::new(minor, currency, currency).unwrap()
    }

    fn shekels(minor: i64) -> Money {
        money(minor, ils())
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    struct Setup {
        start: Date,
        end: Date,
        rent: Money,
        due_day: u8,
    }

    impl Setup {
        fn new(start: Date, end: Date) -> Self {
            Self {
                start,
                end,
                rent: shekels(450_000),
                due_day: 1,
            }
        }

        fn active(self) -> InMemoryUnitOfWork {
            let mut uow = InMemoryUnitOfWork::new();
            self.activate_in(&mut uow, lease_id(), UnitId::from_raw(10));
            uow
        }

        fn activate_in(self, uow: &mut InMemoryUnitOfWork, id: LeaseId, unit_id: UnitId) {
            uow.run(
                |tx| {
                    let (leases, _) = tx.parts();
                    let tenant_id = TenantId::from_raw(100);
                    draft_lease(
                        leases,
                        &KnownUnits::new([unit_id]),
                        &InMemoryTenants::with_ids([tenant_id]),
                        NewLease {
                            id,
                            unit_id,
                            tenant_ids: vec![tenant_id],
                            term: DateRange::new(self.start, self.end).unwrap(),
                            rent: self.rent,
                            due_day: self.due_day,
                            deposit: self.rent,
                            notice_days: None,
                        },
                    )?;
                    sign_lease(leases, id, self.start)?;
                    let events = activate_due_leases(leases, &FixedClock::new(self.start))?.events;
                    Ok(((), events))
                },
                &[],
            )
            .unwrap();
        }
    }

    fn post_in(
        tx: &mut dyn UnitOfWorkTransaction,
        tracking: &mut FakeLeaseTracking,
        today: Date,
    ) -> Result<usize, AppError> {
        let (leases, ledgers) = tx.parts();
        post_due_rent(
            &RepositoryLeaseTerms(leases),
            ledgers,
            tracking,
            &FixedClock::new(today),
        )
    }

    fn post(uow: &mut InMemoryUnitOfWork, today: Date) -> Result<usize, AppError> {
        post_tracked(uow, &mut FakeLeaseTracking::default(), today)
    }

    fn post_tracked(
        uow: &mut InMemoryUnitOfWork,
        tracking: &mut FakeLeaseTracking,
        today: Date,
    ) -> Result<usize, AppError> {
        uow.run(
            |tx| Ok((post_in(tx, tracking, today)?, Vec::<()>::new())),
            &[],
        )
    }

    fn open_with_balance(uow: &mut InMemoryUnitOfWork, date: Date, amount: Money) {
        uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                let mut ledger = LeaseLedger::new(lease_id(), amount.currency());
                ledger.post_opening_balance(date, amount, None)?;
                ledgers.save(ledger)?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
    }

    fn charged_periods(uow: &InMemoryUnitOfWork) -> Vec<RentPeriod> {
        uow.ledger(lease_id())
            .map(|ledger| {
                ledger
                    .entries()
                    .iter()
                    .filter(|entry| entry.kind() == EntryKind::RentCharge)
                    .filter_map(|entry| entry.period())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pending(tracking_start: Date, opening_balance: Money) -> LeaseTracking {
        LeaseTracking::Pending {
            tracking_start,
            opening_balance,
        }
    }

    fn entry_kinds_and_periods(uow: &InMemoryUnitOfWork) -> Vec<(EntryKind, Option<RentPeriod>)> {
        uow.ledger(lease_id())
            .unwrap()
            .entries()
            .iter()
            .map(|entry| (entry.kind(), entry.period()))
            .collect()
    }

    #[test]
    fn inv_b11_held_lease_posts_no_rent() {
        let setup = || Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28));
        let mut uow = setup().active();
        let billed = LeaseId::from_raw(2);
        setup().activate_in(&mut uow, billed, UnitId::from_raw(11));
        let mut tracking = FakeLeaseTracking::holding([lease_id()]);

        assert_eq!(
            post_tracked(&mut uow, &mut tracking, date!(2026 - 05 - 10)),
            Ok(3)
        );

        assert!(uow.ledger(lease_id()).is_none());
        assert_eq!(uow.ledger(billed).unwrap().entries().len(), 3);
        assert_eq!(tracking.get(lease_id()), Ok(Some(LeaseTracking::Held)));
    }

    #[test]
    fn inv_b2_posting_twice_after_a_pending_opening_balance_writes_it_once() {
        let mut uow = Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28)).active();
        let mut tracking = FakeLeaseTracking::default();
        tracking
            .put(lease_id(), pending(date!(2026 - 04 - 01), shekels(70_000)))
            .unwrap();
        let today = date!(2026 - 05 - 10);

        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(2));
        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(0));

        assert_eq!(tracking.get(lease_id()), Ok(None));
        assert_eq!(
            entry_kinds_and_periods(&uow),
            vec![
                (EntryKind::OpeningBalance, None),
                (EntryKind::RentCharge, Some(period("2026-04"))),
                (EntryKind::RentCharge, Some(period("2026-05"))),
            ]
        );
    }

    #[test]
    fn lease_started_two_years_ago_with_pending_opening_balance_zero_posts_no_past_rent_or_arrears()
    {
        let mut setup = Setup::new(date!(2024 - 12 - 01), date!(2027 - 11 - 30));
        setup.due_day = 15;
        let mut uow = setup.active();
        let today = date!(2026 - 12 - 10);
        let tracking_start = RentPeriod::of(today).unwrap().first_day();
        let mut tracking = FakeLeaseTracking::default();
        tracking
            .put(lease_id(), pending(tracking_start, shekels(0)))
            .unwrap();

        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(1));

        let ledger = uow.ledger(lease_id()).unwrap();
        let entries: Vec<_> = ledger
            .entries()
            .iter()
            .map(|entry| {
                (
                    entry.kind(),
                    entry.date(),
                    entry.signed_amount(),
                    entry.period(),
                )
            })
            .collect();
        assert_eq!(
            entries,
            vec![
                (EntryKind::OpeningBalance, tracking_start, shekels(0), None),
                (
                    EntryKind::RentCharge,
                    date!(2026 - 12 - 15),
                    shekels(450_000),
                    Some(period("2026-12"))
                ),
            ]
        );
        let rows = uow
            .run(
                |tx| {
                    let (leases, ledgers) = tx.parts();
                    let rows = arrears(
                        &RepositoryLeaseTerms(leases),
                        &*ledgers,
                        &tracking,
                        &FixedClock::new(today),
                    )?
                    .arrears;
                    Ok((rows, Vec::<()>::new()))
                },
                &[],
            )
            .unwrap();
        assert!(rows.iter().all(|row| row.lease_id != lease_id()));

        assert_eq!(tracking.get(lease_id()), Ok(None));
        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(0));
        assert_eq!(charged_periods(&uow), vec![period("2026-12")]);
        assert_eq!(
            uow.ledger(lease_id()).unwrap().tracking_start(),
            Some(tracking_start)
        );
    }

    #[test]
    fn ended_held_lease_posts_from_its_tracking_start_to_its_actual_end_once_set() {
        let term_start = date!(2026 - 03 - 01);
        let mut uow = Setup::new(term_start, date!(2027 - 02 - 28)).active();
        uow.run(
            |tx| {
                let (leases, _) = tx.parts();
                Ok(((), end_lease(leases, lease_id(), date!(2026 - 07 - 20))?))
            },
            &[],
        )
        .unwrap();
        let mut tracking = FakeLeaseTracking::holding([lease_id()]);
        let today = date!(2026 - 11 - 10);
        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(0));
        assert!(uow.ledger(lease_id()).is_none());

        uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                set_tracking_start(
                    &mut tracking,
                    &*ledgers,
                    lease_id(),
                    term_start,
                    date!(2026 - 05 - 01),
                    shekels(0),
                    today,
                )?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

        assert_eq!(post_tracked(&mut uow, &mut tracking, today), Ok(3));
        assert_eq!(
            charged_periods(&uow),
            vec![period("2026-05"), period("2026-06"), period("2026-07")]
        );
    }

    #[test]
    fn posting_rent_twice_creates_exactly_one_charge() {
        let mut uow = Setup::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).active();

        assert_eq!(post(&mut uow, date!(2026 - 05 - 10)), Ok(3));
        assert_eq!(post(&mut uow, date!(2026 - 05 - 10)), Ok(0));

        assert_eq!(
            charged_periods(&uow),
            vec![period("2026-03"), period("2026-04"), period("2026-05")]
        );
    }

    #[test]
    fn lease_started_two_years_ago_with_opening_balance_zero_posts_no_past_rent() {
        let mut uow = Setup::new(date!(2024 - 12 - 01), date!(2027 - 11 - 30)).active();
        let opening = date!(2026 - 12 - 01);
        open_with_balance(&mut uow, opening, shekels(0));

        assert_eq!(post(&mut uow, date!(2026 - 12 - 10)), Ok(1));

        let charged = charged_periods(&uow);
        assert!(charged.iter().all(|p| p.first_day() >= opening));
        assert_eq!(charged, vec![period("2026-12")]);
        assert_eq!(uow.ledger(lease_id()).unwrap().balance(), shekels(450_000));
    }

    #[test]
    fn month_containing_a_mid_month_tracking_start_is_not_billed() {
        let mut uow = Setup::new(date!(2025 - 01 - 01), date!(2027 - 12 - 31)).active();
        open_with_balance(&mut uow, date!(2026 - 11 - 15), shekels(120_000));

        post(&mut uow, date!(2026 - 12 - 10)).unwrap();

        assert_eq!(charged_periods(&uow), vec![period("2026-12")]);
    }

    #[test]
    fn lease_without_opening_balance_bills_from_its_start_period() {
        let start = date!(2026 - 03 - 15);
        let mut uow = Setup::new(start, date!(2027 - 03 - 14)).active();

        post(&mut uow, date!(2026 - 04 - 02)).unwrap();

        assert_eq!(
            charged_periods(&uow).first(),
            Some(&RentPeriod::of(start).unwrap())
        );
    }

    #[test]
    fn early_termination_stops_posting_after_actual_end_period() {
        let mut uow = Setup::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).active();
        post(&mut uow, date!(2026 - 06 - 10)).unwrap();
        let actual_end = date!(2026 - 07 - 20);
        uow.run(
            |tx| {
                let (leases, _) = tx.parts();
                Ok(((), end_lease(leases, lease_id(), actual_end)?))
            },
            &[],
        )
        .unwrap();

        assert_eq!(post(&mut uow, date!(2026 - 07 - 25)), Ok(1));
        assert_eq!(post(&mut uow, date!(2026 - 11 - 10)), Ok(0));
        assert_eq!(post(&mut uow, date!(2027 - 02 - 01)), Ok(0));

        assert_eq!(
            charged_periods(&uow).into_iter().max(),
            Some(RentPeriod::of(actual_end).unwrap())
        );
    }

    #[test]
    fn holdover_lease_is_billed_through_today_once_per_month() {
        let mut uow = Setup::new(date!(2025 - 01 - 01), date!(2025 - 12 - 31)).active();

        post(&mut uow, date!(2026 - 03 - 31)).unwrap();
        assert_eq!(
            charged_periods(&uow).last(),
            Some(&RentPeriod::of(date!(2026 - 03 - 31)).unwrap())
        );
        let before = charged_periods(&uow).len();

        assert_eq!(post(&mut uow, date!(2026 - 04 - 01)), Ok(1));
        assert_eq!(post(&mut uow, date!(2026 - 04 - 01)), Ok(0));
        assert_eq!(charged_periods(&uow).len(), before + 1);
        assert_eq!(charged_periods(&uow).last(), Some(&period("2026-04")));
    }

    #[test]
    fn charges_carry_the_rent_in_effect_and_the_due_date() {
        let mut setup = Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28));
        setup.due_day = 5;
        let mut uow = setup.active();
        post(&mut uow, date!(2026 - 03 - 10)).unwrap();
        uow.run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                let last_posted = LedgerLastPostedRentPeriod(&*ledgers);
                let events = change_rent(
                    leases,
                    &last_posted,
                    lease_id(),
                    period("2026-04"),
                    shekels(480_000),
                )?;
                Ok(((), events))
            },
            &[],
        )
        .unwrap();

        post(&mut uow, date!(2026 - 04 - 10)).unwrap();

        let charges: Vec<(Date, Money)> = uow
            .ledger(lease_id())
            .unwrap()
            .entries()
            .iter()
            .filter(|entry| entry.kind() == EntryKind::RentCharge)
            .map(|entry| (entry.date(), entry.signed_amount()))
            .collect();
        assert_eq!(
            charges,
            vec![
                (date!(2026 - 03 - 05), shekels(450_000)),
                (date!(2026 - 04 - 05), shekels(480_000)),
            ]
        );
    }

    #[test]
    fn first_post_creates_the_ledger_in_the_lease_currency() {
        let mut setup = Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28));
        setup.rent = money(150_000, usd());
        let mut uow = setup.active();
        assert!(uow.ledger(lease_id()).is_none());

        assert_eq!(post(&mut uow, date!(2026 - 03 - 10)), Ok(1));

        let ledger = uow.ledger(lease_id()).unwrap();
        assert_eq!(ledger.currency(), usd());
        assert_eq!(ledger.balance(), money(150_000, usd()));
    }

    #[test]
    fn existing_ledger_is_extended_not_replaced() {
        let mut uow = Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28)).active();
        open_with_balance(&mut uow, date!(2026 - 03 - 01), shekels(70_000));

        post(&mut uow, date!(2026 - 03 - 10)).unwrap();

        let ledger = uow.ledger(lease_id()).unwrap();
        assert_eq!(ledger.entries()[0].kind(), EntryKind::OpeningBalance);
        assert_eq!(ledger.tracking_start(), Some(date!(2026 - 03 - 01)));
        assert_eq!(ledger.balance(), shekels(70_000 + 450_000));
    }

    fn record_payment(uow: &mut InMemoryUnitOfWork, date: Date, amount: Money) -> LedgerEntryId {
        uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                let mut ledger = ledgers.get(lease_id())?.unwrap();
                let payment = ledger.record_payment(date, amount, None)?;
                ledgers.save(ledger)?;
                Ok((payment, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap()
    }

    fn rent_charge_for(ledger: &LeaseLedger, month: &str) -> LedgerEntryId {
        ledger
            .entries()
            .iter()
            .find(|entry| {
                entry.kind() == EntryKind::RentCharge && entry.period() == Some(period(month))
            })
            .map(|entry| entry.id())
            .unwrap()
    }

    #[test]
    fn overpayment_leaves_a_credit_that_auto_applies_to_the_next_posted_charge() {
        let mut uow = Setup::new(date!(2026 - 03 - 01), date!(2027 - 02 - 28)).active();
        assert_eq!(post(&mut uow, date!(2026 - 03 - 10)), Ok(1));
        let payment = record_payment(&mut uow, date!(2026 - 03 - 05), shekels(600_000));
        let credit_before = uow.ledger(lease_id()).unwrap().credit().unwrap();
        let records_before = uow.ledger(lease_id()).unwrap().allocations().len();

        assert_eq!(post(&mut uow, date!(2026 - 04 - 10)), Ok(1));

        let ledger = uow.ledger(lease_id()).unwrap();
        let april = rent_charge_for(ledger, "2026-04");
        assert_eq!(credit_before, shekels(150_000));
        assert_eq!(ledger.outstanding(april), Ok(shekels(450_000 - 150_000)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        let applied = &ledger.allocations()[records_before..];
        assert_eq!(applied.len(), 1);
        assert_eq!(applied[0].credit_entry(), payment);
        assert_eq!(applied[0].charge_entry(), april);
        assert_eq!(applied[0].amount(), shekels(150_000));
    }

    #[test]
    fn forced_handler_failure_leaves_no_ledger_created() {
        let mut uow = Setup::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).active();
        let fail =
            |_: &(), _: &mut dyn UnitOfWorkTransaction| Err(AppError::HandlerFailed("boom".into()));

        let result = uow.run(
            |tx| {
                let posted = post_in(tx, &mut FakeLeaseTracking::default(), date!(2026 - 05 - 10))?;
                let (_, ledgers) = tx.parts();
                assert_eq!(posted, 3);
                assert!(ledgers.get(lease_id())?.is_some());
                Ok((posted, vec![()]))
            },
            &[&fail],
        );

        assert_eq!(result, Err(AppError::HandlerFailed("boom".into())));
        assert!(uow.ledger(lease_id()).is_none());
    }

    #[test]
    fn unreadable_leases_fail_posting_and_post_nothing() {
        let mut uow = Setup::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).active();

        let result = uow.run(
            |tx| {
                let (_, ledgers) = tx.parts();
                let posted = post_due_rent(
                    &RepositoryLeaseTerms(&BrokenLeases),
                    ledgers,
                    &mut FakeLeaseTracking::default(),
                    &FixedClock::new(date!(2026 - 05 - 10)),
                )?;
                Ok((posted, Vec::<()>::new()))
            },
            &[],
        );

        assert_eq!(result, Err(storage_fault()));
        assert!(uow.ledger(lease_id()).is_none());
    }

    #[test]
    fn unreadable_ledgers_fail_posting() {
        let mut uow = Setup::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).active();

        let result = uow.run(
            |tx| {
                let (leases, _) = tx.parts();
                let posted = post_due_rent(
                    &RepositoryLeaseTerms(leases),
                    &mut BrokenLedgers,
                    &mut FakeLeaseTracking::default(),
                    &FixedClock::new(date!(2026 - 05 - 10)),
                )?;
                Ok((posted, Vec::<()>::new()))
            },
            &[],
        );

        assert_eq!(result, Err(storage_fault()));
        assert!(uow.ledger(lease_id()).is_none());
    }
}
