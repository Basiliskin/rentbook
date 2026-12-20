//! Billing application layer: the ports Billing owns, rent posting, tracking starts,
//! payments, write-offs, the Arrears view and deposits received.

mod arrears;
mod deposit_account;
#[cfg(test)]
mod fake_tracking;
mod last_posted_rent_period;
mod lease_account;
mod ports;
mod rent_poster;
mod tracking_start;
mod write_off;

pub use arrears::{arrears, ArrearsRow, ArrearsView, InCreditRow, OverdueCharge};
pub use deposit_account::{
    deposit_view, record_deposit_hold, reverse_deposit_hold, DepositLine, DepositView,
};
pub use last_posted_rent_period::{LastPostedRentPeriodQuery, LedgerLastPostedRentPeriod};
pub use lease_account::{
    lease_ledger_view, preview_payment, record_lease_payment, LedgerLine, LedgerView, Payment,
    PaymentAllocation, PaymentSplit,
};
pub use ports::{
    DepositAccountRepository, DepositAccountRepositoryError, LeaseLedgerRepository,
    LeaseTrackingRepository, LeaseTrackingRepositoryError, LedgerRepositoryError,
};
pub use rent_poster::post_due_rent;
pub use tracking_start::{
    apply_pending_opening_balance, record_new_lease_tracking, set_tracking_start,
};
pub use write_off::write_off;
