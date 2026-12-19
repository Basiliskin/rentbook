use rentbook_core::expenses::application::{VendorRepository, VendorRepositoryError};
use rentbook_core::expenses::domain::{ExpensesError, Vendor, VendorDetails, VendorParts};
use rentbook_core::shared::VendorId;
use rusqlite::{params, Connection, Params, Row};
use thiserror::Error;

use crate::mapping::{id_from_sql, id_to_sql, MappingError};

const SELECT_VENDOR: &str = "SELECT id, name, phone, email, address, business_number, note, \
                             hidden FROM expenses_vendor";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored vendor is invalid: {0}")]
    Restore(#[from] ExpensesError),
}

impl From<StoreError> for VendorRepositoryError {
    fn from(error: StoreError) -> Self {
        VendorRepositoryError::Storage(error.to_string())
    }
}

/// Vendors in the `expenses_vendor` table of a borrowed connection.
///
/// Every write is a single statement on the connection and never opens a transaction of its
/// own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteVendorRepository<'c> {
    conn: &'c Connection,
    /// Ids removed through this repository, so `next_id` never hands one out again in the same
    /// transaction (a reused id would inherit the removed vendor's document links).
    highest_removed: Option<u64>,
}

struct VendorRow {
    id: i64,
    name: String,
    phone: Option<String>,
    email: Option<String>,
    address: Option<String>,
    business_number: Option<String>,
    note: Option<String>,
    hidden: i64,
}

impl VendorRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            phone: row.get(2)?,
            email: row.get(3)?,
            address: row.get(4)?,
            business_number: row.get(5)?,
            note: row.get(6)?,
            hidden: row.get(7)?,
        })
    }

    fn rebuild(self) -> Result<Vendor, StoreError> {
        Ok(Vendor::restore(VendorParts {
            id: VendorId::from_raw(id_from_sql(self.id)?),
            details: VendorDetails {
                name: self.name,
                phone: self.phone,
                email: self.email,
                address: self.address,
                business_number: self.business_number,
                note: self.note,
            },
            hidden: hidden_from_sql(self.hidden)?,
        })?)
    }
}

fn hidden_to_sql(hidden: bool) -> i64 {
    match hidden {
        false => 0,
        true => 1,
    }
}

fn hidden_from_sql(stored: i64) -> Result<bool, MappingError> {
    match stored {
        0 => Ok(false),
        1 => Ok(true),
        value => Err(MappingError::OutOfRange {
            column: "hidden",
            value,
        }),
    }
}

impl<'c> SqliteVendorRepository<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        Self {
            conn,
            highest_removed: None,
        }
    }

    fn select(&self, filter: &str, params: impl Params) -> Result<Vec<Vendor>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{SELECT_VENDOR} {filter} ORDER BY id"))?;
        let rows = stmt
            .query_map(params, VendorRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(VendorRow::rebuild).collect()
    }

    fn write(&self, vendor: &Vendor) -> Result<(), StoreError> {
        self.conn
            .prepare_cached(
                "INSERT INTO expenses_vendor \
                 (id, name, phone, email, address, business_number, note, hidden) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                 ON CONFLICT (id) DO UPDATE SET name = excluded.name, \
                 phone = excluded.phone, email = excluded.email, address = excluded.address, \
                 business_number = excluded.business_number, note = excluded.note, \
                 hidden = excluded.hidden",
            )?
            .execute(params![
                id_to_sql(vendor.id().raw())?,
                vendor.name(),
                vendor.phone(),
                vendor.email(),
                vendor.address(),
                vendor.business_number(),
                vendor.note(),
                hidden_to_sql(vendor.is_hidden()),
            ])?;
        Ok(())
    }

    fn delete(&self, id: VendorId) -> Result<(), StoreError> {
        self.conn
            .prepare_cached("DELETE FROM expenses_vendor WHERE id = ?1")?
            .execute([id_to_sql(id.raw())?])?;
        Ok(())
    }

    fn highest_stored(&self) -> Result<Option<u64>, StoreError> {
        let highest: Option<i64> =
            self.conn
                .query_row("SELECT MAX(id) FROM expenses_vendor", [], |row| row.get(0))?;
        Ok(highest.map(id_from_sql).transpose()?)
    }
}

impl VendorRepository for SqliteVendorRepository<'_> {
    fn next_id(&self) -> Result<VendorId, VendorRepositoryError> {
        let highest = self.highest_stored()?.max(self.highest_removed);
        Ok(VendorId::from_raw(highest.map_or(1, |id| id + 1)))
    }

    fn get(&self, id: VendorId) -> Result<Option<Vendor>, VendorRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE id = ?1", [raw])?.pop())
    }

    fn save(&mut self, vendor: &Vendor) -> Result<(), VendorRepositoryError> {
        Ok(self.write(vendor)?)
    }

    fn remove(&mut self, id: VendorId) -> Result<(), VendorRepositoryError> {
        self.delete(id)?;
        self.highest_removed = self.highest_removed.max(Some(id.raw()));
        Ok(())
    }

    fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError> {
        Ok(self.select("", [])?)
    }
}
