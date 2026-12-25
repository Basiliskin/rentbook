//! Deposit account cases of the unit-of-work contract, listed in
//! [`unit_of_work_contract!`](crate::unit_of_work_contract).

use time::{Date, Month};

use crate::billing::application::{record_deposit_hold, reverse_deposit_hold, DepositView};
use crate::billing::domain::{
    DepositAccount, DepositAccountParts, DepositEntry, DepositEntryId, DepositHold,
};
use crate::leasing::application::RepositoryLeaseTerms;
use crate::leasing::domain::{Lease, NewLease};
use crate::shared::{Currency, DateRange, LeaseId, Money, TenantId, UnitId};

use super::contract::UnitOfWorkHarness;
use super::{AppError, UnitOfWorkTransaction};

const AGREED: i64 = 900_000;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn day(d: u8) -> Date {
    Date::from_calendar_date(2026, Month::March, d).unwrap()
}

fn lease_id() -> LeaseId {
    LeaseId::from_raw(1)
}

fn signed_lease() -> Lease {
    let mut lease = Lease::draft(NewLease {
        id: lease_id(),
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(
            day(15),
            Date::from_calendar_date(2027, Month::March, 14).unwrap(),
        )
        .unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(AGREED),
        notice_days: None,
    })
    .unwrap();
    lease.sign().unwrap();
    lease
}

fn hold(tx: &mut dyn UnitOfWorkTransaction, minor: i64, on: u8) -> Result<DepositView, AppError> {
    let (deposits, leases) = tx.deposits();
    record_deposit_hold(
        &RepositoryLeaseTerms(leases),
        deposits,
        lease_id(),
        shekels(minor),
        day(on),
        day(20),
    )
}

fn committed_account<H: UnitOfWorkHarness>(harness: &mut H) -> Option<DepositAccount> {
    harness
        .run(
            |tx| Ok((tx.deposits().0.get(lease_id())?, Vec::<()>::new())),
            &[],
        )
        .unwrap()
}

fn with_signed_lease<H: UnitOfWorkHarness>() -> H {
    H::seeded(vec![signed_lease()], Vec::new())
}

fn with_one_hold<H: UnitOfWorkHarness>(minor: i64) -> H {
    let mut harness = with_signed_lease::<H>();
    harness
        .run(|tx| Ok((hold(tx, minor, 1)?, Vec::<()>::new())), &[])
        .expect("seeding a Hold");
    harness
}

fn held_minor(account: &Option<DepositAccount>) -> Option<i64> {
    account
        .as_ref()
        .map(|account| account.held().unwrap().minor())
}

pub fn a_deposit_hold_is_read_in_its_run_and_committed_with_it<H: UnitOfWorkHarness>() {
    let mut harness = with_signed_lease::<H>();
    assert_eq!(committed_account(&mut harness), None);

    let seen_inside = harness
        .run(
            |tx| {
                hold(tx, 300_000, 1)?;
                let view = hold(tx, 200_000, 2)?;
                Ok(((view.held.minor(), view.lines.len()), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    assert_eq!(seen_inside, (500_000, 2));
    let committed = committed_account(&mut harness).unwrap();
    assert_eq!(committed.held().unwrap(), shekels(500_000));
    assert_eq!(
        committed.entries(),
        [
            DepositEntry::DepositHold(DepositHold {
                id: DepositEntryId::from_raw(1),
                amount: shekels(300_000),
                received_on: day(1),
            }),
            DepositEntry::DepositHold(DepositHold {
                id: DepositEntryId::from_raw(2),
                amount: shekels(200_000),
                received_on: day(2),
            }),
        ]
    );
}

pub fn a_failing_run_leaves_the_deposit_account_unchanged<H: UnitOfWorkHarness>() {
    let mut harness = with_one_hold::<H>(300_000);
    let before = committed_account(&mut harness);

    let outcome = harness.run(
        |tx| {
            hold(tx, 100_000, 2)?;
            let (deposits, leases) = tx.deposits();
            reverse_deposit_hold(
                &RepositoryLeaseTerms(leases),
                deposits,
                lease_id(),
                DepositEntryId::from_raw(1),
                day(20),
            )?;
            Err::<((), Vec<()>), _>(AppError::LeaseNotFound(lease_id()))
        },
        &[],
    );

    assert!(outcome.is_err());
    let after = committed_account(&mut harness);
    assert_eq!(after, before);
    assert_eq!(held_minor(&after), Some(300_000));
}

pub fn a_hold_reversal_is_appended_after_the_hold_it_undoes<H: UnitOfWorkHarness>() {
    let mut harness = with_one_hold::<H>(300_000);

    harness
        .run(
            |tx| {
                let (deposits, leases) = tx.deposits();
                let view = reverse_deposit_hold(
                    &RepositoryLeaseTerms(leases),
                    deposits,
                    lease_id(),
                    DepositEntryId::from_raw(1),
                    day(20),
                )?;
                Ok((view, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let committed = committed_account(&mut harness).unwrap();
    let ids: Vec<u64> = committed.entries().iter().map(|e| e.id().raw()).collect();
    assert_eq!(ids, [1, 2]);
    assert!(committed.is_reversed(DepositEntryId::from_raw(1)));
    assert_eq!(committed.held().unwrap(), shekels(0));
}

pub fn a_deposit_account_with_a_rewritten_entry_is_refused<H: UnitOfWorkHarness>() {
    let mut harness = with_one_hold::<H>(300_000);
    let before = committed_account(&mut harness);
    let rewritten = DepositAccount::restore(DepositAccountParts {
        lease_id: lease_id(),
        currency: ils(),
        entries: vec![DepositEntry::DepositHold(DepositHold {
            id: DepositEntryId::from_raw(1),
            amount: shekels(900_000),
            received_on: day(1),
        })],
    })
    .unwrap();

    let outcome = harness.run(
        |tx| Ok((tx.deposits().0.save(rewritten)?, Vec::<()>::new())),
        &[],
    );

    assert!(matches!(outcome, Err(AppError::Storage(_))));
    assert_eq!(committed_account(&mut harness), before);
}

pub fn a_deposit_account_with_no_entries_saves_nothing<H: UnitOfWorkHarness>() {
    let mut harness = with_signed_lease::<H>();

    harness
        .run(
            |tx| {
                let empty = DepositAccount::new(lease_id(), ils());
                Ok((tx.deposits().0.save(empty)?, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    assert_eq!(committed_account(&mut harness), None);
}
