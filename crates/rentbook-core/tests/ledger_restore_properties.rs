mod common;

use common::ledger_ops::{
    allocation_op, apply_reversing_any_entry, day, ils, op, opening_balance, shekels, Op,
};
use proptest::prelude::*;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::shared::LeaseId;

fn any_op() -> impl Strategy<Value = Op> {
    prop_oneof![op(), allocation_op()]
}

proptest! {
    #[test]
    fn restore_round_trips_every_ledger_the_commands_produce(
        opening in opening_balance(),
        ops in proptest::collection::vec(any_op(), 0..60),
    ) {
        let mut ledger = LeaseLedger::new(LeaseId::from_raw(1), ils());
        if let Some((amount, d)) = opening {
            ledger.post_opening_balance(day(d), shekels(amount), None).unwrap();
        }

        for op in &ops {
            let _ = apply_reversing_any_entry(&mut ledger, op);
            prop_assert_eq!(
                LeaseLedger::restore(ledger.to_parts()),
                Ok(ledger.clone()),
                "after {:?}", op
            );
        }
    }
}
