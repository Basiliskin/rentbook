use crate::application::AppError;
use crate::properties::domain::{Property, PropertyAddress, UnitSpecs};
use crate::shared::{PropertyId, UnitId};

use super::ports::PropertyRepository;

pub fn add_property(
    properties: &mut dyn PropertyRepository,
    address: PropertyAddress,
) -> Result<PropertyId, AppError> {
    let id = properties.next_property_id()?;
    properties.insert(Property::new(id, address))?;
    Ok(id)
}

pub fn edit_property(
    properties: &mut dyn PropertyRepository,
    property_id: PropertyId,
    address: PropertyAddress,
) -> Result<(), AppError> {
    let mut property = load(properties, property_id)?;
    property.edit_address(address);
    properties.save(property)?;
    Ok(())
}

/// The new unit's id comes from the repository, so it is unique across every property.
pub fn add_unit(
    properties: &mut dyn PropertyRepository,
    property_id: PropertyId,
    label: &str,
    specs: UnitSpecs,
) -> Result<UnitId, AppError> {
    let mut property = load(properties, property_id)?;
    let unit_id = properties.next_unit_id()?;
    property.add_unit(unit_id, label, specs)?;
    properties.save(property)?;
    Ok(unit_id)
}

pub fn edit_unit(
    properties: &mut dyn PropertyRepository,
    unit_id: UnitId,
    label: &str,
    specs: UnitSpecs,
) -> Result<(), AppError> {
    let mut property = properties
        .property_with_unit(unit_id)?
        .ok_or(AppError::UnitNotFound(unit_id))?;
    property.edit_unit(unit_id, label, specs)?;
    properties.save(property)?;
    Ok(())
}

fn load(
    properties: &dyn PropertyRepository,
    property_id: PropertyId,
) -> Result<Property, AppError> {
    properties
        .get(property_id)?
        .ok_or(AppError::PropertyNotFound(property_id))
}
