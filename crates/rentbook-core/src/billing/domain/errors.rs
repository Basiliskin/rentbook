use thiserror::Error;

use time::Date;

use crate::shared::{LedgerEntryId, Money, MoneyError, RentPeriod, RentPeriodError};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BillingError {
    #[error(transparent)]
    Money(#[from] MoneyError),
    #[error(transparent)]
    Period(#[from] RentPeriodError),
    #[error("a rent charge must be greater than zero, got {0:?}")]
    NonPositiveRentCharge(Money),
    #[error("a payment must be greater than zero, got {0:?}")]
    NonPositivePayment(Money),
    #[error("an adjustment must not be zero")]
    ZeroAdjustment,
    #[error("an adjustment needs a note saying why it was made")]
    MissingAdjustmentNote,
    #[error("an opening balance can only be posted on a ledger with no entries")]
    OpeningBalanceNotFirst,
    #[error("entry dated {date} is before the opening balance dated {opening}")]
    DatedBeforeOpeningBalance { date: Date, opening: Date },
    #[error("no entry {0:?} in this ledger")]
    UnknownEntry(LedgerEntryId),
    #[error("entry {0:?} is a reversal and cannot itself be reversed")]
    CannotReverseReversal(LedgerEntryId),
    #[error("entry {0:?} has already been reversed")]
    AlreadyReversed(LedgerEntryId),
    #[error("entry {0:?} is not a charge")]
    NotACharge(LedgerEntryId),
    #[error("entry {0:?} is not a payment or other credit-side entry")]
    NotCreditSide(LedgerEntryId),
    #[error("a write-off or deposit transfer must be greater than zero, got {0:?}")]
    NonPositiveCredit(Money),
    #[error("{amount:?} is more than the {outstanding:?} still owed on this lease")]
    ExceedsOutstanding { amount: Money, outstanding: Money },
    #[error("this lease has no unpaid charge to apply the amount to")]
    NoOpenCharge,
    #[error("a write-off needs a reason")]
    MissingWriteOffReason,
    #[error("debt can only be written off on an ended lease")]
    LeaseNotEnded,
    #[error("rent for {0} is already posted on this ledger")]
    RentAlreadyPosted(RentPeriod),
    #[error("stored ledger parts are inconsistent: {0}")]
    InconsistentParts(InconsistentLedgerParts),
    #[error("the tracking start cannot be before the lease starts")]
    TrackingStartBeforeTermStart,
    #[error("the tracking start cannot be in the future")]
    TrackingStartInFuture,
    #[error("this lease already has a tracking start")]
    TrackingStartAlreadySet,
    #[error("this lease needs a tracking start before it can be billed")]
    LeaseNeedsTrackingStart,
    #[error("this lease is not billed yet")]
    LeaseNotBilledYet,
}

/// What was wrong with a stored ledger that no command could have produced.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InconsistentLedgerParts {
    #[error("entry at position {position} has id {found:?}, expected {expected:?}")]
    EntryIdOutOfSequence {
        position: usize,
        expected: LedgerEntryId,
        found: LedgerEntryId,
    },
    #[error("rent charge {0:?} has no period")]
    RentChargeWithoutPeriod(LedgerEntryId),
    #[error("reversal {0:?} names no entry it reverses")]
    ReversalWithoutTarget(LedgerEntryId),
    #[error("entry {0:?} differs from what replaying it produces")]
    EntryDiffersFromReplay(LedgerEntryId),
    #[error("allocation {position} releases allocation {released}, which does not exist")]
    ReleaseOfMissingAllocation { position: usize, released: usize },
    #[error("allocation {position} releases allocation {released}, which is not earlier")]
    ReleaseOfLaterAllocation { position: usize, released: usize },
    #[error("allocation {position} differs from what replaying the entries produces")]
    AllocationDiffersFromReplay { position: usize },
}
