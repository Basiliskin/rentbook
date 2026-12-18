use thiserror::Error;

use crate::shared::{PropertyId, UnitId};

use super::ports::{PropertyRepository, PropertyRepositoryError};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UnitLookupError {
    #[error("unit lookup failed: {0}")]
    Storage(String),
}

/// Read-only questions other modules may ask about units and properties; only ids cross it, never
/// a Property or Unit.
pub trait UnitLookup {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError>;
    /// The property the unit belongs to, or `None` for a unit not on record.
    fn unit_property(&self, unit_id: UnitId) -> Result<Option<PropertyId>, UnitLookupError>;
    fn property_exists(&self, property_id: PropertyId) -> Result<bool, UnitLookupError>;
}

pub struct RepositoryUnitLookup<'a>(pub &'a dyn PropertyRepository);

impl UnitLookup for RepositoryUnitLookup<'_> {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError> {
        Ok(self.0.property_with_unit(unit_id)?.is_some())
    }

    fn unit_property(&self, unit_id: UnitId) -> Result<Option<PropertyId>, UnitLookupError> {
        Ok(self
            .0
            .property_with_unit(unit_id)?
            .map(|property| property.id()))
    }

    fn property_exists(&self, property_id: PropertyId) -> Result<bool, UnitLookupError> {
        Ok(self.0.get(property_id)?.is_some())
    }
}

impl From<PropertyRepositoryError> for UnitLookupError {
    fn from(error: PropertyRepositoryError) -> Self {
        match error {
            PropertyRepositoryError::Storage(message) => UnitLookupError::Storage(message),
            other => UnitLookupError::Storage(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::broken_storage::BrokenProperties;

    #[test]
    fn a_property_store_fault_is_reported_as_a_lookup_storage_fault() {
        let lookup = RepositoryUnitLookup(&BrokenProperties);
        assert!(matches!(
            lookup.unit_exists(UnitId::from_raw(1)),
            Err(UnitLookupError::Storage(_))
        ));
        assert!(matches!(
            lookup.unit_property(UnitId::from_raw(1)),
            Err(UnitLookupError::Storage(_))
        ));
        assert!(matches!(
            lookup.property_exists(PropertyId::from_raw(1)),
            Err(UnitLookupError::Storage(_))
        ));
    }
}
