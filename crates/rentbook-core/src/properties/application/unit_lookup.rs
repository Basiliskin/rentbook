use thiserror::Error;

use crate::shared::UnitId;

use super::ports::{PropertyRepository, PropertyRepositoryError};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UnitLookupError {
    #[error("unit lookup failed: {0}")]
    Storage(String),
}

/// Read-only question other modules may ask about units; no Property or Unit crosses it.
pub trait UnitLookup {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError>;
}

pub struct RepositoryUnitLookup<'a>(pub &'a dyn PropertyRepository);

impl UnitLookup for RepositoryUnitLookup<'_> {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError> {
        Ok(self.0.property_with_unit(unit_id)?.is_some())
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
    }
}
