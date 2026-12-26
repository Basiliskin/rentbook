use rentbook_core::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError,
};
use rentbook_core::billing::domain::{
    Deduction, DeductionKind, DeductionReversal, DepositAccount, DepositAccountParts, DepositEntry,
    DepositEntryId, DepositError, DepositHold, DepositHoldReversal, Refund, RefundReversal,
};
use rentbook_core::shared::{Currency, DocumentId, LeaseId, LedgerEntryId, Money};
use rusqlite::{params, Connection, Params, Row};
use thiserror::Error;
use time::Date;

use crate::mapping::{
    date_from_sql, date_to_sql, deduction_kind_from_text, deduction_kind_text,
    deposit_kind_from_text, deposit_kind_text, id_from_sql, id_to_sql, money_from_sql,
    money_to_sql, MappingError, StoredDeductionKind, StoredDepositKind,
};

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored deposit account is invalid: {0}")]
    Restore(#[from] DepositError),
    #[error("deposit entry {0} of the stored account does not have the columns its kind needs")]
    MalformedEntry(i64),
    #[error("deposit account {0} is stored in currency {1}, not {2}")]
    CurrencyMismatch(u64, String, String),
    #[error("deposit account {0} differs from its stored history")]
    Diverged(u64),
}

impl From<StoreError> for DepositAccountRepositoryError {
    fn from(error: StoreError) -> Self {
        DepositAccountRepositoryError::Storage(error.to_string())
    }
}

/// Deposit accounts in the `billing_deposit_entry` table of a borrowed connection, one row per
/// entry, each row carrying the account's currency. The Documents that prove a Deduction are rows
/// of `billing_deduction_evidence`, outside the append-only entries.
///
/// Saves are append-only: rows already stored are never updated or deleted, and an account whose
/// entries do not start with the stored ones is refused. An account with no entries stores
/// nothing and reads back as none. Every write runs inside a savepoint and never opens a
/// transaction of its own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteDepositAccountRepository<'c> {
    conn: &'c Connection,
    installation: Currency,
}

struct EntryRow {
    entry_id: i64,
    kind: String,
    amount_minor: Option<i64>,
    currency: String,
    date: String,
    reverses_entry_id: Option<i64>,
    deduction_kind: Option<String>,
    note: Option<String>,
    ledger_entry_id: Option<i64>,
}

impl EntryRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            entry_id: row.get(0)?,
            kind: row.get(1)?,
            amount_minor: row.get(2)?,
            currency: row.get(3)?,
            date: row.get(4)?,
            reverses_entry_id: row.get(5)?,
            deduction_kind: row.get(6)?,
            note: row.get(7)?,
            ledger_entry_id: row.get(8)?,
        })
    }
}

/// The values an entry stores beside its id and currency. Every column its kind does not use
/// stays NULL.
struct NewRow<'e> {
    kind: StoredDepositKind,
    date: Date,
    amount: Option<Money>,
    reverses: Option<DepositEntryId>,
    deduction_kind: Option<StoredDeductionKind>,
    note: Option<&'e str>,
    ledger_entry: Option<LedgerEntryId>,
}

impl<'e> NewRow<'e> {
    fn new(kind: StoredDepositKind, date: Date) -> Self {
        Self {
            kind,
            date,
            amount: None,
            reverses: None,
            deduction_kind: None,
            note: None,
            ledger_entry: None,
        }
    }

    fn reversal(kind: StoredDepositKind, date: Date, reverses: DepositEntryId) -> Self {
        Self {
            reverses: Some(reverses),
            ..Self::new(kind, date)
        }
    }

    fn of(entry: &'e DepositEntry) -> Self {
        match entry {
            DepositEntry::DepositHold(hold) => Self {
                amount: Some(hold.amount),
                ..Self::new(StoredDepositKind::Hold, hold.received_on)
            },
            DepositEntry::Deduction(deduction) => {
                let (kind, ledger_entry) = match deduction.kind {
                    DeductionKind::UnpaidRent { deposit_transfer } => {
                        (StoredDeductionKind::UnpaidRent, Some(deposit_transfer))
                    }
                    DeductionKind::Damage => (StoredDeductionKind::Damage, None),
                    DeductionKind::Cleaning => (StoredDeductionKind::Cleaning, None),
                    DeductionKind::Other => (StoredDeductionKind::Other, None),
                };
                Self {
                    amount: Some(deduction.amount),
                    deduction_kind: Some(kind),
                    note: deduction.note.as_deref(),
                    ledger_entry,
                    ..Self::new(StoredDepositKind::Deduction, deduction.on)
                }
            }
            DepositEntry::Refund(refund) => Self {
                amount: Some(refund.amount),
                note: refund.note.as_deref(),
                ..Self::new(StoredDepositKind::Refund, refund.paid_on)
            },
            DepositEntry::DepositHoldReversal(undo) => {
                Self::reversal(StoredDepositKind::HoldReversal, undo.on, undo.reverses)
            }
            DepositEntry::DeductionReversal(undo) => {
                Self::reversal(StoredDepositKind::DeductionReversal, undo.on, undo.reverses)
            }
            DepositEntry::RefundReversal(undo) => {
                Self::reversal(StoredDepositKind::RefundReversal, undo.on, undo.reverses)
            }
        }
    }
}

fn entry_id_from_sql(stored: i64) -> Result<DepositEntryId, MappingError> {
    Ok(DepositEntryId::from_raw(id_from_sql(stored)?))
}

/// The Deduction kind a row stores, or `None` when the row pairs a ledger entry with a kind that
/// has none, or leaves it out for unpaid rent.
fn deduction_kind(
    text: &str,
    ledger_entry: Option<i64>,
) -> Result<Option<DeductionKind>, MappingError> {
    Ok(match (deduction_kind_from_text(text)?, ledger_entry) {
        (StoredDeductionKind::UnpaidRent, Some(entry)) => Some(DeductionKind::UnpaidRent {
            deposit_transfer: LedgerEntryId::from_raw(id_from_sql(entry)?),
        }),
        (StoredDeductionKind::Damage, None) => Some(DeductionKind::Damage),
        (StoredDeductionKind::Cleaning, None) => Some(DeductionKind::Cleaning),
        (StoredDeductionKind::Other, None) => Some(DeductionKind::Other),
        _ => None,
    })
}

impl<'c> SqliteDepositAccountRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self { conn, installation }
    }

    fn rows(&self, lease_id: i64) -> Result<Vec<EntryRow>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT entry_id, kind, amount_minor, currency, date, reverses_entry_id, \
             deduction_kind, note, ledger_entry_id \
             FROM billing_deposit_entry WHERE lease_id = ?1 ORDER BY entry_id",
        )?;
        let rows = stmt
            .query_map([lease_id], EntryRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The stored currency and entries, as rows say them, before the account's rules are checked.
    fn stored(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<(Currency, Vec<DepositEntry>)>, StoreError> {
        let rows = self.rows(id_to_sql(lease_id.raw())?)?;
        let Some(first) = rows.first() else {
            return Ok(None);
        };
        let currency = money_from_sql(0, &first.currency, self.installation)?.currency();
        let entries = rows
            .into_iter()
            .map(|row| self.entry(lease_id, currency, row))
            .collect::<Result<_, _>>()?;
        Ok(Some((currency, entries)))
    }

    fn entry(
        &self,
        lease_id: LeaseId,
        currency: Currency,
        row: EntryRow,
    ) -> Result<DepositEntry, StoreError> {
        if row.currency != currency.as_str() {
            return Err(StoreError::CurrencyMismatch(
                lease_id.raw(),
                currency.as_str().to_owned(),
                row.currency,
            ));
        }
        let id = entry_id_from_sql(row.entry_id)?;
        let on = date_from_sql(&row.date)?;
        let money = |minor| money_from_sql(minor, &row.currency, self.installation);
        let malformed = || StoreError::MalformedEntry(row.entry_id);
        let entry = match (
            deposit_kind_from_text(&row.kind)?,
            row.amount_minor,
            row.reverses_entry_id,
            row.deduction_kind.as_deref(),
            row.note,
            row.ledger_entry_id,
        ) {
            (StoredDepositKind::Hold, Some(minor), None, None, None, None) => {
                DepositEntry::DepositHold(DepositHold {
                    id,
                    amount: money(minor)?,
                    received_on: on,
                })
            }
            (StoredDepositKind::Deduction, Some(minor), None, Some(kind), note, ledger_entry) => {
                DepositEntry::Deduction(Deduction {
                    id,
                    kind: deduction_kind(kind, ledger_entry)?.ok_or_else(malformed)?,
                    amount: money(minor)?,
                    on,
                    note,
                })
            }
            (StoredDepositKind::Refund, Some(minor), None, None, note, None) => {
                DepositEntry::Refund(Refund {
                    id,
                    amount: money(minor)?,
                    paid_on: on,
                    note,
                })
            }
            (StoredDepositKind::HoldReversal, None, Some(target), None, None, None) => {
                DepositEntry::DepositHoldReversal(DepositHoldReversal {
                    id,
                    reverses: entry_id_from_sql(target)?,
                    on,
                })
            }
            (StoredDepositKind::DeductionReversal, None, Some(target), None, None, None) => {
                DepositEntry::DeductionReversal(DeductionReversal {
                    id,
                    reverses: entry_id_from_sql(target)?,
                    on,
                })
            }
            (StoredDepositKind::RefundReversal, None, Some(target), None, None, None) => {
                DepositEntry::RefundReversal(RefundReversal {
                    id,
                    reverses: entry_id_from_sql(target)?,
                    on,
                })
            }
            _ => return Err(malformed()),
        };
        Ok(entry)
    }

    fn load(&self, lease_id: LeaseId) -> Result<Option<DepositAccount>, StoreError> {
        let Some((currency, entries)) = self.stored(lease_id)? else {
            return Ok(None);
        };
        let parts = DepositAccountParts {
            lease_id,
            currency,
            entries,
        };
        Ok(Some(DepositAccount::restore(parts)?))
    }

    fn write(&self, account: &DepositAccount) -> Result<(), StoreError> {
        let lease_id = account.lease_id();
        let id = id_to_sql(lease_id.raw())?;
        let entries = account.entries();
        let stored = match self.stored(lease_id)? {
            None => 0,
            Some((currency, _)) if currency != account.currency() => {
                return Err(StoreError::CurrencyMismatch(
                    lease_id.raw(),
                    currency.as_str().to_owned(),
                    account.currency().as_str().to_owned(),
                ));
            }
            Some((_, stored)) if !entries.starts_with(&stored) => {
                return Err(StoreError::Diverged(lease_id.raw()));
            }
            Some((_, stored)) => stored.len(),
        };
        for entry in &entries[stored..] {
            self.insert_entry(id, account.currency(), entry)?;
        }
        Ok(())
    }

    fn insert_entry(
        &self,
        lease_id: i64,
        currency: Currency,
        entry: &DepositEntry,
    ) -> Result<(), StoreError> {
        let row = NewRow::of(entry);
        let amount_minor = row
            .amount
            .map(|amount| money_to_sql(amount, self.installation))
            .transpose()?
            .map(|amount| amount.minor());
        self.conn.execute(
            "INSERT INTO billing_deposit_entry (lease_id, entry_id, kind, amount_minor, currency, \
             date, reverses_entry_id, deduction_kind, note, ledger_entry_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                lease_id,
                id_to_sql(entry.id().raw())?,
                deposit_kind_text(row.kind),
                amount_minor,
                currency.as_str(),
                date_to_sql(row.date)?,
                row.reverses.map(|id| id_to_sql(id.raw())).transpose()?,
                row.deduction_kind.map(deduction_kind_text),
                row.note,
                row.ledger_entry.map(|id| id_to_sql(id.raw())).transpose()?,
            ],
        )?;
        Ok(())
    }

    fn insert_evidence(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
        documents: &[DocumentId],
    ) -> Result<(), StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO billing_deduction_evidence (lease_id, entry_id, document_id) \
             VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?;
        for document in documents {
            stmt.execute([
                id_to_sql(lease_id.raw())?,
                id_to_sql(deduction.raw())?,
                id_to_sql(document.raw())?,
            ])?;
        }
        Ok(())
    }

    fn document_ids(&self, sql: &str, params: impl Params) -> Result<Vec<DocumentId>, StoreError> {
        self.conn
            .prepare_cached(sql)?
            .query_map(params, |row| row.get(0))?
            .map(|stored| Ok(DocumentId::from_raw(id_from_sql(stored?)?)))
            .collect()
    }

    fn proof_of(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
    ) -> Result<Vec<DocumentId>, StoreError> {
        self.document_ids(
            "SELECT document_id FROM billing_deduction_evidence \
             WHERE lease_id = ?1 AND entry_id = ?2 ORDER BY document_id",
            [id_to_sql(lease_id.raw())?, id_to_sql(deduction.raw())?],
        )
    }

    fn proof_of_live_deductions(&self) -> Result<Vec<DocumentId>, StoreError> {
        self.document_ids(
            "SELECT DISTINCT evidence.document_id \
             FROM billing_deduction_evidence AS evidence \
             JOIN billing_deposit_entry AS deduction \
               ON deduction.lease_id = evidence.lease_id \
              AND deduction.entry_id = evidence.entry_id \
             WHERE NOT EXISTS ( \
                 SELECT 1 FROM billing_deposit_entry AS reversal \
                 WHERE reversal.lease_id = evidence.lease_id \
                   AND reversal.reverses_entry_id = evidence.entry_id \
             ) \
             ORDER BY evidence.document_id",
            [],
        )
    }

    fn proved_by(
        &self,
        document: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, StoreError> {
        self.conn
            .prepare_cached(
                "SELECT lease_id, entry_id FROM billing_deduction_evidence \
                 WHERE document_id = ?1 ORDER BY lease_id, entry_id",
            )?
            .query_map([id_to_sql(document.raw())?], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .map(|stored| {
                let (lease_id, entry_id) = stored?;
                Ok((
                    LeaseId::from_raw(id_from_sql(lease_id)?),
                    entry_id_from_sql(entry_id)?,
                ))
            })
            .collect()
    }

    fn delete_evidence(&self, document: DocumentId) -> Result<(), StoreError> {
        self.conn
            .prepare_cached("DELETE FROM billing_deduction_evidence WHERE document_id = ?1")?
            .execute([id_to_sql(document.raw())?])?;
        Ok(())
    }

    /// Groups one account's statements so a failure leaves none of them behind.
    fn in_savepoint(
        &self,
        work: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        self.conn.execute_batch("SAVEPOINT deposit_write")?;
        match work() {
            Ok(()) => Ok(self.conn.execute_batch("RELEASE deposit_write")?),
            Err(error) => {
                // The original failure is what the caller needs; a failed rollback here
                // surfaces on the caller's next statement or commit.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO deposit_write; RELEASE deposit_write");
                Err(error)
            }
        }
    }
}

impl DepositAccountRepository for SqliteDepositAccountRepository<'_> {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<DepositAccount>, DepositAccountRepositoryError> {
        Ok(self.load(lease_id)?)
    }

    fn save(&mut self, account: DepositAccount) -> Result<(), DepositAccountRepositoryError> {
        Ok(self.in_savepoint(|| self.write(&account))?)
    }

    fn add_evidence(
        &mut self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
        documents: &[DocumentId],
    ) -> Result<(), DepositAccountRepositoryError> {
        Ok(self.in_savepoint(|| self.insert_evidence(lease_id, deduction, documents))?)
    }

    fn evidence_of(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
    ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        Ok(self.proof_of(lease_id, deduction)?)
    }

    fn deductions_proved_by(
        &self,
        document: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError> {
        Ok(self.proved_by(document)?)
    }

    fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        Ok(self.proof_of_live_deductions()?)
    }

    fn remove_evidence(
        &mut self,
        document: DocumentId,
    ) -> Result<(), DepositAccountRepositoryError> {
        Ok(self.delete_evidence(document)?)
    }
}
