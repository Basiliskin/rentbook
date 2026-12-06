use std::collections::HashSet;

use proptest::prelude::*;
use rentbook_core::billing::domain::{EntryKind, LeaseLedger, LedgerEntry, PostOutcome};
use rentbook_core::shared::{Currency, LeaseId, LedgerEntryId, Money, RentPeriod};
use time::Date;

#[derive(Debug, Clone)]
enum Op {
    Charge { month: u8, amount: i64, day: u16 },
    Pay { amount: i64, day: u16 },
    Adjust { amount: i64, noted: bool, day: u16 },
    PayInForeignCurrency { amount: i64, day: u16 },
    Reverse { pick: usize, day: u16 },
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
        2 => (0usize..24, day).prop_map(|(pick, day)| Op::Reverse { pick, day }),
    ]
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
}
