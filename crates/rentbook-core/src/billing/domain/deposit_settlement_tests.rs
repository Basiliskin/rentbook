use time::macros::date;
use time::Date;

use crate::billing::domain::{
    Deduction, DeductionKind, DeductionReversal, DepositAccount, DepositAccountParts, DepositEntry,
    DepositEntryId, DepositError, DepositHold, DepositHoldReversal, InconsistentDepositParts,
    Refund, RefundReversal,
};
use crate::shared::{Currency, LeaseId, LedgerEntryId, Money};

const TODAY: Date = date!(2026 - 12 - 10);
const MOVE_OUT: Date = date!(2026 - 12 - 01);
const AGREED: i64 = 500_000;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn dollars(minor: i64) -> Money {
    let usd = Currency::new("USD").unwrap();
    Money::new(minor, usd, usd).unwrap()
}

fn id(raw: u64) -> DepositEntryId {
    DepositEntryId::from_raw(raw)
}

fn hold(account: &mut DepositAccount, minor: i64) -> Result<DepositEntryId, DepositError> {
    account.record_hold(shekels(AGREED), false, shekels(minor), MOVE_OUT, TODAY)
}

fn deduct(account: &mut DepositAccount, minor: i64) -> Result<DepositEntryId, DepositError> {
    account.record_deduction(DeductionKind::Damage, shekels(minor), MOVE_OUT, None)
}

fn refund(account: &mut DepositAccount, minor: i64) -> Result<DepositEntryId, DepositError> {
    account.record_refund(shekels(minor), MOVE_OUT, None)
}

fn holding(minor: i64) -> DepositAccount {
    let mut account = DepositAccount::new(LeaseId::from_raw(7), ils());
    hold(&mut account, minor).unwrap();
    account
}

fn stored_hold(raw: u64, minor: i64) -> DepositEntry {
    DepositEntry::DepositHold(DepositHold {
        id: id(raw),
        amount: shekels(minor),
        received_on: MOVE_OUT,
    })
}

fn stored_deduction(raw: u64, amount: Money) -> DepositEntry {
    DepositEntry::Deduction(Deduction {
        id: id(raw),
        kind: DeductionKind::Cleaning,
        amount,
        on: MOVE_OUT,
        note: None,
    })
}

fn stored_refund(raw: u64, amount: Money) -> DepositEntry {
    DepositEntry::Refund(Refund {
        id: id(raw),
        amount,
        paid_on: MOVE_OUT,
        note: None,
    })
}

fn hold_reversal(raw: u64, reverses: u64) -> DepositEntry {
    DepositEntry::DepositHoldReversal(DepositHoldReversal {
        id: id(raw),
        reverses: id(reverses),
        on: TODAY,
    })
}

fn deduction_reversal(raw: u64, reverses: u64) -> DepositEntry {
    DepositEntry::DeductionReversal(DeductionReversal {
        id: id(raw),
        reverses: id(reverses),
        on: TODAY,
    })
}

fn refund_reversal(raw: u64, reverses: u64) -> DepositEntry {
    DepositEntry::RefundReversal(RefundReversal {
        id: id(raw),
        reverses: id(reverses),
        on: TODAY,
    })
}

fn restore(entries: Vec<DepositEntry>) -> Result<DepositAccount, DepositError> {
    DepositAccount::restore(DepositAccountParts {
        lease_id: LeaseId::from_raw(7),
        currency: ils(),
        entries,
    })
}

fn assert_restore_refuses(entries: Vec<DepositEntry>, reason: InconsistentDepositParts) {
    assert_eq!(
        restore(entries),
        Err(DepositError::InconsistentParts(reason))
    );
}

/// 1 Hold undone, 3 Hold, 4 Deduction undone, 6 Refund undone, 8 Deduction live, 9 Refund live.
fn mixed_account() -> DepositAccount {
    let mut account = holding(100_000);
    account.reverse_hold(id(1), TODAY).unwrap();
    hold(&mut account, 400_000).unwrap();
    deduct(&mut account, 50_000).unwrap();
    account.reverse_settlement(id(4), TODAY).unwrap();
    refund(&mut account, 60_000).unwrap();
    account.reverse_settlement(id(6), TODAY).unwrap();
    deduct(&mut account, 70_000).unwrap();
    refund(&mut account, 80_000).unwrap();
    account
}

#[test]
fn inv_b6_a_deduction_or_refund_of_exactly_what_is_held_is_accepted() {
    for settle in [deduct, refund] {
        let mut account = holding(300_000);
        assert_eq!(settle(&mut account, 300_000), Ok(id(2)));
        assert_eq!(account.held(), Ok(shekels(0)));
    }
}

#[test]
fn inv_b6_a_deduction_or_refund_one_minor_unit_over_held_is_refused() {
    for settle in [deduct, refund] {
        let mut account = holding(300_000);
        let before = account.clone();
        assert_eq!(
            settle(&mut account, 300_001),
            Err(DepositError::SettlementExceedsHeld)
        );
        assert_eq!(account, before);
    }
}

#[test]
fn inv_b6_held_is_holds_minus_live_deductions_and_refunds() {
    assert_eq!(mixed_account().held(), Ok(shekels(250_000)));
}

#[test]
fn inv_b6_a_hold_already_settled_is_undone_only_after_its_deduction_is() {
    let mut account = holding(500_000);
    let deduction = deduct(&mut account, 300_000).unwrap();
    let before = account.clone();

    assert_eq!(
        account.reverse_hold(id(1), TODAY),
        Err(DepositError::HoldAlreadySettled)
    );
    assert_eq!(account, before);

    account.reverse_settlement(deduction, TODAY).unwrap();
    assert_eq!(account.reverse_hold(id(1), TODAY), Ok(id(4)));
    assert_eq!(account.held(), Ok(shekels(0)));
}

#[test]
fn inv_b15_a_refunded_deposit_is_not_still_to_come_and_makes_no_room_for_a_hold() {
    let mut account = holding(AGREED);
    refund(&mut account, AGREED).unwrap();

    assert_eq!(account.held(), Ok(shekels(0)));
    assert_eq!(account.still_to_come(shekels(AGREED)), Ok(shekels(0)));
    assert_eq!(hold(&mut account, 1), Err(DepositError::HoldExceedsAgreed));
}

#[test]
fn inv_b24_a_deduction_or_refund_of_zero_or_less_is_refused() {
    for settle in [deduct, refund] {
        let mut account = holding(300_000);
        for minor in [0, -1] {
            assert_eq!(
                settle(&mut account, minor),
                Err(DepositError::NonPositiveSettlement)
            );
        }
        assert_eq!(account.entries().len(), 1);
    }
}

#[test]
fn inv_b24_a_deduction_or_refund_in_another_currency_is_refused() {
    let mut account = holding(300_000);
    assert_eq!(
        account.record_deduction(DeductionKind::Other, dollars(100), MOVE_OUT, None),
        Err(DepositError::SettlementInOtherCurrency)
    );
    assert_eq!(
        account.record_refund(dollars(100), MOVE_OUT, None),
        Err(DepositError::SettlementInOtherCurrency)
    );
    assert_eq!(account.entries().len(), 1);
}

#[test]
fn a_deduction_and_a_refund_keep_what_was_recorded() {
    let mut account = holding(300_000);
    let kind = DeductionKind::UnpaidRent {
        deposit_transfer: LedgerEntryId::from_raw(12),
    };
    account
        .record_deduction(kind, shekels(100), MOVE_OUT, Some("two months".to_owned()))
        .unwrap();
    account
        .record_refund(shekels(200), TODAY, Some("bank transfer".to_owned()))
        .unwrap();

    assert_eq!(
        account.entries()[1..],
        [
            DepositEntry::Deduction(Deduction {
                id: id(2),
                kind,
                amount: shekels(100),
                on: MOVE_OUT,
                note: Some("two months".to_owned()),
            }),
            DepositEntry::Refund(Refund {
                id: id(3),
                amount: shekels(200),
                paid_on: TODAY,
                note: Some("bank transfer".to_owned()),
            }),
        ]
    );
}

#[test]
fn inv_b25_undoing_appends_a_dated_reversal_and_keeps_the_original() {
    let mut account = holding(300_000);
    deduct(&mut account, 100_000).unwrap();
    refund(&mut account, 100_000).unwrap();
    let before = account.entries().to_vec();

    assert_eq!(account.reverse_settlement(id(2), TODAY), Ok(id(4)));
    assert_eq!(account.reverse_settlement(id(3), TODAY), Ok(id(5)));

    assert_eq!(account.entries()[..3], before);
    assert_eq!(
        account.entries()[3..],
        [deduction_reversal(4, 2), refund_reversal(5, 3)]
    );
    assert_eq!(account.held(), Ok(shekels(300_000)));
}

#[test]
fn inv_b25_only_a_live_deduction_or_refund_is_undone_as_one() {
    let mut account = mixed_account();
    let before = account.clone();
    let cases = [
        (3, DepositError::NotADeductionOrRefund),
        (1, DepositError::NotADeductionOrRefund),
        (2, DepositError::CannotReverseDepositReversal),
        (5, DepositError::CannotReverseDepositReversal),
        (7, DepositError::CannotReverseDepositReversal),
        (4, DepositError::SettlementAlreadyReversed),
        (6, DepositError::SettlementAlreadyReversed),
        (99, DepositError::UnknownDepositEntry),
    ];
    for (raw, error) in cases {
        assert_eq!(account.reverse_settlement(id(raw), TODAY), Err(error));
        assert_eq!(account, before);
    }
}

#[test]
fn inv_b18_only_a_hold_is_undone_as_a_hold() {
    let mut account = mixed_account();
    let before = account.clone();
    let cases = [
        (8, DepositError::NotADepositHold),
        (9, DepositError::NotADepositHold),
        (5, DepositError::CannotReverseDepositReversal),
        (7, DepositError::CannotReverseDepositReversal),
    ];
    for (raw, error) in cases {
        assert_eq!(account.reverse_hold(id(raw), TODAY), Err(error));
        assert_eq!(account, before);
    }
}

#[test]
fn can_be_undone_is_true_exactly_when_the_undo_succeeds() {
    let account = mixed_account();
    let mut undoable = Vec::new();
    for entry in account.entries() {
        let undone = match entry {
            DepositEntry::DepositHold(_) | DepositEntry::DepositHoldReversal(_) => {
                account.clone().reverse_hold(entry.id(), TODAY)
            }
            _ => account.clone().reverse_settlement(entry.id(), TODAY),
        };
        assert_eq!(
            account.can_be_undone(entry.id()),
            undone.is_ok(),
            "{entry:?}"
        );
        if undone.is_ok() {
            undoable.push(entry.id().raw());
        }
    }
    assert_eq!(undoable, [8, 9]);
    assert!(!account.can_be_undone(id(99)));
}

#[test]
fn inv_b6_restore_refuses_a_deduction_placed_before_the_hold_that_funds_it() {
    assert_restore_refuses(
        vec![stored_deduction(1, shekels(100)), stored_hold(2, 500)],
        InconsistentDepositParts::HeldBelowZero { position: 0 },
    );
}

#[test]
fn inv_b6_restore_refuses_a_hold_undone_while_its_money_was_refunded() {
    assert_restore_refuses(
        vec![
            stored_hold(1, 500),
            stored_refund(2, shekels(100)),
            hold_reversal(3, 1),
            stored_hold(4, 500),
        ],
        InconsistentDepositParts::HeldBelowZero { position: 2 },
    );
}

#[test]
fn inv_b25_restore_refuses_a_reversal_of_the_wrong_kind_of_entry() {
    let settled = || {
        vec![
            stored_hold(1, 500),
            stored_deduction(2, shekels(100)),
            stored_refund(3, shekels(100)),
        ]
    };
    for wrong in [
        hold_reversal(4, 2),
        hold_reversal(4, 3),
        deduction_reversal(4, 1),
        deduction_reversal(4, 3),
        refund_reversal(4, 1),
        refund_reversal(4, 2),
        refund_reversal(4, 4),
    ] {
        let mut entries = settled();
        entries.push(wrong);
        assert_restore_refuses(
            entries,
            InconsistentDepositParts::ReversalOfNoMatchingEntry { position: 3 },
        );
    }
}

#[test]
fn inv_b25_restore_refuses_a_second_reversal() {
    assert_restore_refuses(
        vec![
            stored_hold(1, 500),
            stored_deduction(2, shekels(100)),
            deduction_reversal(3, 2),
            deduction_reversal(4, 2),
        ],
        InconsistentDepositParts::EntryReversedTwice { position: 3 },
    );
    assert_restore_refuses(
        vec![
            stored_hold(1, 500),
            stored_refund(2, shekels(100)),
            refund_reversal(3, 2),
            refund_reversal(4, 2),
        ],
        InconsistentDepositParts::EntryReversedTwice { position: 3 },
    );
}

#[test]
fn inv_b24_restore_refuses_a_zero_amount_or_a_foreign_currency() {
    for stored in [stored_deduction, stored_refund] {
        assert_restore_refuses(
            vec![stored_hold(1, 500), stored(2, shekels(0))],
            InconsistentDepositParts::NonPositiveAmount { position: 1 },
        );
        assert_restore_refuses(
            vec![stored_hold(1, 500), stored(2, dollars(100))],
            InconsistentDepositParts::AmountInOtherCurrency { position: 1 },
        );
    }
}

#[test]
fn restore_accepts_holds_above_the_agreed_deposit_followed_by_a_refund() {
    let account = restore(vec![
        stored_hold(1, 400_000),
        stored_hold(2, 400_000),
        stored_refund(3, shekels(300_000)),
    ])
    .unwrap();
    assert_eq!(account.held(), Ok(shekels(500_000)));
    assert_eq!(
        account.still_to_come(shekels(AGREED)),
        Ok(shekels(-300_000))
    );
}

#[test]
fn restore_gives_back_a_settled_account() {
    let account = mixed_account();
    assert_eq!(DepositAccount::restore(account.to_parts()), Ok(account));
}
