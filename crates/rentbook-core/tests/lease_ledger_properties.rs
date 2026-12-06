use std::collections::{HashMap, HashSet};

use proptest::prelude::*;
use rentbook_core::billing::domain::{
    AllocationKind, EntryKind, LeaseLedger, LedgerEntry, PostOutcome,
};
use rentbook_core::shared::{Currency, LeaseId, LedgerEntryId, Money, RentPeriod};
use time::Date;

#[derive(Debug, Clone)]
enum Op {
    Charge {
        month: u8,
        amount: i64,
        day: u16,
    },
    Pay {
        amount: i64,
        day: u16,
    },
    Adjust {
        amount: i64,
        noted: bool,
        day: u16,
    },
    PayInForeignCurrency {
        amount: i64,
        day: u16,
    },
    Reverse {
        pick: usize,
        day: u16,
    },
    WriteOff {
        amount: i64,
        ended: bool,
        reason_blank: bool,
        day: u16,
    },
    DepositTransfer {
        amount: i64,
        day: u16,
    },
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn day(ordinal: u16) -> Date {
    Date::from_ordinal_date(2026, ordinal).unwrap()
}

fn op() -> impl Strategy<Value = Op> {
    let day = 1u16..=90;
    prop_oneof![
        1 => (1u8..=6, -100i64..50_000, day.clone())
            .prop_map(|(month, amount, day)| Op::Charge { month, amount, day }),
        1 => (-100i64..50_000, day.clone()).prop_map(|(amount, day)| Op::Pay { amount, day }),
        1 => (-20_000i64..20_000, any::<bool>(), day.clone())
            .prop_map(|(amount, noted, day)| Op::Adjust { amount, noted, day }),
        1 => (1i64..10_000, day.clone())
            .prop_map(|(amount, day)| Op::PayInForeignCurrency { amount, day }),
        1 => write_off(day.clone()),
        1 => deposit_transfer(day.clone()),
        2 => (0usize..24, day).prop_map(|(pick, day)| Op::Reverse { pick, day }),
    ]
}

fn allocation_op() -> impl Strategy<Value = Op> {
    let day = 1u16..=90;
    prop_oneof![
        1 => (1u8..=6, -100i64..50_000, day.clone())
            .prop_map(|(month, amount, day)| Op::Charge { month, amount, day }),
        1 => (-100i64..150_000, day.clone()).prop_map(|(amount, day)| Op::Pay { amount, day }),
        1 => (-20_000i64..20_000, any::<bool>(), day.clone())
            .prop_map(|(amount, noted, day)| Op::Adjust { amount, noted, day }),
        1 => (1i64..10_000, day.clone())
            .prop_map(|(amount, day)| Op::PayInForeignCurrency { amount, day }),
        1 => write_off(day.clone()),
        1 => deposit_transfer(day.clone()),
        2 => (0usize..60, day).prop_map(|(pick, day)| Op::Reverse { pick, day }),
    ]
}

/// Amounts reach well above a typical outstanding total, so rejected attempts occur too.
fn write_off(day: std::ops::RangeInclusive<u16>) -> impl Strategy<Value = Op> {
    (
        -100i64..150_000,
        prop::bool::weighted(0.8),
        prop::bool::weighted(0.1),
        day,
    )
        .prop_map(|(amount, ended, reason_blank, day)| Op::WriteOff {
            amount,
            ended,
            reason_blank,
            day,
        })
}

fn deposit_transfer(day: std::ops::RangeInclusive<u16>) -> impl Strategy<Value = Op> {
    (-100i64..150_000, day).prop_map(|(amount, day)| Op::DepositTransfer { amount, day })
}

fn opening_balance() -> impl Strategy<Value = Option<(i64, u16)>> {
    proptest::option::of((-30_000i64..30_000, 1u16..=45))
}

fn apply(ledger: &mut LeaseLedger, op: &Op) -> Result<bool, ()> {
    match op {
        Op::Charge {
            month,
            amount,
            day: d,
        } => {
            let period = RentPeriod::new(2026, *month).unwrap();
            match ledger.post_rent_charge(period, day(*d), shekels(*amount)) {
                Ok(PostOutcome::Posted(_)) => Ok(true),
                Ok(PostOutcome::AlreadyPosted) => Ok(false),
                Err(_) => Err(()),
            }
        }
        Op::Pay { amount, day: d } => ledger
            .record_payment(day(*d), shekels(*amount), None)
            .map(|_| true)
            .map_err(|_| ()),
        Op::Adjust {
            amount,
            noted,
            day: d,
        } => {
            let note = if *noted { "correction" } else { " " };
            ledger
                .add_adjustment(day(*d), shekels(*amount), note)
                .map(|_| true)
                .map_err(|_| ())
        }
        Op::PayInForeignCurrency { amount, day: d } => {
            let usd = Currency::new("USD").unwrap();
            let dollars = Money::new(*amount, usd, usd).unwrap();
            ledger
                .record_payment(day(*d), dollars, None)
                .map(|_| true)
                .map_err(|_| ())
        }
        Op::WriteOff {
            amount,
            ended,
            reason_blank,
            day: d,
        } => {
            let reason = if *reason_blank { " " } else { "tenant left" };
            ledger
                .post_write_off(*ended, shekels(*amount), reason, day(*d))
                .map(|_| true)
                .map_err(|_| ())
        }
        Op::DepositTransfer { amount, day: d } => ledger
            .post_deposit_transfer(shekels(*amount), day(*d))
            .map(|_| true)
            .map_err(|_| ()),
        Op::Reverse { pick, day: d } => {
            let target = ledger
                .entries()
                .get(*pick)
                .map(LedgerEntry::id)
                .unwrap_or(LedgerEntryId::from_raw(1_000 + *pick as u64));
            ledger
                .reverse(target, day(*d), None)
                .map(|_| true)
                .map_err(|_| ())
        }
    }
}

/// Like `apply`, but a Reverse always targets an existing entry, so reversals reach the
/// later, auto-applied payments too.
fn apply_reversing_any_entry(ledger: &mut LeaseLedger, op: &Op) -> Result<bool, ()> {
    match op {
        Op::Reverse { pick, day } if !ledger.entries().is_empty() => {
            let pick = pick % ledger.entries().len();
            apply(ledger, &Op::Reverse { pick, day: *day })
        }
        _ => apply(ledger, op),
    }
}

fn sum_of_entries(entries: &[LedgerEntry]) -> i64 {
    entries.iter().map(|e| e.signed_amount().minor()).sum()
}

fn assert_ledger_rules_hold(entries: &[LedgerEntry]) -> Result<(), TestCaseError> {
    let mut charged_periods = HashSet::new();
    let mut reversed = HashSet::new();
    for (index, entry) in entries.iter().enumerate() {
        prop_assert_eq!(entry.id().raw(), index as u64 + 1);
        if entry.kind() == EntryKind::RentCharge {
            prop_assert!(
                charged_periods.insert(entry.period()),
                "period charged twice"
            );
        }
        if let Some(target_id) = entry.reverses_entry_id() {
            prop_assert!(reversed.insert(target_id), "entry reversed twice");
            let target = &entries[target_id.raw() as usize - 1];
            prop_assert_ne!(target.kind(), EntryKind::Reversal);
            prop_assert_eq!(
                entry.signed_amount().minor(),
                -target.signed_amount().minor()
            );
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Charge,
    Credit,
}

fn side_of(entry: &LedgerEntry) -> Option<Side> {
    let minor = entry.signed_amount().minor();
    match entry.kind() {
        EntryKind::RentCharge => Some(Side::Charge),
        EntryKind::Payment | EntryKind::WriteOff | EntryKind::DepositTransfer => Some(Side::Credit),
        EntryKind::Adjustment | EntryKind::OpeningBalance if minor > 0 => Some(Side::Charge),
        EntryKind::Adjustment | EntryKind::OpeningBalance if minor < 0 => Some(Side::Credit),
        EntryKind::Adjustment | EntryKind::OpeningBalance | EntryKind::Reversal => None,
    }
}

fn assert_allocations_consistent(ledger: &LeaseLedger) -> Result<(), TestCaseError> {
    let entries = ledger.entries();
    let records = ledger.allocations();
    let reversed: HashSet<LedgerEntryId> = entries
        .iter()
        .filter_map(LedgerEntry::reverses_entry_id)
        .collect();
    let entry = |id: LedgerEntryId| &entries[id.raw() as usize - 1];

    let mut live_from: HashMap<LedgerEntryId, i64> = HashMap::new();
    let mut live_to: HashMap<LedgerEntryId, i64> = HashMap::new();
    let mut released_of: HashMap<usize, i64> = HashMap::new();
    for (position, record) in records.iter().enumerate() {
        prop_assert_eq!(side_of(entry(record.credit_entry())), Some(Side::Credit));
        prop_assert_eq!(side_of(entry(record.charge_entry())), Some(Side::Charge));
        prop_assert!(
            record.amount().is_positive(),
            "record {} not positive",
            position
        );
        let signed = match record.kind() {
            AllocationKind::Applied => record.amount().minor(),
            AllocationKind::Released { allocation } => {
                prop_assert!(
                    allocation < position,
                    "release {} of a later record",
                    position
                );
                let applied = records[allocation];
                prop_assert_eq!(applied.kind(), AllocationKind::Applied);
                prop_assert_eq!(applied.credit_entry(), record.credit_entry());
                prop_assert_eq!(applied.charge_entry(), record.charge_entry());
                let released = released_of.entry(allocation).or_default();
                *released += record.amount().minor();
                prop_assert!(
                    *released <= applied.amount().minor(),
                    "record {} released beyond its amount",
                    allocation
                );
                -record.amount().minor()
            }
        };
        *live_from.entry(record.credit_entry()).or_default() += signed;
        *live_to.entry(record.charge_entry()).or_default() += signed;
    }

    let mut total_outstanding = 0i64;
    let mut total_unallocated = 0i64;
    let mut any_open_charge = false;
    for e in entries {
        let id = e.id();
        let is_reversed = reversed.contains(&id);
        match side_of(e) {
            Some(Side::Credit) => {
                let amount = -e.signed_amount().minor();
                let allocated = live_from.get(&id).copied().unwrap_or(0);
                let unallocated = ledger.unallocated(id).unwrap().minor();
                if is_reversed {
                    prop_assert_eq!(allocated, 0, "reversed entry {:?} still pays", id);
                    prop_assert_eq!(unallocated, 0, "reversed entry {:?} holds Credit", id);
                } else {
                    prop_assert_eq!(
                        amount,
                        allocated + unallocated,
                        "INV-B4 broken for {:?}",
                        id
                    );
                    prop_assert!(unallocated >= 0, "entry {:?} over-allocated", id);
                    total_unallocated += unallocated;
                }
            }
            Some(Side::Charge) => {
                let amount = e.signed_amount().minor();
                let allocated = live_to.get(&id).copied().unwrap_or(0);
                let outstanding = ledger.outstanding(id).unwrap().minor();
                prop_assert!(allocated <= amount, "charge {:?} over-allocated", id);
                if is_reversed {
                    prop_assert_eq!(allocated, 0, "reversed charge {:?} still paid", id);
                    prop_assert_eq!(outstanding, 0, "reversed charge {:?} still owed", id);
                } else {
                    prop_assert_eq!(outstanding, amount - allocated);
                    any_open_charge |= outstanding > 0;
                    total_outstanding += outstanding;
                }
            }
            None => {}
        }
    }

    let credit = ledger.credit().unwrap().minor();
    let balance = ledger.balance().minor();
    prop_assert_eq!(credit, total_unallocated);
    prop_assert_eq!(balance, sum_of_entries(entries));
    prop_assert_eq!(balance, total_outstanding - credit);
    prop_assert!(
        !(any_open_charge && credit > 0),
        "an open charge alongside Credit"
    );
    Ok(())
}

fn capped_credit_amount(op: &Op) -> Option<i64> {
    match op {
        Op::WriteOff { amount, .. } | Op::DepositTransfer { amount, .. } => Some(*amount),
        _ => None,
    }
}

/// A WriteOff or DepositTransfer never exceeds what is owed when it is posted: an
/// above-Outstanding one is refused and changes nothing, an accepted one is fully allocated.
/// A later reversal of a Charge it paid may still turn part of it into Credit.
fn assert_capped_credit_rule_holds(
    before: &LeaseLedger,
    after: &LeaseLedger,
    op: &Op,
    outcome: Result<bool, ()>,
) -> Result<(), TestCaseError> {
    let Some(amount) = capped_credit_amount(op) else {
        return Ok(());
    };
    let outstanding = before.total_outstanding().unwrap().minor();
    if amount > outstanding {
        prop_assert_eq!(outcome, Err(()));
    }
    if outcome == Ok(true) {
        let posted = after.entries().last().unwrap();
        prop_assert_eq!(after.entries().len(), before.entries().len() + 1);
        prop_assert!(amount <= outstanding);
        prop_assert_eq!(after.unallocated(posted.id()).unwrap().minor(), 0);
        prop_assert_eq!(after.credit(), before.credit());
    } else {
        prop_assert_eq!(after, before);
    }
    Ok(())
}

#[test]
fn reversing_a_payment_whose_credit_was_auto_applied_hands_charges_to_the_next_credit() {
    let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
    let ops = [
        Op::Pay {
            amount: 150_000,
            day: 1,
        },
        Op::Charge {
            month: 1,
            amount: 50_000,
            day: 2,
        },
        Op::Charge {
            month: 2,
            amount: 50_000,
            day: 3,
        },
        Op::Pay {
            amount: 30_000,
            day: 4,
        },
        Op::Reverse { pick: 0, day: 5 },
    ];
    for op in &ops {
        assert_eq!(
            apply_reversing_any_entry(&mut ledger, op),
            Ok(true),
            "{op:?}"
        );
        assert_allocations_consistent(&ledger).unwrap();
    }

    let first_payment = LedgerEntryId::from_raw(1);
    let released_from_first_payment = ledger
        .allocations()
        .iter()
        .filter(|r| r.credit_entry() == first_payment)
        .filter(|r| matches!(r.kind(), AllocationKind::Released { .. }))
        .count();
    assert_eq!(released_from_first_payment, 2);
    assert_eq!(
        ledger.outstanding(LedgerEntryId::from_raw(2)),
        Ok(shekels(20_000))
    );
    assert_eq!(
        ledger.outstanding(LedgerEntryId::from_raw(3)),
        Ok(shekels(50_000))
    );
    assert_eq!(ledger.credit(), Ok(shekels(0)));
    assert_eq!(ledger.balance(), shekels(70_000));
}

proptest! {
    #[test]
    fn balance_is_sum_of_entries_and_earlier_entries_never_change(
        opening in opening_balance(),
        ops in proptest::collection::vec(op(), 0..60),
    ) {
        let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
        if let Some((amount, d)) = opening {
            ledger.post_opening_balance(day(d), shekels(amount), None).unwrap();
        }

        for op in &ops {
            let snapshot = ledger.entries().to_vec();
            let balance_before = ledger.balance();

            let outcome = apply(&mut ledger, op);

            let entries = ledger.entries();
            let expected_len = snapshot.len() + usize::from(outcome == Ok(true));
            prop_assert_eq!(entries.len(), expected_len, "after {:?}", op);
            prop_assert_eq!(&entries[..snapshot.len()], snapshot.as_slice(), "after {:?}", op);
            prop_assert_eq!(ledger.balance().minor(), sum_of_entries(entries), "after {:?}", op);
            if outcome != Ok(true) {
                prop_assert_eq!(ledger.balance(), balance_before);
            }
            assert_ledger_rules_hold(entries)?;
        }
    }

    #[test]
    fn inv_b4_allocations_stay_consistent_after_every_operation(
        opening in opening_balance(),
        ops in proptest::collection::vec(allocation_op(), 0..60),
    ) {
        let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
        if let Some((amount, d)) = opening {
            ledger.post_opening_balance(day(d), shekels(amount), None).unwrap();
        }
        assert_allocations_consistent(&ledger)?;

        for op in &ops {
            let before = ledger.clone();
            let outcome = apply_reversing_any_entry(&mut ledger, op);
            assert_allocations_consistent(&ledger)
                .map_err(|e| TestCaseError::fail(format!("after {op:?}: {e}")))?;
            assert_capped_credit_rule_holds(&before, &ledger, op, outcome)
                .map_err(|e| TestCaseError::fail(format!("after {op:?}: {e}")))?;
        }
    }

    #[test]
    fn inv_b9_credit_entries_never_exceed_outstanding(
        opening in opening_balance(),
        ops in proptest::collection::vec(allocation_op(), 0..60),
    ) {
        let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
        if let Some((amount, d)) = opening {
            ledger.post_opening_balance(day(d), shekels(amount), None).unwrap();
        }

        for op in &ops {
            let before = ledger.clone();
            let outcome = apply_reversing_any_entry(&mut ledger, op);
            let total_outstanding: i64 = ledger
                .open_charges()
                .unwrap()
                .iter()
                .map(|charge| charge.outstanding().minor())
                .sum();
            prop_assert_eq!(ledger.total_outstanding().unwrap().minor(), total_outstanding);
            assert_capped_credit_rule_holds(&before, &ledger, op, outcome)
                .map_err(|e| TestCaseError::fail(format!("after {op:?}: {e}")))?;
        }
    }
}
