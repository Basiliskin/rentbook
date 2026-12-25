use thiserror::Error;

use time::Date;

use crate::shared::{Currency, LeaseId, Money, RentPeriod, RentPeriodError, TenantId, UnitId};

use super::lease_status::{EndReason, LeaseStatus};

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
    #[error("notice period of {0} days must be at least 1 day and keep the Notice Deadline inside the term")]
    NoticePeriodOutOfRange(u16),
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
    #[error("a renewal must be on unit {prior_unit_id:?}, the unit of the lease it renews, not {renewal_unit_id:?}")]
    RenewalOnDifferentUnit {
        prior_unit_id: UnitId,
        renewal_unit_id: UnitId,
    },
    #[error("this lease already has a renewal waiting to start")]
    RenewalAlreadyPending,
    #[error("a renewal cannot start before today")]
    RenewalStartsInPast,
    #[error("a lease needs at least one tenant")]
    NoTenants,
    #[error("a tenant needs a display name")]
    EmptyTenantName,
    #[error("the tenant email address is not well formed")]
    InvalidTenantEmail,
    #[error("unit {0:?} is not on record")]
    UnknownUnit(UnitId),
    #[error("tenant {0:?} is not on record")]
    UnknownTenant(TenantId),
    #[error("stored lease parts are inconsistent: {0}")]
    InconsistentParts(InconsistentParts),
    #[error(transparent)]
    Period(#[from] RentPeriodError),
}

/// The rule a stored lease or rent schedule broke when it was restored.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InconsistentParts {
    #[error("the rent schedule has no entries")]
    EmptyRentSchedule,
    #[error(
        "the rent schedule starts at {schedule_start}, not at the term's start period {term_start}"
    )]
    ScheduleNotAtTermStart {
        schedule_start: RentPeriod,
        term_start: RentPeriod,
    },
    #[error(
        "a {status} lease cannot have end reason {end_reason:?} and actual end {actual_end:?}"
    )]
    StatusMismatch {
        status: LeaseStatus,
        end_reason: Option<EndReason>,
        actual_end: Option<Date>,
    },
    #[error("lease {0:?} cannot be a renewal of itself")]
    RenewedFromItself(LeaseId),
}
