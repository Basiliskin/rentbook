use time::macros::date;
use time::Date;

use crate::billing::domain::{BillingError, EntryKind, LeaseLedger, PostOutcome};
use crate::shared::{Currency, LeaseId, LedgerEntryId, Money, RentPeriod};

const ENDED: bool = true;
const ACTIVE: bool = false;
const MOVE_OUT: Date = date!(2026 - 06 - 30);

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn period(text: &str) -> RentPeriod {
    RentPeriod::parse(text).unwrap()
}

fn ledger() -> LeaseLedger {
    LeaseLedger::new(LeaseId::from_raw(1), ils())
}

fn charge(ledger: &mut LeaseLedger, month: &str, minor: i64) -> LedgerEntryId {
    match ledger.post_rent_charge(period(month), date!(2026 - 01 - 01), shekels(minor)) {
        Ok(PostOutcome::Posted(id)) => id,
        other => panic!("expected a posted charge, got {other:?}"),
    }
}

fn pay(ledger: &mut LeaseLedger, minor: i64) -> LedgerEntryId {
    ledger
        .record_payment(date!(2026 - 01 - 15), shekels(minor), None)
        .unwrap()
}

fn snapshot(ledger: &LeaseLedger) -> (usize, usize, Money) {
    (
        ledger.entries().len(),
        ledger.allocations().len(),
        ledger.balance(),
    )
}

/// January 50,000 with 20,000 paid, February 50,000 unpaid: 80,000 outstanding.
fn ledger_with_two_open_charges() -> (LeaseLedger, LedgerEntryId, LedgerEntryId) {
    let mut ledger = ledger();
    let january = charge(&mut ledger, "2026-01", 50_000);
    let february = charge(&mut ledger, "2026-02", 50_000);
    pay(&mut ledger, 20_000);
    (ledger, january, february)
}

/// One fully paid charge and 5,000 of Credit left over.
fn ledger_with_credit_and_no_open_charge() -> LeaseLedger {
    let mut ledger = ledger();
    charge(&mut ledger, "2026-01", 50_000);
    pay(&mut ledger, 55_000);
    ledger
}

fn new_allocation_charges(ledger: &LeaseLedger, from: usize) -> Vec<(LedgerEntryId, Money)> {
    ledger.allocations()[from..]
        .iter()
        .map(|record| (record.charge_entry(), record.amount()))
        .collect()
}

#[test]
fn inv_b9_write_off_rejected_on_active_lease() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    let result = ledger.post_write_off(ACTIVE, shekels(10_000), "tenant left", MOVE_OUT);

    assert_eq!(result, Err(BillingError::LeaseNotEnded));
    assert_eq!(snapshot(&ledger), before);
}

#[test]
fn inv_b9_write_off_rejected_with_empty_reason() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    for reason in ["", "   "] {
        let result = ledger.post_write_off(ENDED, shekels(10_000), reason, MOVE_OUT);

        assert_eq!(
            result,
            Err(BillingError::MissingWriteOffReason),
            "{reason:?}"
        );
        assert_eq!(snapshot(&ledger), before);
    }
}

#[test]
fn inv_b9_write_off_rejected_above_outstanding() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    let result = ledger.post_write_off(ENDED, shekels(80_001), "tenant left", MOVE_OUT);

    assert_eq!(
        result,
        Err(BillingError::ExceedsOutstanding {
            amount: shekels(80_001),
            outstanding: shekels(80_000),
        })
    );
    assert_eq!(snapshot(&ledger), before);
}

#[test]
fn inv_b9_write_off_rejected_when_not_positive() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    for minor in [0, -100] {
        let result = ledger.post_write_off(ENDED, shekels(minor), "tenant left", MOVE_OUT);

        assert_eq!(result, Err(BillingError::NonPositiveCredit(shekels(minor))));
        assert_eq!(snapshot(&ledger), before);
    }
}

#[test]
fn inv_b9_write_off_rejected_with_no_open_charge() {
    for mut ledger in [ledger(), ledger_with_credit_and_no_open_charge()] {
        let before = snapshot(&ledger);

        let result = ledger.post_write_off(ENDED, shekels(1_000), "tenant left", MOVE_OUT);

        assert_eq!(result, Err(BillingError::NoOpenCharge));
        assert_eq!(snapshot(&ledger), before);
    }
}

#[test]
fn inv_b9_write_off_checks_run_in_order() {
    let mut empty = ledger();

    assert_eq!(
        empty.post_write_off(ACTIVE, shekels(0), " ", MOVE_OUT),
        Err(BillingError::LeaseNotEnded)
    );
    assert_eq!(
        empty.post_write_off(ENDED, shekels(0), " ", MOVE_OUT),
        Err(BillingError::MissingWriteOffReason)
    );
    assert_eq!(
        empty.post_write_off(ENDED, shekels(0), "tenant left", MOVE_OUT),
        Err(BillingError::NonPositiveCredit(shekels(0)))
    );
    assert_eq!(
        empty.post_write_off(ENDED, shekels(1), "tenant left", MOVE_OUT),
        Err(BillingError::NoOpenCharge)
    );
}

#[test]
fn inv_b9_write_off_accepted_on_ended_lease() {
    let (mut ledger, january, february) = ledger_with_two_open_charges();
    let balance_before = ledger.balance();
    let records_before = ledger.allocations().len();

    let id = ledger
        .post_write_off(ENDED, shekels(40_000), "tenant left the country", MOVE_OUT)
        .unwrap();

    let entry = ledger.entries().last().unwrap();
    assert_eq!(entry.id(), id);
    assert_eq!(entry.kind(), EntryKind::WriteOff);
    assert_eq!(entry.signed_amount(), shekels(-40_000));
    assert_eq!(entry.note(), Some("tenant left the country"));
    assert_eq!(
        ledger.balance(),
        balance_before.checked_sub(shekels(40_000)).unwrap()
    );
    assert_eq!(
        new_allocation_charges(&ledger, records_before),
        vec![(january, shekels(30_000)), (february, shekels(10_000))]
    );
    assert_eq!(ledger.outstanding(january), Ok(shekels(0)));
    assert_eq!(ledger.outstanding(february), Ok(shekels(40_000)));
    assert_eq!(ledger.unallocated(id), Ok(shekels(0)));
    assert_eq!(ledger.credit(), Ok(shekels(0)));
}

#[test]
fn inv_b9_write_off_of_exactly_the_outstanding_clears_it() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();

    let id = ledger
        .post_write_off(ENDED, shekels(80_000), "tenant left", MOVE_OUT)
        .unwrap();

    assert_eq!(ledger.total_outstanding(), Ok(shekels(0)));
    assert_eq!(ledger.open_charges(), Ok(Vec::new()));
    assert_eq!(ledger.unallocated(id), Ok(shekels(0)));
    assert_eq!(ledger.credit(), Ok(shekels(0)));
    assert_eq!(ledger.balance(), shekels(0));
}

#[test]
fn deposit_transfer_allocates_only_to_open_charges() {
    let mut ledger = ledger();
    let january = charge(&mut ledger, "2026-01", 50_000);
    pay(&mut ledger, 50_000);
    let february = charge(&mut ledger, "2026-02", 50_000);
    let balance_before = ledger.balance();
    let records_before = ledger.allocations().len();

    let id = ledger
        .post_deposit_transfer(shekels(20_000), MOVE_OUT)
        .unwrap();

    let entry = ledger.entries().last().unwrap();
    assert_eq!(entry.kind(), EntryKind::DepositTransfer);
    assert_eq!(entry.signed_amount(), shekels(-20_000));
    assert_eq!(
        ledger.balance(),
        balance_before.checked_sub(shekels(20_000)).unwrap()
    );
    assert_eq!(
        new_allocation_charges(&ledger, records_before),
        vec![(february, shekels(20_000))]
    );
    assert_eq!(ledger.outstanding(january), Ok(shekels(0)));
    assert_eq!(ledger.outstanding(february), Ok(shekels(30_000)));
    assert_eq!(ledger.unallocated(id), Ok(shekels(0)));
    assert_eq!(ledger.credit(), Ok(shekels(0)));
}

#[test]
fn deposit_transfer_rejected_above_outstanding() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    let result = ledger.post_deposit_transfer(shekels(80_001), MOVE_OUT);

    assert_eq!(
        result,
        Err(BillingError::ExceedsOutstanding {
            amount: shekels(80_001),
            outstanding: shekels(80_000),
        })
    );
    assert_eq!(snapshot(&ledger), before);
}

#[test]
fn deposit_transfer_rejected_with_no_open_charge() {
    for mut ledger in [ledger(), ledger_with_credit_and_no_open_charge()] {
        let before = snapshot(&ledger);

        let result = ledger.post_deposit_transfer(shekels(1_000), MOVE_OUT);

        assert_eq!(result, Err(BillingError::NoOpenCharge));
        assert_eq!(snapshot(&ledger), before);
    }
}

#[test]
fn deposit_transfer_rejected_when_not_positive() {
    let (mut ledger, _, _) = ledger_with_two_open_charges();
    let before = snapshot(&ledger);

    let result = ledger.post_deposit_transfer(shekels(0), MOVE_OUT);

    assert_eq!(result, Err(BillingError::NonPositiveCredit(shekels(0))));
    assert_eq!(snapshot(&ledger), before);
}

#[test]
fn reversing_a_write_off_reopens_its_charges() {
    let (mut ledger, january, february) = ledger_with_two_open_charges();
    let id = ledger
        .post_write_off(ENDED, shekels(40_000), "tenant left", MOVE_OUT)
        .unwrap();

    ledger.reverse(id, MOVE_OUT, None).unwrap();

    assert_eq!(ledger.outstanding(january), Ok(shekels(30_000)));
    assert_eq!(ledger.outstanding(february), Ok(shekels(50_000)));
    assert_eq!(ledger.total_outstanding(), Ok(shekels(80_000)));
    assert_eq!(ledger.unallocated(id), Ok(shekels(0)));
}

#[test]
fn reversing_a_deposit_transfer_reopens_its_charges() {
    let (mut ledger, january, february) = ledger_with_two_open_charges();
    let id = ledger
        .post_deposit_transfer(shekels(80_000), MOVE_OUT)
        .unwrap();

    ledger.reverse(id, MOVE_OUT, None).unwrap();

    assert_eq!(ledger.outstanding(january), Ok(shekels(30_000)));
    assert_eq!(ledger.outstanding(february), Ok(shekels(50_000)));
    assert_eq!(ledger.total_outstanding(), Ok(shekels(80_000)));
    assert_eq!(ledger.unallocated(id), Ok(shekels(0)));
}

#[test]
fn open_charges_lists_unpaid_charges_oldest_first() {
    let mut ledger = ledger();
    let fully_paid = charge(&mut ledger, "2026-01", 40_000);
    pay(&mut ledger, 40_000);
    let march = charge(&mut ledger, "2026-03", 50_000);
    let reversed = charge(&mut ledger, "2026-02", 30_000);
    ledger
        .reverse(reversed, date!(2026 - 02 - 05), None)
        .unwrap();
    pay(&mut ledger, 10_000);
    let late_fee = ledger
        .add_adjustment(date!(2026 - 02 - 10), shekels(5_000), "late fee")
        .unwrap();
    let march_fee = ledger
        .add_adjustment(date!(2026 - 03 - 05), shekels(2_000), "repair")
        .unwrap();

    let listed: Vec<_> = ledger
        .open_charges()
        .unwrap()
        .iter()
        .map(|open| (open.charge_id(), open.period(), open.outstanding()))
        .collect();

    assert_eq!(
        listed,
        vec![
            (late_fee, period("2026-02"), shekels(5_000)),
            (march, period("2026-03"), shekels(40_000)),
            (march_fee, period("2026-03"), shekels(2_000)),
        ]
    );
    assert!(!listed.iter().any(|(id, _, _)| *id == fully_paid));
    assert_eq!(ledger.total_outstanding(), Ok(shekels(47_000)));
}

#[test]
fn open_charges_include_a_positive_opening_balance_under_the_month_before_tracking() {
    let mut ledger = ledger();
    let opening = ledger
        .post_opening_balance(date!(2026 - 03 - 01), shekels(12_000), None)
        .unwrap();

    let open = ledger.open_charges().unwrap();

    assert_eq!(open.len(), 1);
    assert_eq!(open[0].charge_id(), opening);
    assert_eq!(open[0].period(), period("2026-02"));
    assert_eq!(open[0].outstanding(), shekels(12_000));
}

#[test]
fn an_empty_ledger_has_no_open_charges_and_owes_nothing() {
    let ledger = ledger();

    assert_eq!(ledger.open_charges(), Ok(Vec::new()));
    assert_eq!(ledger.total_outstanding(), Ok(shekels(0)));
}
