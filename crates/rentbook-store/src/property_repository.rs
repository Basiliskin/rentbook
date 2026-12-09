use rentbook_core::properties::application::{PropertyRepository, PropertyRepositoryError};
use rentbook_core::properties::domain::{
    PropertiesError, Property, PropertyAddressParts, PropertyParts, UnitParts, UnitSpecs,
};
use rentbook_core::shared::{PropertyId, UnitId};
use rusqlite::{params, Connection, OptionalExtension, Row};
use thiserror::Error;

use crate::mapping::{count_from_sql, id_from_sql, id_to_sql, position_to_sql, MappingError};

#[derive(Debug, Error)]
enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Mapping(#[from] MappingError),
    #[error("stored property is invalid: {0}")]
    Restore(#[from] PropertiesError),
}

impl From<StoreError> for PropertyRepositoryError {
    fn from(error: StoreError) -> Self {
        PropertyRepositoryError::Storage(error.to_string())
    }
}

/// Properties and their units in the `properties_*` tables of a borrowed connection.
///
/// Every write goes straight to the connection inside a savepoint and never opens a
/// transaction of its own, so a caller's transaction can wrap it and roll it back.
pub struct SqlitePropertyRepository<'c> {
    conn: &'c Connection,
}

struct UnitRow {
    id: i64,
    label: String,
    beds: Option<i64>,
    baths: Option<i64>,
    area_sqm: Option<i64>,
    notes: Option<String>,
}

impl UnitRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            label: row.get(1)?,
            beds: row.get(2)?,
            baths: row.get(3)?,
            area_sqm: row.get(4)?,
            notes: row.get(5)?,
        })
    }

    fn into_parts(self) -> Result<UnitParts, MappingError> {
        Ok(UnitParts {
            id: UnitId::from_raw(id_from_sql(self.id)?),
            label: self.label,
            specs: UnitSpecs {
                beds: self.beds.map(|v| count_from_sql("beds", v)).transpose()?,
                baths: self.baths.map(|v| count_from_sql("baths", v)).transpose()?,
                area_sqm: self
                    .area_sqm
                    .map(|v| count_from_sql("area_sqm", v))
                    .transpose()?,
                notes: self.notes,
            },
        })
    }
}

impl<'c> SqlitePropertyRepository<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        Self { conn }
    }

    fn ids(&self) -> Result<Vec<i64>, StoreError> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM properties_property ORDER BY id")?;
        let ids = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    fn rebuild(&self, id: i64) -> Result<Property, StoreError> {
        let parts = PropertyParts {
            id: PropertyId::from_raw(id_from_sql(id)?),
            address: self.address(id)?,
            units: self.units(id)?,
        };
        Ok(Property::restore(parts)?)
    }

    fn address(&self, property_id: i64) -> Result<PropertyAddressParts, StoreError> {
        let preserved_lines = self.preserved_lines(property_id)?;
        Ok(self.conn.query_row(
            "SELECT street, house_number, city, postal_code, country, needs_review \
             FROM properties_property WHERE id = ?1",
            [property_id],
            |row| {
                Ok(PropertyAddressParts {
                    street: row.get(0)?,
                    house_number: row.get(1)?,
                    city: row.get(2)?,
                    postal_code: row.get(3)?,
                    country: row.get(4)?,
                    needs_review: row.get(5)?,
                    preserved_lines,
                })
            },
        )?)
    }

    fn preserved_lines(&self, property_id: i64) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT line FROM properties_preserved_address_line WHERE property_id = ?1 \
             ORDER BY position",
        )?;
        let lines = stmt
            .query_map([property_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(lines)
    }

    fn units(&self, property_id: i64) -> Result<Vec<UnitParts>, StoreError> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, label, beds, baths, area_sqm, notes FROM properties_unit \
             WHERE property_id = ?1 ORDER BY position",
        )?;
        let rows = stmt
            .query_map([property_id], UnitRow::read)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .map(UnitRow::into_parts)
            .collect::<Result<_, _>>()?)
    }

    fn exists(&self, id: PropertyId) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM properties_property WHERE id = ?1)",
            [id_to_sql(id.raw())?],
            |row| row.get(0),
        )?)
    }

    fn next_after(&self, table: &str) -> Result<u64, StoreError> {
        let highest: Option<i64> =
            self.conn
                .query_row(&format!("SELECT MAX(id) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
        Ok(highest.map(id_from_sql).transpose()?.map_or(1, |id| id + 1))
    }

    fn write(&self, property: &Property) -> Result<(), StoreError> {
        let id = id_to_sql(property.id().raw())?;
        let address = property.address();
        self.conn.execute(
            "INSERT INTO properties_property \
             (id, street, house_number, city, postal_code, country, needs_review) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (id) DO UPDATE SET street = excluded.street, \
             house_number = excluded.house_number, city = excluded.city, \
             postal_code = excluded.postal_code, country = excluded.country, \
             needs_review = excluded.needs_review",
            params![
                id,
                address.street(),
                address.house_number(),
                address.city(),
                address.postal_code(),
                address.country(),
                address.needs_review(),
            ],
        )?;
        self.conn.execute(
            "DELETE FROM properties_preserved_address_line WHERE property_id = ?1",
            [id],
        )?;
        self.conn
            .execute("DELETE FROM properties_unit WHERE property_id = ?1", [id])?;
        for (position, line) in address.preserved_lines().iter().enumerate() {
            self.conn.execute(
                "INSERT INTO properties_preserved_address_line (property_id, position, line) \
                 VALUES (?1, ?2, ?3)",
                params![id, position_to_sql(position)?, line],
            )?;
        }
        for (position, unit) in property.units().iter().enumerate() {
            let specs = unit.specs();
            self.conn.execute(
                "INSERT INTO properties_unit (id, property_id, position, label, beds, baths, \
                 area_sqm, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id_to_sql(unit.id().raw())?,
                    id,
                    position_to_sql(position)?,
                    unit.label(),
                    specs.beds,
                    specs.baths,
                    specs.area_sqm,
                    specs.notes,
                ],
            )?;
        }
        Ok(())
    }

    /// Groups one property's statements so a failure leaves none of them behind.
    fn in_savepoint(
        &self,
        work: impl FnOnce() -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        self.conn.execute_batch("SAVEPOINT properties_write")?;
        match work() {
            Ok(()) => Ok(self.conn.execute_batch("RELEASE properties_write")?),
            Err(error) => {
                // The original failure is what the caller needs; a failed rollback here
                // surfaces on the caller's next statement or commit.
                let _ = self
                    .conn
                    .execute_batch("ROLLBACK TO properties_write; RELEASE properties_write");
                Err(error)
            }
        }
    }
}

impl PropertyRepository for SqlitePropertyRepository<'_> {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        if !self.exists(id)? {
            return Ok(None);
        }
        let id = id_to_sql(id.raw()).map_err(StoreError::from)?;
        Ok(Some(self.rebuild(id)?))
    }

    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        if self.exists(property.id())? {
            return Err(PropertyRepositoryError::AlreadyExists(property.id()));
        }
        Ok(self.in_savepoint(|| self.write(&property))?)
    }

    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        if !self.exists(property.id())? {
            return Err(PropertyRepositoryError::NotFound(property.id()));
        }
        Ok(self.in_savepoint(|| self.write(&property))?)
    }

    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        let ids = self.ids()?;
        Ok(ids
            .into_iter()
            .map(|id| self.rebuild(id))
            .collect::<Result<_, _>>()?)
    }

    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError> {
        let unit_id = id_to_sql(unit_id.raw()).map_err(StoreError::from)?;
        let owner: Option<i64> = self
            .conn
            .query_row(
                "SELECT property_id FROM properties_unit WHERE id = ?1",
                [unit_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(StoreError::from)?;
        Ok(owner.map(|id| self.rebuild(id)).transpose()?)
    }

    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        Ok(PropertyId::from_raw(
            self.next_after("properties_property")?,
        ))
    }

    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        Ok(UnitId::from_raw(self.next_after("properties_unit")?))
    }
}
