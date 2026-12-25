use time::Date;

use crate::shared::{LedgerEntryId, Money, RentPeriod};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    OpeningBalance,
    RentCharge,
    Payment,
    Adjustment,
    Reversal,
    WriteOff,
    DepositTransfer,
}

impl EntryKind {
    /// Whether the landlord may undo a posted entry of this kind (INV-B21).
    pub fn can_be_undone(self) -> bool {
        match self {
            Self::RentCharge | Self::Payment | Self::Adjustment => true,
            Self::OpeningBalance | Self::Reversal | Self::WriteOff | Self::DepositTransfer => false,
        }
    }
}

/// A posted ledger line. Positive amounts increase what the tenant owes, negative ones reduce it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    id: LedgerEntryId,
    kind: EntryKind,
    signed_amount: Money,
    period: Option<RentPeriod>,
    date: Date,
    note: Option<String>,
    payer: Option<String>,
    reverses_entry_id: Option<LedgerEntryId>,
}

/// Every value of a stored ledger entry, as `LeaseLedger::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntryParts {
    pub id: LedgerEntryId,
    pub kind: EntryKind,
    pub signed_amount: Money,
    pub period: Option<RentPeriod>,
    pub date: Date,
    pub note: Option<String>,
    pub payer: Option<String>,
    pub reverses_entry_id: Option<LedgerEntryId>,
}

impl From<LedgerEntryParts> for LedgerEntry {
    fn from(parts: LedgerEntryParts) -> Self {
        Self {
            id: parts.id,
            kind: parts.kind,
            signed_amount: parts.signed_amount,
            period: parts.period,
            date: parts.date,
            note: parts.note,
            payer: parts.payer,
            reverses_entry_id: parts.reverses_entry_id,
        }
    }
}

pub(super) struct NewEntry {
    pub(super) kind: EntryKind,
    pub(super) signed_amount: Money,
    pub(super) period: Option<RentPeriod>,
    pub(super) date: Date,
    pub(super) note: Option<String>,
    pub(super) payer: Option<String>,
    pub(super) reverses_entry_id: Option<LedgerEntryId>,
}

impl NewEntry {
    pub(super) fn new(kind: EntryKind, signed_amount: Money, date: Date) -> Self {
        Self {
            kind,
            signed_amount,
            period: None,
            date,
            note: None,
            payer: None,
            reverses_entry_id: None,
        }
    }
}

impl LedgerEntry {
    pub(super) fn new(id: LedgerEntryId, new: NewEntry) -> Self {
        Self {
            id,
            kind: new.kind,
            signed_amount: new.signed_amount,
            period: new.period,
            date: new.date,
            note: new.note,
            payer: new.payer,
            reverses_entry_id: new.reverses_entry_id,
        }
    }

    pub fn to_parts(&self) -> LedgerEntryParts {
        LedgerEntryParts {
            id: self.id,
            kind: self.kind,
            signed_amount: self.signed_amount,
            period: self.period,
            date: self.date,
            note: self.note.clone(),
            payer: self.payer.clone(),
            reverses_entry_id: self.reverses_entry_id,
        }
    }

    pub fn id(&self) -> LedgerEntryId {
        self.id
    }

    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    pub fn signed_amount(&self) -> Money {
        self.signed_amount
    }

    pub fn period(&self) -> Option<RentPeriod> {
        self.period
    }

    pub fn date(&self) -> Date {
        self.date
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn payer(&self) -> Option<&str> {
        self.payer.as_deref()
    }

    pub fn reverses_entry_id(&self) -> Option<LedgerEntryId> {
        self.reverses_entry_id
    }
}
