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
