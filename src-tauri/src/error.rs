use rentbook_core::application::AppError;
use rentbook_core::billing::domain::{BillingError, DepositError};
use rentbook_core::documents::domain::DocumentsError;
use rentbook_core::expenses::domain::ExpensesError;
use rentbook_core::leasing::domain::LeasingError;
use rentbook_core::properties::domain::PropertiesError;
use rentbook_vault::VaultError;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ErrorKind {
    WrongPassword,
    WrongRecoveryKey,
    WrongWordCount,
    UnknownRecoveryWord,
    BadRecoveryChecksum,
    EmptyPassword,
    AlreadySetUp,
    NotSetUp,
    NotConfirmed,
    LeftoverDatabase,
    MissingDatabase,
    DamagedVault,
    SchemaTooNew,
    Storage,
    Locked,
    WrongState,
    InvalidCurrency,
    Internal,
    Domain,
    DuplicateUnitLabel,
    Validation,
    LeaseOverlap,
    UnknownUnit,
    UnknownTenant,
    InvalidDueDay,
    InvalidTerm,
    InvalidTransition,
    InvalidBeds,
    InvalidBaths,
    InvalidArea,
    NoTenants,
    InvalidEmail,
    MissingStreet,
    MissingCity,
    InvalidCountry,
    ActualEndBeforeTermStart,
    RetroactiveRentChange,
    RentChangeNotAfterLatest,
    RentCurrencyMismatch,
    RenewalOnDifferentUnit,
    RenewalAlreadyPending,
    RenewalStartsInPast,
    TrackingStartBeforeTermStart,
    TrackingStartInFuture,
    TrackingStartAlreadySet,
    LeaseNeedsTrackingStart,
    PaymentBeforeTrackingStart,
    NonPositivePayment,
    LeaseNotBilledYet,
    LeaseNotEnded,
    MissingWriteOffReason,
    WriteOffExceedsOwed,
    NoOpenCharge,
    DocumentTooLarge,
    DocumentNotViewable,
    DocumentFileMissing,
    UnknownLinkedEntity,
    DocumentNotFound,
    DocumentAlreadyStored,
}

const EXPORT_NOT_SAVED: &str = "the export was not saved; check that the chosen disk has enough \
    free space and that you can write to it. Some disks, such as FAT32 USB sticks, cannot hold a \
    file larger than 4 GiB; if so, choose another disk";

const IMPORT_NOT_FINISHED: &str = "nothing was imported; check that the export file can still be \
    read and that this computer has enough free space";

const RESTORE_NOT_FINISHED: &str = "the export was not restored and your current records are \
    unchanged; check that the export file can still be read and that this computer has enough \
    free space";

const GO_BACK_NOT_FINISHED: &str = "Rentbook could not go back to the safety copy and your \
    current records are unchanged; check that this computer has enough free space";

const SAFETY_COPY_NOT_DELETED: &str = "the safety copy could not be deleted; your current records \
    are unchanged";

const DOCUMENT_FAILED_DURING_EXPORT: &str = "a document's file could not be read while it was \
    being copied, so nothing was saved; export again";

/// What the webview sees of a failure: a stable kind to branch on and text to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_document_id: Option<u64>,
}

impl CommandError {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            existing_document_id: None,
        }
    }

    pub fn locked() -> Self {
        Self::new(ErrorKind::Locked, "the vault is locked")
    }

    pub fn wrong_state(message: &str) -> Self {
        Self::new(ErrorKind::WrongState, message)
    }

    pub fn invalid_currency() -> Self {
        Self::new(
            ErrorKind::InvalidCurrency,
            "choose one of the supported currencies",
        )
    }

    pub fn invalid_country() -> Self {
        Self::new(ErrorKind::InvalidCountry, "choose a country from the list")
    }

    pub fn internal() -> Self {
        Self::new(ErrorKind::Internal, "the request could not be completed")
    }

    fn storage() -> Self {
        Self::new(
            ErrorKind::Storage,
            "the vault files could not be read or written",
        )
    }

    fn domain(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Domain, message)
    }

    pub fn validation(message: &str) -> Self {
        Self::new(ErrorKind::Validation, message)
    }

    pub fn document_not_viewable() -> Self {
        Self::new(
            ErrorKind::DocumentNotViewable,
            "only images and PDF files can be shown here",
        )
    }

    /// The text for a failed export. Nearly every I/O error here comes from the chosen disk, so it
    /// is about that disk and not about the vault files.
    pub fn export_failed(error: VaultError) -> Self {
        match error {
            VaultError::Io(_) => Self::new(ErrorKind::Storage, EXPORT_NOT_SAVED),
            VaultError::BlobMissing | VaultError::BlobTampered => {
                Self::new(Self::from(error).kind, DOCUMENT_FAILED_DURING_EXPORT)
            }
            other => other.into(),
        }
    }

    /// A full disk can surface from SQLite as well as from a file write, so both get the text
    /// that says the records in use are safe.
    pub fn restore_failed(error: VaultError) -> Self {
        match error {
            VaultError::Io(_) | VaultError::Sqlite(_) => {
                Self::new(ErrorKind::Storage, RESTORE_NOT_FINISHED)
            }
            other => other.into(),
        }
    }

    pub fn go_back_failed(error: VaultError) -> Self {
        match error {
            VaultError::Io(_) | VaultError::Sqlite(_) => {
                Self::new(ErrorKind::Storage, GO_BACK_NOT_FINISHED)
            }
            other => other.into(),
        }
    }

    pub fn delete_failed(error: VaultError) -> Self {
        match error {
            VaultError::Io(_) | VaultError::Sqlite(_) => {
                Self::new(ErrorKind::Storage, SAFETY_COPY_NOT_DELETED)
            }
            other => other.into(),
        }
    }

    pub fn import_failed(error: VaultError) -> Self {
        match error {
            VaultError::Io(_) => Self::new(ErrorKind::Storage, IMPORT_NOT_FINISHED),
            other => other.into(),
        }
    }
}

impl From<VaultError> for CommandError {
    fn from(error: VaultError) -> Self {
        let kind = match &error {
            VaultError::WrongPassword => ErrorKind::WrongPassword,
            VaultError::WrongRecoveryKey => ErrorKind::WrongRecoveryKey,
            VaultError::WrongWordCount(_) => ErrorKind::WrongWordCount,
            VaultError::UnknownRecoveryWord { .. } => ErrorKind::UnknownRecoveryWord,
            VaultError::BadRecoveryChecksum => ErrorKind::BadRecoveryChecksum,
            VaultError::EmptyPassword => ErrorKind::EmptyPassword,
            VaultError::AlreadySetUp => ErrorKind::AlreadySetUp,
            VaultError::NotSetUp => ErrorKind::NotSetUp,
            VaultError::NotConfirmed => ErrorKind::NotConfirmed,
            VaultError::LeftoverDatabase => ErrorKind::LeftoverDatabase,
            VaultError::MissingDatabase => ErrorKind::MissingDatabase,
            VaultError::SchemaTooNew { .. } => ErrorKind::SchemaTooNew,
            VaultError::MalformedWrappedKey
            | VaultError::MalformedKeyfile
            | VaultError::UnsupportedKeyfileVersion(_)
            | VaultError::InvalidKdfParams(_)
            | VaultError::WrongDatabaseKey
            | VaultError::InvalidMigrationList { .. }
            | VaultError::CorruptSettings
            | VaultError::MalformedSnapshot
            | VaultError::UnsupportedSnapshotVersion(_)
            | VaultError::SnapshotTampered
            | VaultError::SnapshotDigestMismatch
            | VaultError::BlobTampered
            | VaultError::InvalidBlobAddress
            | VaultError::IntegrityCheckFailed
            | VaultError::SafetyCopyIncomplete
            | VaultError::SafetyCopyDamaged => ErrorKind::DamagedVault,
            VaultError::BlobMissing => ErrorKind::DocumentFileMissing,
            VaultError::ProfileInUse
            | VaultError::WrongProfileLock
            | VaultError::RestoreUnsupported
            | VaultError::NotARealFolder
            | VaultError::NoSafetyCopy => ErrorKind::WrongState,
            VaultError::Io(_) | VaultError::Sqlite(_) | VaultError::RestoreUndoFailed => {
                ErrorKind::Storage
            }
        };
        // I/O and SQLite errors can name file paths, which stay out of the webview.
        match kind {
            ErrorKind::Storage if !matches!(error, VaultError::RestoreUndoFailed) => {
                Self::storage()
            }
            ErrorKind::DocumentFileMissing => Self::new(kind, "file not available in this profile"),
            _ => Self::new(kind, error.to_string()),
        }
    }
}

// Core error texts carry Debug-formatted ids and storage details, so every message here is
// written for the user instead of passed through.
impl From<AppError> for CommandError {
    fn from(error: AppError) -> Self {
        match error {
            AppError::Properties(error) => properties_refusal(error),
            AppError::PropertyNotFound(_) => Self::domain("that property is not on record"),
            AppError::UnitNotFound(_) => Self::domain("that unit is not on record"),
            AppError::TenantNotFound(_) => Self::domain("that tenant is not on record"),
            AppError::LeaseNotFound(_) => Self::domain("that lease is not on record"),
            AppError::ExpenseNotFound(_) => Self::domain("that expense is not on record"),
            AppError::VendorNotFound(_) => Self::domain("that vendor is not on record"),
            AppError::DocumentNotFound(_) => Self::new(
                ErrorKind::DocumentNotFound,
                "that document is not on record",
            ),
            AppError::UnknownLinkedEntity(_) => Self::new(
                ErrorKind::UnknownLinkedEntity,
                "the record to file this document under is not on record",
            ),
            AppError::Documents(error) => documents_refusal(error),
            AppError::Expenses(error) => expenses_refusal(error),
            AppError::PropertyAlreadyExists(_)
            | AppError::TenantAlreadyExists(_)
            | AppError::LeaseAlreadyExists(_) => {
                Self::domain("a record with that number already exists")
            }
            AppError::Leasing(error) => leasing_refusal(error),
            AppError::Billing(error) => billing_refusal(error),
            AppError::Deposit(error) => deposit_refusal(error),
            AppError::Period(_) => {
                Self::domain("the change breaks one of the rules for these records")
            }
            AppError::HandlerFailed(_) => Self::internal(),
            AppError::Storage(_) => Self::storage(),
        }
    }
}

fn leasing_refusal(error: LeasingError) -> CommandError {
    match error {
        LeasingError::EmptyTenantName => CommandError::validation("a tenant needs a name"),
        LeasingError::NoTenants => {
            CommandError::new(ErrorKind::NoTenants, "a lease needs at least one tenant")
        }
        LeasingError::InvalidTenantEmail => CommandError::new(
            ErrorKind::InvalidEmail,
            "that email address does not look right",
        ),
        LeasingError::NonPositiveRent(_) => CommandError::validation("rent must be more than zero"),
        LeasingError::NegativeDeposit(_) => {
            CommandError::validation("a deposit cannot be negative")
        }
        LeasingError::NoticePeriodOutOfRange(_) => CommandError::validation(
            "the notice period must be at least one day and keep the Notice Deadline inside the lease term",
        ),
        LeasingError::LeaseOverlap { .. } => CommandError::new(
            ErrorKind::LeaseOverlap,
            "another signed or active lease already covers some of these dates on this unit",
        ),
        LeasingError::UnknownUnit(_) => {
            CommandError::new(ErrorKind::UnknownUnit, "that unit is not on record")
        }
        LeasingError::UnknownTenant(_) => CommandError::new(
            ErrorKind::UnknownTenant,
            "one of the chosen tenants is not on record",
        ),
        LeasingError::InvalidDueDay(_) => CommandError::new(
            ErrorKind::InvalidDueDay,
            "the due day must be between 1 and 28",
        ),
        LeasingError::TermStartNotBeforeEnd { .. } => CommandError::new(
            ErrorKind::InvalidTerm,
            "the lease must start before it ends",
        ),
        LeasingError::ActualEndBeforeTermStart { .. } => CommandError::new(
            ErrorKind::ActualEndBeforeTermStart,
            "a lease cannot end before it starts",
        ),
        LeasingError::RetroactiveRentChange { .. } => CommandError::new(
            ErrorKind::RetroactiveRentChange,
            "rent for that month has already been charged; choose a later month",
        ),
        LeasingError::RentChangeNotAfterLatest { .. } => CommandError::new(
            ErrorKind::RentChangeNotAfterLatest,
            "the new rent must start after the month of the latest rent change",
        ),
        LeasingError::RentCurrencyMismatch { .. } => CommandError::new(
            ErrorKind::RentCurrencyMismatch,
            "the new rent must be in the lease's currency",
        ),
        LeasingError::RenewalOnDifferentUnit { .. } => CommandError::new(
            ErrorKind::RenewalOnDifferentUnit,
            "a renewal must be for the same unit as the lease it renews",
        ),
        LeasingError::RenewalAlreadyPending => CommandError::new(
            ErrorKind::RenewalAlreadyPending,
            "this lease already has a renewal waiting to start",
        ),
        LeasingError::RenewalStartsInPast => CommandError::new(
            ErrorKind::RenewalStartsInPast,
            "a renewal cannot start before today",
        ),
        LeasingError::InvalidTransition { operation, .. } => {
            CommandError::new(ErrorKind::InvalidTransition, transition_refusal(operation))
        }
        _ => CommandError::domain("the change breaks one of the rules for these records"),
    }
}

fn billing_refusal(error: BillingError) -> CommandError {
    match error {
        BillingError::TrackingStartBeforeTermStart => CommandError::new(
            ErrorKind::TrackingStartBeforeTermStart,
            "the tracking start cannot be before the lease starts",
        ),
        BillingError::TrackingStartInFuture => CommandError::new(
            ErrorKind::TrackingStartInFuture,
            "the tracking start cannot be in the future",
        ),
        BillingError::TrackingStartAlreadySet => CommandError::new(
            ErrorKind::TrackingStartAlreadySet,
            "this lease already has a tracking start",
        ),
        BillingError::LeaseNeedsTrackingStart => CommandError::new(
            ErrorKind::LeaseNeedsTrackingStart,
            "this lease needs a tracking start before its ledger can be changed",
        ),
        BillingError::DatedBeforeOpeningBalance { .. } => CommandError::new(
            ErrorKind::PaymentBeforeTrackingStart,
            "the date cannot be before the lease's tracking start",
        ),
        BillingError::NonPositivePayment(_) => CommandError::new(
            ErrorKind::NonPositivePayment,
            "a payment must be more than zero",
        ),
        BillingError::LeaseNotBilledYet => CommandError::new(
            ErrorKind::LeaseNotBilledYet,
            "the ledger can be changed once the lease has started",
        ),
        BillingError::LeaseNotEnded => CommandError::new(
            ErrorKind::LeaseNotEnded,
            "debt can only be written off on an ended lease",
        ),
        BillingError::MissingWriteOffReason => CommandError::new(
            ErrorKind::MissingWriteOffReason,
            "a write-off needs a reason",
        ),
        BillingError::ExceedsOutstanding { .. } => CommandError::new(
            ErrorKind::WriteOffExceedsOwed,
            "that is more than this lease still owes",
        ),
        BillingError::NoOpenCharge => {
            CommandError::new(ErrorKind::NoOpenCharge, "this lease has no unpaid charge")
        }
        BillingError::NonPositiveAdjustment(_) => {
            CommandError::validation("an adjustment must be more than zero")
        }
        BillingError::AdjustmentInFuture => {
            CommandError::validation("an adjustment cannot be dated after today")
        }
        BillingError::MissingAdjustmentNote => {
            CommandError::validation("an adjustment needs a note saying why it was made")
        }
        BillingError::AdjustmentNoteTooLong => {
            CommandError::validation("an adjustment note can be at most two thousand characters")
        }
        BillingError::UnknownEntry(_) => CommandError::domain("that ledger line is not on record"),
        BillingError::AlreadyReversed(_) => {
            CommandError::domain("this ledger line has already been undone")
        }
        BillingError::EntryCannotBeUndone(_) => {
            CommandError::domain("only a payment, a rent charge or an adjustment can be undone")
        }
        _ => CommandError::domain("the change breaks one of the rules for these records"),
    }
}

fn deposit_refusal(error: DepositError) -> CommandError {
    match error {
        DepositError::HoldOnDraftLease => {
            CommandError::domain("a deposit can be recorded once the lease is signed")
        }
        DepositError::NonPositiveHold => {
            CommandError::validation("a deposit amount must be more than zero")
        }
        DepositError::HoldCurrencyDiffersFromAgreed => {
            CommandError::validation("a deposit must be in the currency of the agreed deposit")
        }
        DepositError::HoldReceivedInFuture => {
            CommandError::validation("the received date cannot be after today")
        }
        DepositError::HoldExceedsAgreed => {
            CommandError::domain("that is more than the agreed deposit still to come")
        }
        DepositError::UnknownDepositEntry => CommandError::domain("that deposit is not on record"),
        DepositError::DepositHoldAlreadyReversed => {
            CommandError::domain("this deposit has already been undone")
        }
        DepositError::CannotReverseDepositReversal => {
            CommandError::domain("undoing a deposit cannot itself be undone")
        }
        DepositError::HoldAlreadySettled => CommandError::domain(
            "part of this deposit was already kept or refunded; undo that deduction or refund first",
        ),
        DepositError::NotADepositHold => {
            CommandError::domain("only a deposit received can be undone this way")
        }
        DepositError::NonPositiveSettlement => {
            CommandError::validation("a deduction or refund must be more than zero")
        }
        DepositError::SettlementInOtherCurrency => {
            CommandError::validation("a deduction or refund must be in the currency of the deposit")
        }
        DepositError::SettlementExceedsHeld => {
            CommandError::domain("that is more than the deposit money still held")
        }
        DepositError::SettlementAlreadyReversed => {
            CommandError::domain("this deduction or refund has already been undone")
        }
        DepositError::NotADeductionOrRefund => {
            CommandError::domain("only a deduction or a refund can be undone this way")
        }
        DepositError::SettlementNotAllowedYet => CommandError::domain(
            "a deduction or refund can be recorded once the lease has ended and the tenant has moved out",
        ),
        DepositError::SettlementInFuture => {
            CommandError::validation("the date of a deduction or refund cannot be after today")
        }
        DepositError::SettlementBeforeMoveOut => CommandError::validation(
            "the date of a deduction or refund cannot be before the move-out date",
        ),
        DepositError::SettlementNoteTooLong => CommandError::validation(
            "a deduction or refund note can be at most two thousand characters",
        ),
        DepositError::MissingEvidence => CommandError::validation(
            "choose at least one document as evidence for this deduction",
        ),
        DepositError::EvidenceOnUnpaidRent => {
            CommandError::validation("a deduction for unpaid rent takes no evidence")
        }
        DepositError::LastEvidence => CommandError::domain(
            "a deduction would be left without evidence; look for the Evidence mark on the Documents page to see which documents to check, and undo that deduction first",
        ),
        DepositError::Money(_) | DepositError::InconsistentParts(_) => {
            CommandError::domain("the change breaks one of the rules for these records")
        }
    }
}

fn documents_refusal(error: DocumentsError) -> CommandError {
    match error {
        DocumentsError::TooLarge => CommandError::new(
            ErrorKind::DocumentTooLarge,
            "that file is too large; a document can be at most twenty-five megabytes",
        ),
        DocumentsError::EmptyName => CommandError::validation("a document needs a file name"),
        DocumentsError::NameTooLong => CommandError::validation(
            "a document name can be at most two hundred fifty-five characters",
        ),
        DocumentsError::NoteTooLong => {
            CommandError::validation("a document note can be at most two thousand characters")
        }
        DocumentsError::UnknownEntityKind => {
            CommandError::validation("that kind of record cannot hold documents")
        }
        DocumentsError::InvalidBlobAddress => CommandError::new(
            ErrorKind::DamagedVault,
            "a stored document address is malformed",
        ),
        DocumentsError::AlreadyStored(existing) => CommandError {
            existing_document_id: Some(existing.raw()),
            ..CommandError::new(
                ErrorKind::DocumentAlreadyStored,
                "this file is already stored as a document",
            )
        },
        DocumentsError::UnlinkedWithRecord => {
            CommandError::validation("choose either unlinked files or a record, not both")
        }
    }
}

fn expenses_refusal(error: ExpensesError) -> CommandError {
    match error {
        ExpensesError::NonPositiveAmount => {
            CommandError::validation("an expense amount must be above zero")
        }
        ExpensesError::NoteTooLong => {
            CommandError::validation("an expense note can be at most two thousand characters")
        }
        ExpensesError::UnitWithoutProperty => {
            CommandError::domain("choose the property the unit is on")
        }
        ExpensesError::UnitNotOnProperty => {
            CommandError::domain("that unit is not on the chosen property")
        }
        ExpensesError::UnknownUnit => CommandError::domain("that unit is not on record"),
        ExpensesError::UnknownProperty => CommandError::domain("that property is not on record"),
        ExpensesError::EmptyVendorName => CommandError::validation("a vendor needs a name"),
        ExpensesError::VendorNoteTooLong => {
            CommandError::validation("a vendor note can be at most two thousand characters")
        }
        ExpensesError::InvalidVendorEmail => CommandError::new(
            ErrorKind::InvalidEmail,
            "that email address does not look right",
        ),
        ExpensesError::DuplicateVendorName => {
            CommandError::domain("another vendor already has that name")
        }
        ExpensesError::VendorInUse => CommandError::domain(
            "an expense names this vendor, so it cannot be deleted; hide it instead",
        ),
        ExpensesError::VendorHidden => {
            CommandError::domain("that vendor is hidden; unhide it to choose it")
        }
        ExpensesError::UnknownVendor => CommandError::domain("that vendor is not on record"),
        ExpensesError::UnknownCategory => {
            CommandError::validation("choose one of the listed categories")
        }
        ExpensesError::EmptyCategoryName => {
            CommandError::validation("an expense category needs a name")
        }
        ExpensesError::CategoryNameTooLong => CommandError::validation(
            "an expense category name can be at most two hundred fifty-five characters",
        ),
        ExpensesError::DuplicateCategoryName => {
            CommandError::domain("another expense category already has that name")
        }
        ExpensesError::BuiltInCategory => {
            CommandError::domain("a built-in expense category cannot be deleted; rename it instead")
        }
        ExpensesError::CategoryInUse => {
            CommandError::domain("an expense is in this category, so it cannot be deleted")
        }
        ExpensesError::Money(_) => {
            CommandError::domain("the change breaks one of the rules for these records")
        }
    }
}

fn transition_refusal(operation: &str) -> &'static str {
    match operation {
        "sign" => "only a draft lease can be signed",
        "cancel" => "only a signed lease that has not started yet can be cancelled",
        "end" => "only an active lease can be ended",
        "change the rent of" => "the rent of an ended lease cannot be changed",
        "set the notice period of" => "the notice period of an ended lease cannot be set",
        "renew" => "only an active lease can be renewed",
        "discard" => "only a draft lease can be discarded",
        _ => "the lease is not in a state that allows this",
    }
}

fn properties_refusal(error: PropertiesError) -> CommandError {
    match error {
        PropertiesError::DuplicateUnitLabel(label) => CommandError::new(
            ErrorKind::DuplicateUnitLabel,
            format!("this property already has a unit labelled \"{label}\""),
        ),
        PropertiesError::MissingStreet => {
            CommandError::new(ErrorKind::MissingStreet, "an address needs a street")
        }
        PropertiesError::MissingCity => {
            CommandError::new(ErrorKind::MissingCity, "an address needs a city")
        }
        PropertiesError::InvalidCountryCode => CommandError::invalid_country(),
        PropertiesError::EmptyUnitLabel => CommandError::domain("a unit needs a label"),
        PropertiesError::DuplicateUnitId(_) => {
            CommandError::domain("a unit appears twice in this property")
        }
        PropertiesError::UnknownUnit(_) => {
            CommandError::domain("that unit is not in this property")
        }
        PropertiesError::BedsOutOfRange => CommandError::new(
            ErrorKind::InvalidBeds,
            "beds must be a whole number from 0 to 50",
        ),
        PropertiesError::BathsOutOfRange => CommandError::new(
            ErrorKind::InvalidBaths,
            "baths must be a whole number from 0 to 50",
        ),
        PropertiesError::AreaOutOfRange => CommandError::new(
            ErrorKind::InvalidArea,
            "area must be between 1 and 100000 m²",
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn expense_refusals_reuse_existing_kinds_and_name_no_id() {
        use rentbook_core::shared::{ExpenseId, MoneyError};

        let cases = [
            (
                AppError::ExpenseNotFound(ExpenseId::from_raw(731)),
                ErrorKind::Domain,
            ),
            (
                ExpensesError::NonPositiveAmount.into(),
                ErrorKind::Validation,
            ),
            (ExpensesError::NoteTooLong.into(), ErrorKind::Validation),
            (ExpensesError::UnitWithoutProperty.into(), ErrorKind::Domain),
            (ExpensesError::UnitNotOnProperty.into(), ErrorKind::Domain),
            (ExpensesError::UnknownUnit.into(), ErrorKind::Domain),
            (ExpensesError::UnknownProperty.into(), ErrorKind::Domain),
            (
                AppError::Expenses(ExpensesError::Money(MoneyError::Overflow)),
                ErrorKind::Domain,
            ),
        ];
        for (error, kind) in cases {
            let shown = CommandError::from(error);
            assert_eq!(shown.kind, kind, "{}", shown.message);
            assert!(
                !shown.message.chars().any(|c| c.is_ascii_digit()),
                "{}",
                shown.message
            );
            assert!(!shown.message.contains("Expense"), "{}", shown.message);
        }
    }

    #[test]
    fn deposit_refusals_reuse_existing_kinds_and_name_no_id() {
        use rentbook_core::billing::domain::InconsistentDepositParts;
        use rentbook_core::shared::MoneyError;

        let cases = [
            (DepositError::HoldOnDraftLease, ErrorKind::Domain),
            (DepositError::NonPositiveHold, ErrorKind::Validation),
            (
                DepositError::HoldCurrencyDiffersFromAgreed,
                ErrorKind::Validation,
            ),
            (DepositError::HoldReceivedInFuture, ErrorKind::Validation),
            (DepositError::HoldExceedsAgreed, ErrorKind::Domain),
            (DepositError::UnknownDepositEntry, ErrorKind::Domain),
            (DepositError::DepositHoldAlreadyReversed, ErrorKind::Domain),
            (
                DepositError::CannotReverseDepositReversal,
                ErrorKind::Domain,
            ),
            (DepositError::HoldAlreadySettled, ErrorKind::Domain),
            (DepositError::NotADepositHold, ErrorKind::Domain),
            (DepositError::NonPositiveSettlement, ErrorKind::Validation),
            (
                DepositError::SettlementInOtherCurrency,
                ErrorKind::Validation,
            ),
            (DepositError::SettlementExceedsHeld, ErrorKind::Domain),
            (DepositError::SettlementAlreadyReversed, ErrorKind::Domain),
            (DepositError::NotADeductionOrRefund, ErrorKind::Domain),
            (DepositError::SettlementNotAllowedYet, ErrorKind::Domain),
            (DepositError::SettlementInFuture, ErrorKind::Validation),
            (DepositError::SettlementBeforeMoveOut, ErrorKind::Validation),
            (DepositError::SettlementNoteTooLong, ErrorKind::Validation),
            (DepositError::MissingEvidence, ErrorKind::Validation),
            (DepositError::EvidenceOnUnpaidRent, ErrorKind::Validation),
            (DepositError::LastEvidence, ErrorKind::Domain),
            (DepositError::Money(MoneyError::Overflow), ErrorKind::Domain),
            (
                DepositError::InconsistentParts(InconsistentDepositParts::EntryReversedTwice {
                    position: 731,
                }),
                ErrorKind::Domain,
            ),
        ];
        for (error, kind) in cases {
            let shown = CommandError::from(AppError::from(error));
            assert_eq!(shown.kind, kind, "{}", shown.message);
            assert!(
                !shown.message.chars().any(|c| c.is_ascii_digit()),
                "{}",
                shown.message
            );
        }
    }

    #[test]
    fn ledger_correction_refusals_are_named_and_name_no_id() {
        use rentbook_core::shared::{Currency, LedgerEntryId, Money};
        use time::{Date, Month};

        let entry = LedgerEntryId::from_raw(731);
        let ils = Currency::new("ILS").unwrap();
        let amount = Money::new(-731, ils, ils).unwrap();
        let opening = Date::from_calendar_date(2026, Month::April, 1).unwrap();
        let cases = [
            (
                BillingError::NonPositiveAdjustment(amount),
                ErrorKind::Validation,
                "an adjustment must be more than zero",
            ),
            (
                BillingError::AdjustmentInFuture,
                ErrorKind::Validation,
                "an adjustment cannot be dated after today",
            ),
            (
                BillingError::MissingAdjustmentNote,
                ErrorKind::Validation,
                "an adjustment needs a note saying why it was made",
            ),
            (
                BillingError::AdjustmentNoteTooLong,
                ErrorKind::Validation,
                "an adjustment note can be at most two thousand characters",
            ),
            (
                BillingError::UnknownEntry(entry),
                ErrorKind::Domain,
                "that ledger line is not on record",
            ),
            (
                BillingError::AlreadyReversed(entry),
                ErrorKind::Domain,
                "this ledger line has already been undone",
            ),
            (
                BillingError::EntryCannotBeUndone(entry),
                ErrorKind::Domain,
                "only a payment, a rent charge or an adjustment can be undone",
            ),
            (
                BillingError::LeaseNeedsTrackingStart,
                ErrorKind::LeaseNeedsTrackingStart,
                "this lease needs a tracking start before its ledger can be changed",
            ),
            (
                BillingError::DatedBeforeOpeningBalance {
                    date: opening.previous_day().unwrap(),
                    opening,
                },
                ErrorKind::PaymentBeforeTrackingStart,
                "the date cannot be before the lease's tracking start",
            ),
            (
                BillingError::LeaseNotBilledYet,
                ErrorKind::LeaseNotBilledYet,
                "the ledger can be changed once the lease has started",
            ),
        ];
        for (error, kind, message) in cases {
            let shown = CommandError::from(AppError::from(error));
            assert_eq!(shown.kind, kind, "{}", shown.message);
            assert_eq!(shown.message, message);
            assert!(!shown.message.chars().any(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn notice_period_refusals_are_fixed_and_name_no_number() {
        use rentbook_core::leasing::domain::LeaseStatus;

        let out_of_range =
            CommandError::from(AppError::from(LeasingError::NoticePeriodOutOfRange(731)));
        assert_eq!(out_of_range.kind, ErrorKind::Validation);
        assert_eq!(
            out_of_range.message,
            "the notice period must be at least one day and keep the Notice Deadline inside the lease term"
        );

        let ended = CommandError::from(AppError::from(LeasingError::InvalidTransition {
            status: LeaseStatus::Ended,
            operation: "set the notice period of",
        }));
        assert_eq!(ended.kind, ErrorKind::InvalidTransition);
        assert_eq!(
            ended.message,
            "the notice period of an ended lease cannot be set"
        );
    }

    #[test]
    fn vendor_refusals_reuse_existing_kinds_and_name_no_id() {
        use rentbook_core::shared::VendorId;

        let cases = [
            (
                AppError::VendorNotFound(VendorId::from_raw(731)),
                ErrorKind::Domain,
            ),
            (ExpensesError::EmptyVendorName.into(), ErrorKind::Validation),
            (
                ExpensesError::VendorNoteTooLong.into(),
                ErrorKind::Validation,
            ),
            (
                ExpensesError::InvalidVendorEmail.into(),
                ErrorKind::InvalidEmail,
            ),
            (ExpensesError::DuplicateVendorName.into(), ErrorKind::Domain),
            (ExpensesError::VendorInUse.into(), ErrorKind::Domain),
            (ExpensesError::VendorHidden.into(), ErrorKind::Domain),
            (ExpensesError::UnknownVendor.into(), ErrorKind::Domain),
            (ExpensesError::UnknownCategory.into(), ErrorKind::Validation),
            (
                ExpensesError::EmptyCategoryName.into(),
                ErrorKind::Validation,
            ),
            (
                ExpensesError::CategoryNameTooLong.into(),
                ErrorKind::Validation,
            ),
            (
                ExpensesError::DuplicateCategoryName.into(),
                ErrorKind::Domain,
            ),
            (ExpensesError::BuiltInCategory.into(), ErrorKind::Domain),
            (ExpensesError::CategoryInUse.into(), ErrorKind::Domain),
        ];
        for (error, kind) in cases {
            let shown = CommandError::from(error);
            assert_eq!(shown.kind, kind, "{}", shown.message);
            assert!(
                !shown.message.chars().any(|c| c.is_ascii_digit()),
                "{}",
                shown.message
            );
            assert!(!shown.message.contains("Vendor"), "{}", shown.message);
        }
    }

    #[test]
    fn a_failed_export_write_talks_about_the_chosen_disk_and_names_no_path() {
        let error = io::Error::new(io::ErrorKind::StorageFull, "/Volumes/Invented/export");

        let shown = CommandError::export_failed(error.into());

        assert_eq!(shown.kind, ErrorKind::Storage);
        for part in ["free space", "can write to it", "4 GiB", "another disk"] {
            assert!(shown.message.contains(part), "{part}");
        }
        assert!(!shown.message.contains('/'));
        assert!(!shown.message.contains("vault files"));
    }

    #[test]
    fn a_document_that_fails_during_the_copy_says_nothing_was_saved() {
        for (error, kind) in [
            (VaultError::BlobMissing, ErrorKind::DocumentFileMissing),
            (VaultError::BlobTampered, ErrorKind::DamagedVault),
        ] {
            let shown = CommandError::export_failed(error);

            assert_eq!(shown.kind, kind);
            assert!(shown.message.contains("nothing was saved"));
            assert!(shown.message.contains("export again"));
        }
    }

    #[test]
    fn other_commands_keep_the_vault_files_text() {
        let shown = CommandError::from(VaultError::Io(io::Error::other("disk gone")));

        assert_eq!(
            shown.message,
            "the vault files could not be read or written"
        );
    }

    #[test]
    fn a_restore_that_could_not_be_taken_back_keeps_its_own_text() {
        let shown = CommandError::from(VaultError::RestoreUndoFailed);

        assert_eq!(shown.kind, ErrorKind::Storage);
        assert!(shown.message.contains("records in use are unchanged"));
        assert!(shown.message.contains("safety copy may now hold"));
    }

    #[test]
    fn a_failed_restore_says_the_current_records_are_unchanged_for_files_and_the_database() {
        for error in [
            VaultError::Io(io::Error::new(
                io::ErrorKind::StorageFull,
                "/invented/vault.staging",
            )),
            VaultError::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(13),
                Some("database or disk is full: /invented/rentbook.db".into()),
            )),
        ] {
            let shown = CommandError::restore_failed(error);

            assert_eq!(shown.kind, ErrorKind::Storage);
            assert!(shown.message.contains("current records are unchanged"));
            assert!(shown.message.contains("free space"));
            assert!(!shown.message.contains("nothing was imported"));
            assert!(!shown.message.contains('/'));
        }
    }

    #[test]
    fn a_failed_go_back_and_delete_have_their_own_texts() {
        let go_back = CommandError::go_back_failed(VaultError::Io(io::Error::other("/invented")));
        let delete = CommandError::delete_failed(VaultError::Io(io::Error::other("/invented")));

        assert!(go_back
            .message
            .contains("could not go back to the safety copy"));
        assert!(delete.message.contains("safety copy could not be deleted"));
        for shown in [go_back, delete] {
            assert!(shown.message.contains("current records are unchanged"));
            assert!(!shown.message.contains('/'));
        }
    }

    #[test]
    fn an_undo_that_failed_keeps_its_text_through_restore_and_go_back() {
        for shown in [
            CommandError::restore_failed(VaultError::RestoreUndoFailed),
            CommandError::go_back_failed(VaultError::RestoreUndoFailed),
        ] {
            assert_eq!(shown, CommandError::from(VaultError::RestoreUndoFailed));
        }
    }

    #[test]
    fn safety_copy_refusals_name_the_safety_copy() {
        for (error, kind) in [
            (VaultError::NoSafetyCopy, ErrorKind::WrongState),
            (VaultError::SafetyCopyIncomplete, ErrorKind::DamagedVault),
            (VaultError::SafetyCopyDamaged, ErrorKind::DamagedVault),
        ] {
            let shown = CommandError::from(error);

            assert_eq!(shown.kind, kind);
            assert!(shown.message.contains("safety copy"));
        }
    }
}
