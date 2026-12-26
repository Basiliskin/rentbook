use rentbook_core::billing::domain::EntryKind;

use super::MappingError;

/// How an allocation row stores its kind; `Released` keeps the cancelled position in its own column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoredAllocationKind {
    Applied,
    Released,
}

/// How a deposit entry row stores its kind; the row's other columns carry the entry's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoredDepositKind {
    Hold,
    HoldReversal,
    Deduction,
    DeductionReversal,
    Refund,
    RefundReversal,
}

/// How a Deduction row stores its kind; `UnpaidRent` keeps its paired ledger entry in its own
/// column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StoredDeductionKind {
    UnpaidRent,
    Damage,
    Cleaning,
    Other,
}

pub(crate) fn entry_kind_text(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::OpeningBalance => "OPENING_BALANCE",
        EntryKind::RentCharge => "RENT_CHARGE",
        EntryKind::Payment => "PAYMENT",
        EntryKind::Adjustment => "ADJUSTMENT",
        EntryKind::Reversal => "REVERSAL",
        EntryKind::WriteOff => "WRITE_OFF",
        EntryKind::DepositTransfer => "DEPOSIT_TRANSFER",
    }
}

pub(crate) fn entry_kind_from_text(text: &str) -> Result<EntryKind, MappingError> {
    match text {
        "OPENING_BALANCE" => Ok(EntryKind::OpeningBalance),
        "RENT_CHARGE" => Ok(EntryKind::RentCharge),
        "PAYMENT" => Ok(EntryKind::Payment),
        "ADJUSTMENT" => Ok(EntryKind::Adjustment),
        "REVERSAL" => Ok(EntryKind::Reversal),
        "WRITE_OFF" => Ok(EntryKind::WriteOff),
        "DEPOSIT_TRANSFER" => Ok(EntryKind::DepositTransfer),
        other => Err(MappingError::UnknownEntryKind(other.to_owned())),
    }
}

pub(crate) fn allocation_kind_text(kind: StoredAllocationKind) -> &'static str {
    match kind {
        StoredAllocationKind::Applied => "APPLIED",
        StoredAllocationKind::Released => "RELEASED",
    }
}

pub(crate) fn allocation_kind_from_text(text: &str) -> Result<StoredAllocationKind, MappingError> {
    match text {
        "APPLIED" => Ok(StoredAllocationKind::Applied),
        "RELEASED" => Ok(StoredAllocationKind::Released),
        other => Err(MappingError::UnknownAllocationKind(other.to_owned())),
    }
}

pub(crate) fn deposit_kind_text(kind: StoredDepositKind) -> &'static str {
    match kind {
        StoredDepositKind::Hold => "DEPOSIT_HOLD",
        StoredDepositKind::HoldReversal => "DEPOSIT_HOLD_REVERSAL",
        StoredDepositKind::Deduction => "DEPOSIT_DEDUCTION",
        StoredDepositKind::DeductionReversal => "DEPOSIT_DEDUCTION_REVERSAL",
        StoredDepositKind::Refund => "DEPOSIT_REFUND",
        StoredDepositKind::RefundReversal => "DEPOSIT_REFUND_REVERSAL",
    }
}

pub(crate) fn deposit_kind_from_text(text: &str) -> Result<StoredDepositKind, MappingError> {
    match text {
        "DEPOSIT_HOLD" => Ok(StoredDepositKind::Hold),
        "DEPOSIT_HOLD_REVERSAL" => Ok(StoredDepositKind::HoldReversal),
        "DEPOSIT_DEDUCTION" => Ok(StoredDepositKind::Deduction),
        "DEPOSIT_DEDUCTION_REVERSAL" => Ok(StoredDepositKind::DeductionReversal),
        "DEPOSIT_REFUND" => Ok(StoredDepositKind::Refund),
        "DEPOSIT_REFUND_REVERSAL" => Ok(StoredDepositKind::RefundReversal),
        other => Err(MappingError::UnknownDepositKind(other.to_owned())),
    }
}

pub(crate) fn deduction_kind_text(kind: StoredDeductionKind) -> &'static str {
    match kind {
        StoredDeductionKind::UnpaidRent => "UNPAID_RENT",
        StoredDeductionKind::Damage => "DAMAGE",
        StoredDeductionKind::Cleaning => "CLEANING",
        StoredDeductionKind::Other => "OTHER",
    }
}

pub(crate) fn deduction_kind_from_text(text: &str) -> Result<StoredDeductionKind, MappingError> {
    match text {
        "UNPAID_RENT" => Ok(StoredDeductionKind::UnpaidRent),
        "DAMAGE" => Ok(StoredDeductionKind::Damage),
        "CLEANING" => Ok(StoredDeductionKind::Cleaning),
        "OTHER" => Ok(StoredDeductionKind::Other),
        other => Err(MappingError::UnknownDeductionKind(other.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_kind_has_fixed_text_that_reads_back() {
        for (kind, text) in [
            (EntryKind::OpeningBalance, "OPENING_BALANCE"),
            (EntryKind::RentCharge, "RENT_CHARGE"),
            (EntryKind::Payment, "PAYMENT"),
            (EntryKind::Adjustment, "ADJUSTMENT"),
            (EntryKind::Reversal, "REVERSAL"),
            (EntryKind::WriteOff, "WRITE_OFF"),
            (EntryKind::DepositTransfer, "DEPOSIT_TRANSFER"),
        ] {
            assert_eq!(entry_kind_text(kind), text);
            assert_eq!(entry_kind_from_text(text).unwrap(), kind);
        }
    }

    #[test]
    fn every_allocation_kind_has_fixed_text_that_reads_back() {
        for (kind, text) in [
            (StoredAllocationKind::Applied, "APPLIED"),
            (StoredAllocationKind::Released, "RELEASED"),
        ] {
            assert_eq!(allocation_kind_text(kind), text);
            assert_eq!(allocation_kind_from_text(text).unwrap(), kind);
        }
    }

    #[test]
    fn every_deposit_kind_has_fixed_text_that_reads_back() {
        for (kind, text) in [
            (StoredDepositKind::Hold, "DEPOSIT_HOLD"),
            (StoredDepositKind::HoldReversal, "DEPOSIT_HOLD_REVERSAL"),
            (StoredDepositKind::Deduction, "DEPOSIT_DEDUCTION"),
            (
                StoredDepositKind::DeductionReversal,
                "DEPOSIT_DEDUCTION_REVERSAL",
            ),
            (StoredDepositKind::Refund, "DEPOSIT_REFUND"),
            (StoredDepositKind::RefundReversal, "DEPOSIT_REFUND_REVERSAL"),
        ] {
            assert_eq!(deposit_kind_text(kind), text);
            assert_eq!(deposit_kind_from_text(text).unwrap(), kind);
        }
    }

    #[test]
    fn every_deduction_kind_has_fixed_text_that_reads_back() {
        for (kind, text) in [
            (StoredDeductionKind::UnpaidRent, "UNPAID_RENT"),
            (StoredDeductionKind::Damage, "DAMAGE"),
            (StoredDeductionKind::Cleaning, "CLEANING"),
            (StoredDeductionKind::Other, "OTHER"),
        ] {
            assert_eq!(deduction_kind_text(kind), text);
            assert_eq!(deduction_kind_from_text(text).unwrap(), kind);
        }
    }

    #[test]
    fn unknown_or_differently_cased_text_is_rejected() {
        for bad in ["REFUND", "RentCharge", "rent_charge", ""] {
            assert!(
                matches!(
                    entry_kind_from_text(bad),
                    Err(MappingError::UnknownEntryKind(ref text)) if text == bad
                ),
                "{bad:?} accepted"
            );
        }
        for bad in ["APPLY", "Released", ""] {
            assert!(
                matches!(
                    allocation_kind_from_text(bad),
                    Err(MappingError::UnknownAllocationKind(ref text)) if text == bad
                ),
                "{bad:?} accepted"
            );
        }
        for bad in [
            "HOLD",
            "DepositHold",
            "deposit_hold",
            "DEPOSIT_TRANSFER",
            "DEDUCTION",
            "Refund",
            "",
        ] {
            assert!(
                matches!(
                    deposit_kind_from_text(bad),
                    Err(MappingError::UnknownDepositKind(ref text)) if text == bad
                ),
                "{bad:?} accepted"
            );
        }
        for bad in ["UnpaidRent", "unpaid_rent", "Damage", "RENT", ""] {
            assert!(
                matches!(
                    deduction_kind_from_text(bad),
                    Err(MappingError::UnknownDeductionKind(ref text)) if text == bad
                ),
                "{bad:?} accepted"
            );
        }
    }
}
