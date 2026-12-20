use rentbook_core::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError,
};
use rentbook_core::billing::domain::{
    DepositAccount, DepositAccountParts, DepositEntry, DepositEntryId, DepositError, DepositHold,
    DepositHoldReversal,
};
use rentbook_core::shared::{Currency, LeaseId};
use rusqlite::{params, Connection, Row};
use thiserror::Error;

use crate::mapping::{
    date_from_sql, date_to_sql, deposit_kind_from_text, deposit_kind_text, id_from_sql, id_to_sql,
    money_from_sql, money_to_sql, MappingError, StoredDepositKind,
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
/// entry, each row carrying the account's currency.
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
        })
    }
}

fn entry_id_from_sql(stored: i64) -> Result<DepositEntryId, MappingError> {
    Ok(DepositEntryId::from_raw(id_from_sql(stored)?))
}

impl<'c> SqliteDepositAccountRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self { conn, installation }
    }

    fn rows(&self, lease_id: i64) -> Result<Vec<EntryRow>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT entry_id, kind, amount_minor, currency, date, reverses_entry_id \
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
        let date = date_from_sql(&row.date)?;
        match (
            deposit_kind_from_text(&row.kind)?,
            row.amount_minor,
            row.reverses_entry_id,
        ) {
            (StoredDepositKind::Hold, Some(minor), None) => {
                Ok(DepositEntry::DepositHold(DepositHold {
                    id,
                    amount: money_from_sql(minor, &row.currency, self.installation)?,
                    received_on: date,
                }))
            }
            (StoredDepositKind::HoldReversal, None, Some(reverses)) => {
                Ok(DepositEntry::DepositHoldReversal(DepositHoldReversal {
                    id,
                    reverses: entry_id_from_sql(reverses)?,
                    on: date,
                }))
            }
            _ => Err(StoreError::MalformedEntry(row.entry_id)),
        }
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
        let (kind, amount_minor, date, reverses) = match entry {
            DepositEntry::DepositHold(hold) => (
                StoredDepositKind::Hold,
                Some(money_to_sql(hold.amount, self.installation)?.minor()),
                hold.received_on,
                None,
            ),
            DepositEntry::DepositHoldReversal(reversal) => (
                StoredDepositKind::HoldReversal,
                None,
                reversal.on,
                Some(id_to_sql(reversal.reverses.raw())?),
            ),
        };
        self.conn.execute(
            "INSERT INTO billing_deposit_entry (lease_id, entry_id, kind, amount_minor, currency, \
             date, reverses_entry_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                lease_id,
                id_to_sql(entry.id().raw())?,
                deposit_kind_text(kind),
                amount_minor,
                currency.as_str(),
                date_to_sql(date)?,
                reverses,
            ],
        )?;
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
}
