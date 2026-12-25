use rentbook_core::leasing::application::{LeaseRepository, LeaseRepositoryError};
use rentbook_core::leasing::domain::{Lease, LeaseParts, LeasingError};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rusqlite::{params, Connection, Params, Row};
use thiserror::Error;

use crate::mapping::{
    date_from_sql, date_to_sql, due_day_from_sql, end_reason_from_text, end_reason_text,
    id_from_sql, id_to_sql, money_from_sql, money_to_sql, notice_days_from_sql, position_to_sql,
    status_from_text, status_text, MappingError,
};

const SELECT_LEASE: &str = "SELECT id, unit_id, term_start, term_end, due_day, deposit_minor, \
     deposit_currency, status, end_reason, actual_end, renewed_from_id, notice_days FROM leasing_lease";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored lease is invalid: {0}")]
    Restore(#[from] LeasingError),
}

impl From<StoreError> for LeaseRepositoryError {
    fn from(error: StoreError) -> Self {
        LeaseRepositoryError::Storage(error.to_string())
    }
}

/// Leases in the `leasing_*` tables of a borrowed connection.
///
/// Every write goes straight to the connection inside a savepoint and never opens a
/// transaction of its own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteLeaseRepository<'c> {
    conn: &'c Connection,
    installation: Currency,
    /// Keeps `next_id` from handing out an id this repository removed, as the in-memory stage
    /// does for a staged removal.
    highest_removed: Option<u64>,
}

struct LeaseRow {
    id: i64,
    unit_id: i64,
    term_start: String,
    term_end: String,
    due_day: i64,
    deposit_minor: i64,
    deposit_currency: String,
    status: String,
    end_reason: Option<String>,
    actual_end: Option<String>,
    renewed_from_id: Option<i64>,
    notice_days: Option<i64>,
}

impl LeaseRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            unit_id: row.get(1)?,
            term_start: row.get(2)?,
            term_end: row.get(3)?,
            due_day: row.get(4)?,
            deposit_minor: row.get(5)?,
            deposit_currency: row.get(6)?,
            status: row.get(7)?,
            end_reason: row.get(8)?,
            actual_end: row.get(9)?,
            renewed_from_id: row.get(10)?,
            notice_days: row.get(11)?,
        })
    }
}

impl<'c> SqliteLeaseRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self {
            conn,
            installation,
            highest_removed: None,
        }
    }

    fn select(&self, filter: &str, params: impl Params) -> Result<Vec<Lease>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{SELECT_LEASE} {filter} ORDER BY id"))?;
        let rows = stmt
            .query_map(params, LeaseRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|row| self.rebuild(row)).collect()
    }

    fn rebuild(&self, row: LeaseRow) -> Result<Lease, StoreError> {
        let parts = LeaseParts {
            id: LeaseId::from_raw(id_from_sql(row.id)?),
            unit_id: UnitId::from_raw(id_from_sql(row.unit_id)?),
            tenant_ids: self.tenants(row.id)?,
            term: DateRange::new(
                date_from_sql(&row.term_start)?,
                date_from_sql(&row.term_end)?,
            )
            .map_err(MappingError::from)?,
            rent_schedule: self.schedule(row.id)?,
            due_day: due_day_from_sql(row.due_day)?,
            deposit: money_from_sql(row.deposit_minor, &row.deposit_currency, self.installation)?,
            status: status_from_text(&row.status)?,
            end_reason: row
                .end_reason
                .as_deref()
                .map(end_reason_from_text)
                .transpose()?,
            actual_end: row.actual_end.as_deref().map(date_from_sql).transpose()?,
            renewed_from_id: row
                .renewed_from_id
                .map(id_from_sql)
                .transpose()?
                .map(LeaseId::from_raw),
            notice_days: notice_days_from_sql(row.notice_days)?,
        };
        Ok(Lease::restore(parts)?)
    }

    fn tenants(&self, lease_id: i64) -> Result<Vec<TenantId>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT tenant_id FROM leasing_lease_tenant WHERE lease_id = ?1 ORDER BY position",
        )?;
        let stored = stmt
            .query_map([lease_id], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        stored
            .into_iter()
            .map(|id| Ok(TenantId::from_raw(id_from_sql(id)?)))
            .collect()
    }

    fn schedule(&self, lease_id: i64) -> Result<Vec<(RentPeriod, Money)>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT effective_from, amount_minor, currency FROM leasing_rent_schedule \
             WHERE lease_id = ?1 ORDER BY effective_from",
        )?;
        let stored = stmt
            .query_map([lease_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        stored
            .into_iter()
            .map(|(period, minor, currency)| {
                let period = RentPeriod::parse(&period).map_err(MappingError::from)?;
                Ok((period, money_from_sql(minor, &currency, self.installation)?))
            })
            .collect()
    }

    fn exists(&self, id: LeaseId) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM leasing_lease WHERE id = ?1)",
            [id_to_sql(id.raw())?],
            |row| row.get(0),
        )?)
    }

    fn write(&self, lease: &Lease) -> Result<(), StoreError> {
        let id = id_to_sql(lease.id().raw())?;
        let deposit = money_to_sql(lease.deposit(), self.installation)?;
        let renewed_from_id = lease
            .renewed_from_id()
            .map(|prior| id_to_sql(prior.raw()))
            .transpose()?;
        let actual_end = lease.actual_end().map(date_to_sql).transpose()?;
        self.conn.execute(
            "INSERT INTO leasing_lease (id, unit_id, term_start, term_end, due_day, \
             deposit_minor, deposit_currency, status, end_reason, actual_end, renewed_from_id, \
             notice_days) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
             ON CONFLICT (id) DO UPDATE SET unit_id = excluded.unit_id, \
             term_start = excluded.term_start, term_end = excluded.term_end, \
             due_day = excluded.due_day, deposit_minor = excluded.deposit_minor, \
             deposit_currency = excluded.deposit_currency, status = excluded.status, \
             end_reason = excluded.end_reason, actual_end = excluded.actual_end, \
             renewed_from_id = excluded.renewed_from_id, notice_days = excluded.notice_days",
            params![
                id,
                id_to_sql(lease.unit_id().raw())?,
                date_to_sql(lease.term().start())?,
                date_to_sql(lease.term().end())?,
                lease.due_day(),
                deposit.minor(),
                deposit.currency().as_str(),
                status_text(lease.status()),
                lease.end_reason().map(end_reason_text),
                actual_end,
                renewed_from_id,
                lease.notice_days(),
            ],
        )?;
        self.delete_children(id)?;
        for (position, tenant) in lease.tenant_ids().iter().enumerate() {
            self.conn.execute(
                "INSERT INTO leasing_lease_tenant (lease_id, position, tenant_id) \
                 VALUES (?1, ?2, ?3)",
                params![id, position_to_sql(position)?, id_to_sql(tenant.raw())?],
            )?;
        }
        for entry in lease.rent_schedule().entries() {
            let amount = money_to_sql(entry.amount(), self.installation)?;
            self.conn.execute(
                "INSERT INTO leasing_rent_schedule (lease_id, effective_from, amount_minor, currency) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id,
                    entry.effective_from().to_string(),
                    amount.minor(),
                    amount.currency().as_str(),
                ],
            )?;
        }
        Ok(())
    }

    fn delete_children(&self, id: i64) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM leasing_lease_tenant WHERE lease_id = ?1", [id])?;
        self.conn.execute(
            "DELETE FROM leasing_rent_schedule WHERE lease_id = ?1",
            [id],
        )?;
        Ok(())
    }

    fn delete(&self, id: LeaseId) -> Result<(), StoreError> {
        let id = id_to_sql(id.raw())?;
        self.delete_children(id)?;
        self.conn
            .execute("DELETE FROM leasing_lease WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Groups one lease's statements so a failure leaves none of them behind.
    fn in_savepoint(
        &self,
        work: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        self.conn.execute_batch("SAVEPOINT leasing_write")?;
        match work() {
            Ok(()) => Ok(self.conn.execute_batch("RELEASE leasing_write")?),
            Err(error) => {
                // The original failure is what the caller needs; a failed rollback here
                // surfaces on the caller's next statement or commit.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO leasing_write; RELEASE leasing_write");
                Err(error)
            }
        }
    }
}

impl LeaseRepository for SqliteLeaseRepository<'_> {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
        let id = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE id = ?1", [id])?.pop())
    }

    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        if self.exists(lease.id())? {
            return Err(LeaseRepositoryError::AlreadyExists(lease.id()));
        }
        Ok(self.in_savepoint(|| self.write(&lease))?)
    }

    fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
        Ok(self.in_savepoint(|| self.write(&lease))?)
    }

    fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError> {
        self.in_savepoint(|| self.delete(id))?;
        self.highest_removed = self.highest_removed.max(Some(id.raw()));
        Ok(())
    }

    fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
        let unit_id = id_to_sql(unit_id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE unit_id = ?1", [unit_id])?)
    }

    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
        Ok(self.select("", [])?)
    }

    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
        let stored: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM leasing_lease", [], |row| row.get(0))
            .map_err(StoreError::from)?;
        let stored = stored
            .map(id_from_sql)
            .transpose()
            .map_err(StoreError::from)?;
        let highest = stored.max(self.highest_removed);
        Ok(LeaseId::from_raw(highest.map_or(1, |id| id + 1)))
    }
}
