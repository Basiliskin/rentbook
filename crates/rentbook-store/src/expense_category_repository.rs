use rentbook_core::expenses::application::{
    ExpenseCategoryRepository, ExpenseCategoryRepositoryError,
};
use rentbook_core::expenses::domain::{
    CategoryName, ExpenseCategory, ExpenseCategoryParts, SeededCategoryKey,
};
use rentbook_core::shared::ExpenseCategoryId;
use rusqlite::{Connection, Params, Row};
use thiserror::Error;

use crate::mapping::{id_from_sql, id_to_sql, seed_key_from_text, seed_key_text, MappingError};

const SELECT_CATEGORY: &str = "SELECT id, seed_key, name FROM expenses_category";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
}

impl From<StoreError> for ExpenseCategoryRepositoryError {
    fn from(error: StoreError) -> Self {
        ExpenseCategoryRepositoryError::Storage(error.to_string())
    }
}

/// Expense categories in the `expenses_category` table of a borrowed connection. Migration 0015
/// seeds the nine built-in ones with ids 1 to 9, so id order lists them first.
pub struct SqliteExpenseCategoryRepository<'c> {
    conn: &'c Connection,
}

struct CategoryRow {
    id: i64,
    seed_key: Option<String>,
    name: String,
}

impl CategoryRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            seed_key: row.get(1)?,
            name: row.get(2)?,
        })
    }

    fn rebuild(self) -> Result<ExpenseCategory, StoreError> {
        Ok(ExpenseCategory::restore(ExpenseCategoryParts {
            id: ExpenseCategoryId::from_raw(id_from_sql(self.id)?),
            name: self.name,
            seed_key: self
                .seed_key
                .as_deref()
                .map(seed_key_from_text)
                .transpose()?,
        }))
    }
}

impl<'c> SqliteExpenseCategoryRepository<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        Self { conn }
    }

    fn select(
        &self,
        filter: &str,
        params: impl Params,
    ) -> Result<Vec<ExpenseCategory>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{SELECT_CATEGORY} {filter} ORDER BY id"))?;
        let rows = stmt
            .query_map(params, CategoryRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(CategoryRow::rebuild).collect()
    }
}

impl ExpenseCategoryRepository for SqliteExpenseCategoryRepository<'_> {
    fn list(&self) -> Result<Vec<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        Ok(self.select("", [])?)
    }

    fn get(
        &self,
        id: ExpenseCategoryId,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE id = ?1", [raw])?.pop())
    }

    fn find_by_key(
        &self,
        key: SeededCategoryKey,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
        Ok(self
            .select("WHERE seed_key = ?1", [seed_key_text(key)])?
            .pop())
    }

    fn insert(
        &mut self,
        name: &CategoryName,
    ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError> {
        let mut stmt = self
            .conn
            .prepare_cached("INSERT INTO expenses_category (seed_key, name) VALUES (NULL, ?1)")
            .map_err(StoreError::from)?;
        let rowid = stmt.insert([name.as_str()]).map_err(StoreError::from)?;
        let raw = id_from_sql(rowid).map_err(StoreError::from)?;
        Ok(ExpenseCategoryId::from_raw(raw))
    }

    fn rename(
        &mut self,
        id: ExpenseCategoryId,
        name: &CategoryName,
    ) -> Result<(), ExpenseCategoryRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        self.conn
            .prepare_cached("UPDATE expenses_category SET name = ?1 WHERE id = ?2")
            .and_then(|mut stmt| stmt.execute(rusqlite::params![name.as_str(), raw]))
            .map_err(StoreError::from)?;
        Ok(())
    }

    fn delete(&mut self, id: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        self.conn
            .prepare_cached("DELETE FROM expenses_category WHERE id = ?1")
            .and_then(|mut stmt| stmt.execute([raw]))
            .map_err(StoreError::from)?;
        Ok(())
    }
}
