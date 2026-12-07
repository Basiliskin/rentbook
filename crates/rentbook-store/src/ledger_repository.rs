use rentbook_core::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use rentbook_core::billing::domain::{
    AllocationKind, AllocationParts, BillingError, LeaseLedger, LeaseLedgerParts, LedgerEntryParts,
};
use rentbook_core::shared::{Currency, LeaseId, LedgerEntryId, Money, RentPeriod};
use rusqlite::{params, Connection, Row};
use thiserror::Error;

use crate::mapping::{
    allocation_kind_from_text, allocation_kind_text, date_from_sql, date_to_sql,
    entry_kind_from_text, entry_kind_text, id_from_sql, id_to_sql, money_from_sql, money_to_sql,
    position_from_sql, position_to_sql, MappingError, StoredAllocationKind,
};

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored ledger is invalid: {0}")]
    Restore(#[from] BillingError),
    #[error(
        "allocation {0} of the stored ledger has a release position that does not match its kind"
    )]
    MalformedAllocation(i64),
    #[error("ledger {0} is stored in currency {1}, not {2}")]
    CurrencyMismatch(u64, String, String),
    #[error("ledger {0} differs from its stored history")]
    Diverged(u64),
}

impl From<StoreError> for LedgerRepositoryError {
    fn from(error: StoreError) -> Self {
        LedgerRepositoryError::Storage(error.to_string())
    }
}

/// Lease ledgers in the `billing_*` tables of a borrowed connection.
///
/// Saves are append-only: rows already stored are never updated or deleted, and a ledger whose
/// history differs from the stored rows is refused. Every write runs inside a savepoint and never
/// opens a transaction of its own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteLeaseLedgerRepository<'c> {
    conn: &'c Connection,
    installation: Currency,
}

struct EntryRow {
    entry_id: i64,
    kind: String,
    amount_minor: i64,
    currency: String,
    period: Option<String>,
    date: String,
    note: Option<String>,
    payer: Option<String>,
    reverses_entry_id: Option<i64>,
}

impl EntryRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            entry_id: row.get(0)?,
            kind: row.get(1)?,
            amount_minor: row.get(2)?,
            currency: row.get(3)?,
            period: row.get(4)?,
            date: row.get(5)?,
            note: row.get(6)?,
            payer: row.get(7)?,
            reverses_entry_id: row.get(8)?,
        })
    }
}

struct AllocationRow {
    position: i64,
    kind: String,
    released_position: Option<i64>,
    credit_entry_id: i64,
    charge_entry_id: i64,
    amount_minor: i64,
    currency: String,
}

impl AllocationRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            position: row.get(0)?,
            kind: row.get(1)?,
            released_position: row.get(2)?,
            credit_entry_id: row.get(3)?,
            charge_entry_id: row.get(4)?,
            amount_minor: row.get(5)?,
            currency: row.get(6)?,
        })
    }
}

fn entry_id_from_sql(stored: i64) -> Result<LedgerEntryId, MappingError> {
    Ok(LedgerEntryId::from_raw(id_from_sql(stored)?))
}

impl<'c> SqliteLeaseLedgerRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self { conn, installation }
    }

    fn stored_currency(&self, lease_id: i64) -> Result<Option<String>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT currency FROM billing_ledger WHERE lease_id = ?1")?;
        let mut rows = stmt.query_map([lease_id], |row| row.get::<_, String>(0))?;
        Ok(rows.next().transpose()?)
    }

    fn load(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, StoreError> {
        let id = id_to_sql(lease_id.raw())?;
        let Some(currency) = self.stored_currency(id)? else {
            return Ok(None);
        };
        let parts = LeaseLedgerParts {
            lease_id,
            currency: money_from_sql(0, &currency, self.installation)?.currency(),
            entries: self.entries(id)?,
            allocations: self.allocations(id)?,
        };
        Ok(Some(LeaseLedger::restore(parts)?))
    }

    fn load_all(&self) -> Result<Vec<LeaseLedger>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT lease_id FROM billing_ledger ORDER BY lease_id")?;
        let ids = stmt
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut ledgers = Vec::with_capacity(ids.len());
        for id in ids {
            let lease_id = LeaseId::from_raw(id_from_sql(id)?);
            ledgers.extend(self.load(lease_id)?);
        }
        Ok(ledgers)
    }

    fn entries(&self, lease_id: i64) -> Result<Vec<LedgerEntryParts>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT entry_id, type, amount_minor, currency, period, date, note, payer, \
             reverses_entry_id FROM billing_entry WHERE lease_id = ?1 ORDER BY entry_id",
        )?;
        let rows = stmt
            .query_map([lease_id], EntryRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|row| self.entry_parts(row)).collect()
    }

    fn entry_parts(&self, row: EntryRow) -> Result<LedgerEntryParts, StoreError> {
        Ok(LedgerEntryParts {
            id: entry_id_from_sql(row.entry_id)?,
            kind: entry_kind_from_text(&row.kind)?,
            signed_amount: money_from_sql(row.amount_minor, &row.currency, self.installation)?,
            period: row
                .period
                .as_deref()
                .map(RentPeriod::parse)
                .transpose()
                .map_err(MappingError::from)?,
            date: date_from_sql(&row.date)?,
            note: row.note,
            payer: row.payer,
            reverses_entry_id: row.reverses_entry_id.map(entry_id_from_sql).transpose()?,
        })
    }

    fn allocations(&self, lease_id: i64) -> Result<Vec<AllocationParts>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT position, kind, released_position, credit_entry_id, charge_entry_id, \
             amount_minor, currency FROM billing_allocation WHERE lease_id = ?1 ORDER BY position",
        )?;
        let rows = stmt
            .query_map([lease_id], AllocationRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|row| self.allocation_parts(row))
            .collect()
    }

    fn allocation_parts(&self, row: AllocationRow) -> Result<AllocationParts, StoreError> {
        let kind = match (allocation_kind_from_text(&row.kind)?, row.released_position) {
            (StoredAllocationKind::Applied, None) => AllocationKind::Applied,
            (StoredAllocationKind::Released, Some(released)) => AllocationKind::Released {
                allocation: position_from_sql(released)?,
            },
            _ => return Err(StoreError::MalformedAllocation(row.position)),
        };
        Ok(AllocationParts {
            kind,
            credit_entry: entry_id_from_sql(row.credit_entry_id)?,
            charge_entry: entry_id_from_sql(row.charge_entry_id)?,
            amount: money_from_sql(row.amount_minor, &row.currency, self.installation)?,
        })
    }

    fn write(&self, ledger: &LeaseLedger) -> Result<(), StoreError> {
        let id = id_to_sql(ledger.lease_id().raw())?;
        let currency = money_to_sql(Money::zero(ledger.currency()), self.installation)?.currency();
        let parts = ledger.to_parts();
        let (stored_entries, stored_allocations) = match self.stored_currency(id)? {
            None => {
                self.conn.execute(
                    "INSERT INTO billing_ledger (lease_id, currency) VALUES (?1, ?2)",
                    params![id, currency.as_str()],
                )?;
                (0, 0)
            }
            Some(stored) if stored != currency.as_str() => {
                return Err(StoreError::CurrencyMismatch(
                    ledger.lease_id().raw(),
                    stored,
                    currency.as_str().to_owned(),
                ));
            }
            Some(_) => {
                let entries = self.entries(id)?;
                let allocations = self.allocations(id)?;
                if !parts.entries.starts_with(&entries)
                    || !parts.allocations.starts_with(&allocations)
                {
                    return Err(StoreError::Diverged(ledger.lease_id().raw()));
                }
                (entries.len(), allocations.len())
            }
        };
        for entry in &parts.entries[stored_entries..] {
            self.insert_entry(id, entry)?;
        }
        for (position, allocation) in parts
            .allocations
            .iter()
            .enumerate()
            .skip(stored_allocations)
        {
            self.insert_allocation(id, position, allocation)?;
        }
        Ok(())
    }

    fn insert_entry(&self, lease_id: i64, entry: &LedgerEntryParts) -> Result<(), StoreError> {
        let amount = money_to_sql(entry.signed_amount, self.installation)?;
        self.conn.execute(
            "INSERT INTO billing_entry (lease_id, entry_id, type, amount_minor, currency, period, \
             date, note, payer, reverses_entry_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                lease_id,
                id_to_sql(entry.id.raw())?,
                entry_kind_text(entry.kind),
                amount.minor(),
                amount.currency().as_str(),
                entry.period.map(|period| period.to_string()),
                date_to_sql(entry.date)?,
                entry.note,
                entry.payer,
                entry
                    .reverses_entry_id
                    .map(|target| id_to_sql(target.raw()))
                    .transpose()?,
            ],
        )?;
        Ok(())
    }

    fn insert_allocation(
        &self,
        lease_id: i64,
        position: usize,
        allocation: &AllocationParts,
    ) -> Result<(), StoreError> {
        let (kind, released_position) = match allocation.kind {
            AllocationKind::Applied => (StoredAllocationKind::Applied, None),
            AllocationKind::Released { allocation } => (
                StoredAllocationKind::Released,
                Some(position_to_sql(allocation)?),
            ),
        };
        let amount = money_to_sql(allocation.amount, self.installation)?;
        self.conn.execute(
            "INSERT INTO billing_allocation (lease_id, position, kind, released_position, \
             credit_entry_id, charge_entry_id, amount_minor, currency) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                lease_id,
                position_to_sql(position)?,
                allocation_kind_text(kind),
                released_position,
                id_to_sql(allocation.credit_entry.raw())?,
                id_to_sql(allocation.charge_entry.raw())?,
                amount.minor(),
                amount.currency().as_str(),
            ],
        )?;
        Ok(())
    }

    /// Groups one ledger's statements so a failure leaves none of them behind.
    fn in_savepoint(
        &self,
        work: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        self.conn.execute_batch("SAVEPOINT billing_write")?;
        match work() {
            Ok(()) => Ok(self.conn.execute_batch("RELEASE billing_write")?),
            Err(error) => {
                // The original failure is what the caller needs; a failed rollback here
                // surfaces on the caller's next statement or commit.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO billing_write; RELEASE billing_write");
                Err(error)
            }
        }
    }
}

impl LeaseLedgerRepository for SqliteLeaseLedgerRepository<'_> {
    fn get(&self, lease_id: LeaseId) -> Result<Option<LeaseLedger>, LedgerRepositoryError> {
        Ok(self.load(lease_id)?)
    }

    fn save(&mut self, ledger: LeaseLedger) -> Result<(), LedgerRepositoryError> {
        Ok(self.in_savepoint(|| self.write(&ledger))?)
    }

    fn all(&self) -> Result<Vec<LeaseLedger>, LedgerRepositoryError> {
        Ok(self.load_all()?)
    }
}
