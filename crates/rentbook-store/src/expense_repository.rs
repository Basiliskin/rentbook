use rentbook_core::expenses::application::{ExpenseRepository, ExpenseRepositoryError};
use rentbook_core::expenses::domain::{Expense, ExpenseDetails, ExpenseParts, ExpensesError};
use rentbook_core::shared::{Currency, ExpenseCategoryId, ExpenseId, PropertyId, UnitId, VendorId};
use rusqlite::{params, Connection, Params, Row};
use thiserror::Error;

use crate::mapping::{
    date_from_sql, date_to_sql, id_from_sql, id_to_sql, money_from_sql, money_to_sql, MappingError,
};

const SELECT_EXPENSE: &str =
    "SELECT id, property_id, unit_id, category_id, amount_minor, currency, \
                              paid_on, note, vendor_id FROM expenses_expense";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored expense is invalid: {0}")]
    Restore(#[from] ExpensesError),
}

impl From<StoreError> for ExpenseRepositoryError {
    fn from(error: StoreError) -> Self {
        ExpenseRepositoryError::Storage(error.to_string())
    }
}

/// Expenses in the `expenses_expense` table of a borrowed connection.
///
/// Every write is a single statement on the connection and never opens a transaction of its
/// own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteExpenseRepository<'c> {
    conn: &'c Connection,
    installation: Currency,
    /// Ids removed through this repository, so `next_id` never hands one out again in the same
    /// transaction (a reused id would inherit the removed expense's document links).
    highest_removed: Option<u64>,
}

struct ExpenseRow {
    id: i64,
    property_id: Option<i64>,
    unit_id: Option<i64>,
    category_id: Option<i64>,
    amount_minor: i64,
    currency: String,
    paid_on: String,
    note: Option<String>,
    vendor_id: Option<i64>,
}

impl ExpenseRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            property_id: row.get(1)?,
            unit_id: row.get(2)?,
            category_id: row.get(3)?,
            amount_minor: row.get(4)?,
            currency: row.get(5)?,
            paid_on: row.get(6)?,
            note: row.get(7)?,
            vendor_id: row.get(8)?,
        })
    }

    fn rebuild(self, installation: Currency) -> Result<Expense, StoreError> {
        let raw_id = |stored: Option<i64>| stored.map(id_from_sql).transpose();
        Ok(Expense::restore(ExpenseParts {
            id: ExpenseId::from_raw(id_from_sql(self.id)?),
            details: ExpenseDetails {
                property_id: raw_id(self.property_id)?.map(PropertyId::from_raw),
                unit_id: raw_id(self.unit_id)?.map(UnitId::from_raw),
                category: ExpenseCategoryId::from_raw(id_from_sql(
                    self.category_id.ok_or(MappingError::MissingCategory)?,
                )?),
                amount: money_from_sql(self.amount_minor, &self.currency, installation)?,
                paid_on: date_from_sql(&self.paid_on)?,
                note: self.note,
                vendor_id: raw_id(self.vendor_id)?.map(VendorId::from_raw),
            },
        })?)
    }
}

impl<'c> SqliteExpenseRepository<'c> {
    pub fn new(conn: &'c Connection, installation: Currency) -> Self {
        Self {
            conn,
            installation,
            highest_removed: None,
        }
    }

    fn select(&self, filter: &str, params: impl Params) -> Result<Vec<Expense>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{SELECT_EXPENSE} {filter} ORDER BY id"))?;
        let rows = stmt
            .query_map(params, ExpenseRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|row| row.rebuild(self.installation))
            .collect()
    }

    fn write(&self, expense: &Expense) -> Result<(), StoreError> {
        let amount = money_to_sql(expense.amount(), self.installation)?;
        let raw_id = |raw: Option<u64>| raw.map(id_to_sql).transpose();
        self.conn
            .prepare_cached(
                "INSERT INTO expenses_expense \
                 (id, property_id, unit_id, category_id, amount_minor, currency, paid_on, note, \
                 vendor_id) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT (id) DO UPDATE SET property_id = excluded.property_id, \
                 unit_id = excluded.unit_id, category_id = excluded.category_id, \
                 amount_minor = excluded.amount_minor, currency = excluded.currency, \
                 paid_on = excluded.paid_on, note = excluded.note, \
                 vendor_id = excluded.vendor_id",
            )?
            .execute(params![
                id_to_sql(expense.id().raw())?,
                raw_id(expense.property_id().map(|id| id.raw()))?,
                raw_id(expense.unit_id().map(|id| id.raw()))?,
                id_to_sql(expense.category().raw())?,
                amount.minor(),
                amount.currency().as_str(),
                date_to_sql(expense.paid_on())?,
                expense.note(),
                raw_id(expense.vendor_id().map(|id| id.raw()))?,
            ])?;
        Ok(())
    }

    fn delete(&self, id: ExpenseId) -> Result<(), StoreError> {
        self.conn
            .prepare_cached("DELETE FROM expenses_expense WHERE id = ?1")?
            .execute([id_to_sql(id.raw())?])?;
        Ok(())
    }

    fn any_naming(&self, vendor: VendorId) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM expenses_expense WHERE vendor_id = ?1)",
            [id_to_sql(vendor.raw())?],
            |row| row.get(0),
        )?)
    }

    fn any_in(&self, category: ExpenseCategoryId) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM expenses_expense WHERE category_id = ?1)",
            [id_to_sql(category.raw())?],
            |row| row.get(0),
        )?)
    }

    fn highest_stored(&self) -> Result<Option<u64>, StoreError> {
        let highest: Option<i64> =
            self.conn
                .query_row("SELECT MAX(id) FROM expenses_expense", [], |row| row.get(0))?;
        Ok(highest.map(id_from_sql).transpose()?)
    }
}

impl ExpenseRepository for SqliteExpenseRepository<'_> {
    fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError> {
        let highest = self.highest_stored()?.max(self.highest_removed);
        Ok(ExpenseId::from_raw(highest.map_or(1, |id| id + 1)))
    }

    fn get(&self, id: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE id = ?1", [raw])?.pop())
    }

    fn save(&mut self, expense: &Expense) -> Result<(), ExpenseRepositoryError> {
        Ok(self.write(expense)?)
    }

    fn remove(&mut self, id: ExpenseId) -> Result<(), ExpenseRepositoryError> {
        self.delete(id)?;
        self.highest_removed = self.highest_removed.max(Some(id.raw()));
        Ok(())
    }

    fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError> {
        Ok(self.select("", [])?)
    }

    fn names_vendor(&self, vendor: VendorId) -> Result<bool, ExpenseRepositoryError> {
        Ok(self.any_naming(vendor)?)
    }

    fn names_category(&self, category: ExpenseCategoryId) -> Result<bool, ExpenseRepositoryError> {
        Ok(self.any_in(category)?)
    }
}
