use proptest::prelude::*;
use rentbook_core::billing::domain::{DepositAccount, DepositEntry, DepositEntryId};
use rentbook_core::shared::{Currency, LeaseId, Money};
use time::macros::date;
use time::{Date, Duration};

const TODAY: Date = date!(2026 - 12 - 10);
const AGREED: i64 = 500_000;

#[derive(Debug, Clone)]
enum Op {
    Hold { amount: i64, days_ago: i64 },
    Reverse { pick: usize },
    ReverseLastReversal,
    ReverseTwice { pick: usize },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (-1_000i64..=AGREED + 1_000, -2i64..=30)
            .prop_map(|(amount, days_ago)| Op::Hold { amount, days_ago }),
        2 => any::<usize>().prop_map(|pick| Op::Reverse { pick }),
        1 => Just(Op::ReverseLastReversal),
        1 => any::<usize>().prop_map(|pick| Op::ReverseTwice { pick }),
    ]
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn pick_entry(account: &DepositAccount, pick: usize) -> Option<DepositEntryId> {
    let entries = account.entries();
    (!entries.is_empty()).then(|| entries[pick % entries.len()].id())
}

fn apply(account: &mut DepositAccount, op: &Op) {
    match *op {
        Op::Hold { amount, days_ago } => {
            let received_on = TODAY - Duration::days(days_ago);
            let _ =
                account.record_hold(shekels(AGREED), false, shekels(amount), received_on, TODAY);
        }
        Op::Reverse { pick } => {
            if let Some(id) = pick_entry(account, pick) {
                let _ = account.reverse_hold(id, TODAY);
            }
        }
        Op::ReverseLastReversal => {
            let last_reversal = account
                .entries()
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    DepositEntry::DepositHoldReversal(reversal) => Some(reversal.id),
                    DepositEntry::DepositHold(_) => None,
                });
            if let Some(id) = last_reversal {
                let before = account.entries().len();
                assert!(account.reverse_hold(id, TODAY).is_err());
                assert_eq!(account.entries().len(), before);
            }
        }
        Op::ReverseTwice { pick } => {
            if let Some(id) = pick_entry(account, pick) {
                let _ = account.reverse_hold(id, TODAY);
                let before = account.entries().len();
                assert!(account.reverse_hold(id, TODAY).is_err());
                assert_eq!(account.entries().len(), before);
            }
        }
    }
}

proptest! {
    #[test]
    fn inv_b6_inv_b15_held_stays_between_zero_and_agreed_and_every_account_restores(
        ops in prop::collection::vec(op(), 0..40)
    ) {
        let mut account = DepositAccount::new(LeaseId::from_raw(1), ils());
        for op in &ops {
            let entries_before = account.entries().to_vec();
            apply(&mut account, op);
            prop_assert!(account.entries().starts_with(&entries_before), "an entry was changed or removed");

            let held = account.held().unwrap().minor();
            prop_assert!(held >= 0, "held {} below zero", held);
            prop_assert!(held <= AGREED, "held {} above agreed", held);
            prop_assert_eq!(account.still_to_come(shekels(AGREED)).unwrap().minor(), AGREED - held);

            prop_assert_eq!(DepositAccount::restore(account.to_parts()), Ok(account.clone()));
        }
    }
}
