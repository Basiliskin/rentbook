use thiserror::Error;

use crate::properties::domain::Property;
use crate::shared::{PropertyId, UnitId};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PropertyRepositoryError {
    #[error("property {0:?} was not found")]
    NotFound(PropertyId),
    #[error("property {0:?} already exists")]
    AlreadyExists(PropertyId),
    #[error("property storage failed: {0}")]
    Storage(String),
}

pub trait PropertyRepository {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError>;
    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError>;
    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError>;
    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError>;
    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError>;

    /// The highest property id committed or staged in this transaction, plus one.
    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError>;

    /// The highest unit id across every property, committed or staged, plus one: unit ids are
    /// never reused between properties.
    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError>;
}
