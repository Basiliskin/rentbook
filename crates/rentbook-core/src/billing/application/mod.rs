//! Billing application layer: the ports Billing owns, rent posting, tracking starts,
//! payments, adjustments, undone entries, write-offs, the Arrears view, deposits received and
//! their settlement.

mod arrears;
mod deposit_account;
mod deposit_settlement;
#[cfg(test)]
mod deposit_settlement_tests;
#[cfg(test)]
mod fake_tracking;
mod last_posted_rent_period;
mod lease_account;
mod ledger_adjustment;
mod ledger_undo;
#[cfg(test)]
mod one_lease;
mod ports;
mod rent_poster;
#[cfg(test)]
pub(crate) mod settled_lease;
mod tracking_start;
mod write_off;

pub use arrears::{arrears, ArrearsRow, ArrearsView, InCreditRow, OverdueCharge};
pub use deposit_account::{
    deposit_view, record_deposit_hold, reverse_deposit_hold, DepositLine, DepositView,
};
pub use deposit_settlement::{
    record_deduction, record_refund, reverse_settlement, NewDeduction, NewDeductionKind, NewRefund,
    SettlementStores,
};
pub use last_posted_rent_period::{LastPostedRentPeriodQuery, LedgerLastPostedRentPeriod};
pub use lease_account::{
    lease_ledger_view, preview_payment, record_lease_payment, LedgerLine, LedgerView, Payment,
    PaymentAllocation, PaymentSplit,
};
pub use ledger_adjustment::{add_lease_adjustment, Adjustment, AdjustmentEffect};
pub use ledger_undo::reverse_lease_entry;
pub use ports::{
    DepositAccountRepository, DepositAccountRepositoryError, LeaseLedgerRepository,
    LeaseTrackingRepository, LeaseTrackingRepositoryError, LedgerRepositoryError,
};
pub use rent_poster::post_due_rent;
pub use tracking_start::{
    apply_pending_opening_balance, record_new_lease_tracking, set_tracking_start,
};
pub use write_off::write_off;
