use thiserror::Error;

use time::Date;

use crate::shared::{Currency, LeaseId, Money, RentPeriod, RentPeriodError};

use super::lease_status::LeaseStatus;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LeasingError {
    #[error("rent must be greater than zero, got {0:?}")]
    NonPositiveRent(Money),
    #[error("rent currency {found} does not match the schedule's {expected}")]
    RentCurrencyMismatch { expected: Currency, found: Currency },
    #[error("rent change from {effective_from} is retroactive: {first_unposted} is the first period without posted rent")]
    RetroactiveRentChange {
        effective_from: RentPeriod,
        first_unposted: RentPeriod,
    },
    #[error("rent change from {effective_from} must come after the latest change from {latest}")]
    RentChangeNotAfterLatest {
        effective_from: RentPeriod,
        latest: RentPeriod,
    },
    #[error("lease term must start before it ends: {start} is not before {end}")]
    TermStartNotBeforeEnd { start: Date, end: Date },
    #[error("actual end {actual_end} is before the term start {term_start}")]
    ActualEndBeforeTermStart { actual_end: Date, term_start: Date },
    #[error("due day {0} must be between 1 and 28")]
    InvalidDueDay(u8),
    #[error("deposit must not be negative, got {0:?}")]
    NegativeDeposit(Money),
    #[error("cannot {operation} a lease that is {status}")]
    InvalidTransition {
        status: LeaseStatus,
        operation: &'static str,
    },
    #[error("lease {lease_id:?} overlaps lease {conflicting_lease_id:?} on the same unit")]
    LeaseOverlap {
        lease_id: LeaseId,
        conflicting_lease_id: LeaseId,
    },
    #[error("lease {renewal_id:?} is not a renewal of lease {lease_id:?}")]
    NotARenewalOf {
        lease_id: LeaseId,
        renewal_id: LeaseId,
    },
    #[error(transparent)]
    Period(#[from] RentPeriodError),
}
