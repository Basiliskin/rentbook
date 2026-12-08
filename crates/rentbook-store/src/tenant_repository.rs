use rentbook_core::leasing::application::{TenantRepository, TenantRepositoryError};
use rentbook_core::leasing::domain::{LeasingError, Tenant, TenantDetails, TenantParts};
use rentbook_core::shared::TenantId;
use rusqlite::{params, Connection, Params, Row};
use thiserror::Error;

use crate::mapping::{id_from_sql, id_to_sql, MappingError};

const SELECT_TENANT: &str = "SELECT id, display_name, phone, email, notes FROM leasing_tenant";

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored tenant is invalid: {0}")]
    Restore(#[from] LeasingError),
}

impl From<StoreError> for TenantRepositoryError {
    fn from(error: StoreError) -> Self {
        TenantRepositoryError::Storage(error.to_string())
    }
}

/// Tenants in the `leasing_tenant` table of a borrowed connection.
///
/// Every write is a single statement on the connection and never opens a transaction of its
/// own, so a caller's transaction can wrap it and roll it back.
pub struct SqliteTenantRepository<'c> {
    conn: &'c Connection,
}

struct TenantRow {
    id: i64,
    display_name: String,
    phone: Option<String>,
    email: Option<String>,
    notes: Option<String>,
}

impl TenantRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            display_name: row.get(1)?,
            phone: row.get(2)?,
            email: row.get(3)?,
            notes: row.get(4)?,
        })
    }

    fn rebuild(self) -> Result<Tenant, StoreError> {
        Ok(Tenant::restore(TenantParts {
            id: TenantId::from_raw(id_from_sql(self.id)?),
            details: TenantDetails {
                display_name: self.display_name,
                phone: self.phone,
                email: self.email,
                notes: self.notes,
            },
        })?)
    }
}

impl<'c> SqliteTenantRepository<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        Self { conn }
    }

    fn select(&self, filter: &str, params: impl Params) -> Result<Vec<Tenant>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{SELECT_TENANT} {filter} ORDER BY id"))?;
        let rows = stmt
            .query_map(params, TenantRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(TenantRow::rebuild).collect()
    }

    fn exists(&self, id: TenantId) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM leasing_tenant WHERE id = ?1)",
            [id_to_sql(id.raw())?],
            |row| row.get(0),
        )?)
    }

    fn write(&self, tenant: &Tenant) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO leasing_tenant (id, display_name, phone, email, notes) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (id) DO UPDATE SET display_name = excluded.display_name, \
             phone = excluded.phone, email = excluded.email, notes = excluded.notes",
            params![
                id_to_sql(tenant.id().raw())?,
                tenant.display_name(),
                tenant.phone(),
                tenant.email(),
                tenant.notes(),
            ],
        )?;
        Ok(())
    }
}

impl TenantRepository for SqliteTenantRepository<'_> {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        let raw = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(self.select("WHERE id = ?1", [raw])?.pop())
    }

    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if self.exists(tenant.id())? {
            return Err(TenantRepositoryError::AlreadyExists(tenant.id()));
        }
        Ok(self.write(&tenant)?)
    }

    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if !self.exists(tenant.id())? {
            return Err(TenantRepositoryError::NotFound(tenant.id()));
        }
        Ok(self.write(&tenant)?)
    }

    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        Ok(self.select("", [])?)
    }

    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        let highest: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM leasing_tenant", [], |row| row.get(0))
            .map_err(StoreError::from)?;
        let highest = highest
            .map(id_from_sql)
            .transpose()
            .map_err(StoreError::from)?;
        Ok(TenantId::from_raw(highest.map_or(1, |id| id + 1)))
    }
}
