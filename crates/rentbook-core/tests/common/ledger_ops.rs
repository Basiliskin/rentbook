use proptest::prelude::*;
use rentbook_core::billing::domain::{LeaseLedger, LedgerEntry, PostOutcome};
use rentbook_core::shared::{Currency, LedgerEntryId, Money, RentPeriod};
use time::Date;

#[derive(Debug, Clone)]
pub enum Op {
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

pub fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

pub fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

pub fn day(ordinal: u16) -> Date {
    Date::from_ordinal_date(2026, ordinal).unwrap()
}

pub fn op() -> impl Strategy<Value = Op> {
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

pub fn allocation_op() -> impl Strategy<Value = Op> {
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

pub fn opening_balance() -> impl Strategy<Value = Option<(i64, u16)>> {
    proptest::option::of((-30_000i64..30_000, 1u16..=45))
}

pub fn apply(ledger: &mut LeaseLedger, op: &Op) -> Result<bool, ()> {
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
pub fn apply_reversing_any_entry(ledger: &mut LeaseLedger, op: &Op) -> Result<bool, ()> {
    match op {
        Op::Reverse { pick, day } if !ledger.entries().is_empty() => {
            let pick = pick % ledger.entries().len();
            apply(ledger, &Op::Reverse { pick, day: *day })
        }
        _ => apply(ledger, op),
    }
}
