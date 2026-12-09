use std::ops::RangeInclusive;

use crate::shared::{PropertyId, UnitId};

use super::address::{PropertyAddress, PropertyAddressParts};
use super::errors::PropertiesError;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitSpecs {
    pub beds: Option<u8>,
    pub baths: Option<u8>,
    pub area_sqm: Option<u32>,
    pub notes: Option<String>,
}

/// A rentable space inside a property. Occupancy is derived from leases and never stored here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    id: UnitId,
    label: String,
    specs: UnitSpecs,
}

impl Unit {
    pub fn id(&self) -> UnitId {
        self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn specs(&self) -> &UnitSpecs {
        &self.specs
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitParts {
    pub id: UnitId,
    pub label: String,
    pub specs: UnitSpecs,
}

/// Every value of a stored property, as `Property::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyParts {
    pub id: PropertyId,
    pub address: PropertyAddressParts,
    pub units: Vec<UnitParts>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    id: PropertyId,
    address: PropertyAddress,
    units: Vec<Unit>,
}

impl Property {
    pub fn new(id: PropertyId, address: PropertyAddress) -> Self {
        Self {
            id,
            address,
            units: Vec::new(),
        }
    }

    /// Rebuilds a stored property. The address and unit specs load as stored, even when they
    /// would be refused today; unit labels and ids are still checked (INV-P1).
    pub fn restore(parts: PropertyParts) -> Result<Self, PropertiesError> {
        let mut property = Self::new(parts.id, PropertyAddress::restore(parts.address));
        for unit in parts.units {
            property.place_unit(unit.id, &unit.label, unit.specs)?;
        }
        Ok(property)
    }

    pub fn id(&self) -> PropertyId {
        self.id
    }

    pub fn address(&self) -> &PropertyAddress {
        &self.address
    }

    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    pub fn unit(&self, unit_id: UnitId) -> Option<&Unit> {
        self.units.iter().find(|unit| unit.id == unit_id)
    }

    /// Replaces the whole address, so a complete one also clears any review flag and old lines.
    pub fn edit_address(&mut self, address: PropertyAddress) {
        self.address = address;
    }

    /// INV-P1: the label must not already be used by another unit of this property.
    /// INV-P3: the specs must be within range.
    pub fn add_unit(
        &mut self,
        id: UnitId,
        label: &str,
        specs: UnitSpecs,
    ) -> Result<(), PropertiesError> {
        check_spec_ranges(&specs)?;
        self.place_unit(id, label, specs)
    }

    fn place_unit(
        &mut self,
        id: UnitId,
        label: &str,
        specs: UnitSpecs,
    ) -> Result<(), PropertiesError> {
        if self.unit(id).is_some() {
            return Err(PropertiesError::DuplicateUnitId(id));
        }
        let label = self.free_label(label, None)?;
        self.units.push(Unit { id, label, specs });
        Ok(())
    }

    /// INV-P1: a unit may keep its own label, but not take another unit's.
    /// INV-P3: the specs must be within range.
    pub fn edit_unit(
        &mut self,
        id: UnitId,
        label: &str,
        specs: UnitSpecs,
    ) -> Result<(), PropertiesError> {
        check_spec_ranges(&specs)?;
        let index = self
            .units
            .iter()
            .position(|unit| unit.id == id)
            .ok_or(PropertiesError::UnknownUnit(id))?;
        let label = self.free_label(label, Some(id))?;
        self.units[index] = Unit { id, label, specs };
        Ok(())
    }

    fn free_label(&self, label: &str, editing: Option<UnitId>) -> Result<String, PropertiesError> {
        let label = label.trim();
        if label.is_empty() {
            return Err(PropertiesError::EmptyUnitLabel);
        }
        let taken = self
            .units
            .iter()
            .any(|unit| Some(unit.id) != editing && unit.label == label);
        if taken {
            return Err(PropertiesError::DuplicateUnitLabel(label.to_owned()));
        }
        Ok(label.to_owned())
    }
}

const MAX_BEDS: u8 = 50;
const MAX_BATHS: u8 = 50;
const AREA_SQM_RANGE: RangeInclusive<u32> = 1..=100_000;

/// Fields are checked in a fixed order — beds, baths, area — so the first one out of range wins.
fn check_spec_ranges(specs: &UnitSpecs) -> Result<(), PropertiesError> {
    if specs.beds.is_some_and(|beds| beds > MAX_BEDS) {
        return Err(PropertiesError::BedsOutOfRange);
    }
    if specs.baths.is_some_and(|baths| baths > MAX_BATHS) {
        return Err(PropertiesError::BathsOutOfRange);
    }
    if specs
        .area_sqm
        .is_some_and(|area| !AREA_SQM_RANGE.contains(&area))
    {
        return Err(PropertiesError::AreaOutOfRange);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_id(raw: u64) -> UnitId {
        UnitId::from_raw(raw)
    }

    fn address() -> PropertyAddress {
        PropertyAddress::new("Invented Street", Some("12"), "Springfield", None, "ZZ").unwrap()
    }

    fn address_parts() -> PropertyAddressParts {
        PropertyAddressParts {
            street: "Invented Street".into(),
            house_number: Some("12".into()),
            city: "Springfield".into(),
            postal_code: Some("00000".into()),
            country: "ZZ".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        }
    }

    fn needs_review_parts() -> PropertyAddressParts {
        PropertyAddressParts {
            street: "12 Invented Street".into(),
            house_number: None,
            city: String::new(),
            postal_code: None,
            country: String::new(),
            needs_review: true,
            preserved_lines: vec!["Flat 2".into(), "Springfield".into()],
        }
    }

    fn property_with(labels: &[&str]) -> Property {
        let mut property = Property::new(PropertyId::from_raw(1), address());
        for (index, label) in labels.iter().enumerate() {
            property
                .add_unit(unit_id(index as u64 + 1), label, UnitSpecs::default())
                .unwrap();
        }
        property
    }

    fn unit_parts(raw: u64, label: &str) -> UnitParts {
        UnitParts {
            id: unit_id(raw),
            label: label.into(),
            specs: UnitSpecs::default(),
        }
    }

    fn duplicate(label: &str) -> PropertiesError {
        PropertiesError::DuplicateUnitLabel(label.into())
    }

    #[test]
    fn inv_p1_add_unit_refuses_a_label_already_in_the_property() {
        let mut property = property_with(&["Apt 1"]);

        assert_eq!(
            property.add_unit(unit_id(2), "Apt 1", UnitSpecs::default()),
            Err(duplicate("Apt 1"))
        );
        assert_eq!(property.units().len(), 1);
    }

    #[test]
    fn inv_p1_labels_are_compared_after_trimming() {
        let mut property = property_with(&["Apt 1"]);

        assert_eq!(
            property.add_unit(unit_id(2), " Apt 1 ", UnitSpecs::default()),
            Err(duplicate("Apt 1"))
        );
    }

    #[test]
    fn inv_p1_edit_unit_refuses_another_units_label() {
        let mut property = property_with(&["A", "B"]);

        assert_eq!(
            property.edit_unit(unit_id(2), "A", UnitSpecs::default()),
            Err(duplicate("A"))
        );
        assert_eq!(property.unit(unit_id(2)).unwrap().label(), "B");
    }

    #[test]
    fn inv_p1_edit_unit_may_keep_its_own_label() {
        let mut property = property_with(&["A", "B"]);
        let specs = UnitSpecs {
            beds: Some(3),
            ..UnitSpecs::default()
        };

        property.edit_unit(unit_id(1), "A", specs.clone()).unwrap();

        let unit = property.unit(unit_id(1)).unwrap();
        assert_eq!(unit.label(), "A");
        assert_eq!(unit.specs(), &specs);
    }

    #[test]
    fn inv_p1_restore_refuses_two_units_with_the_same_label() {
        let parts = PropertyParts {
            id: PropertyId::from_raw(1),
            address: address_parts(),
            units: vec![unit_parts(1, "Apt 1"), unit_parts(2, "Apt 1")],
        };

        assert_eq!(Property::restore(parts), Err(duplicate("Apt 1")));
    }

    #[test]
    fn restore_refuses_a_unit_id_listed_twice() {
        let parts = PropertyParts {
            id: PropertyId::from_raw(1),
            address: address_parts(),
            units: vec![unit_parts(1, "A"), unit_parts(1, "B")],
        };

        assert_eq!(
            Property::restore(parts),
            Err(PropertiesError::DuplicateUnitId(unit_id(1)))
        );
    }

    #[test]
    fn restore_round_trips_the_address_units_and_specs() {
        let specs = UnitSpecs {
            beds: Some(2),
            baths: Some(1),
            area_sqm: Some(68),
            notes: Some("Balcony facing the yard".into()),
        };
        let parts = PropertyParts {
            id: PropertyId::from_raw(4),
            address: address_parts(),
            units: vec![
                UnitParts {
                    id: unit_id(7),
                    label: "Ground floor".into(),
                    specs: specs.clone(),
                },
                unit_parts(9, "Roof"),
            ],
        };

        let property = Property::restore(parts).unwrap();

        assert_eq!(property.id(), PropertyId::from_raw(4));
        assert_eq!(
            property.address(),
            &PropertyAddress::restore(address_parts())
        );
        let unit = property.unit(unit_id(7)).unwrap();
        assert_eq!(unit.label(), "Ground floor");
        assert_eq!(unit.specs(), &specs);
        assert_eq!(property.unit(unit_id(9)).unwrap().label(), "Roof");
    }

    #[test]
    fn blank_unit_label_is_refused_on_add_and_edit() {
        let mut property = property_with(&["A"]);

        assert_eq!(
            property.add_unit(unit_id(2), "", UnitSpecs::default()),
            Err(PropertiesError::EmptyUnitLabel)
        );
        assert_eq!(
            property.edit_unit(unit_id(1), "   ", UnitSpecs::default()),
            Err(PropertiesError::EmptyUnitLabel)
        );
    }

    #[test]
    fn editing_an_unknown_unit_is_refused() {
        let mut property = property_with(&["A"]);

        assert_eq!(
            property.edit_unit(unit_id(5), "Z", UnitSpecs::default()),
            Err(PropertiesError::UnknownUnit(unit_id(5)))
        );
    }

    #[test]
    fn edit_address_replaces_the_address() {
        let mut property = property_with(&[]);
        let moved = PropertyAddress::new("Other Road", Some("3"), "Testville", None, "ZZ").unwrap();

        property.edit_address(moved.clone());

        assert_eq!(property.address(), &moved);
    }

    #[test]
    fn inv_p2_restore_loads_a_needs_review_address_without_city_or_country() {
        let parts = PropertyParts {
            id: PropertyId::from_raw(3),
            address: needs_review_parts(),
            units: vec![unit_parts(1, "A")],
        };

        let property = Property::restore(parts).unwrap();

        let address = property.address();
        assert_eq!(address.street(), "12 Invented Street");
        assert_eq!(address.city(), "");
        assert_eq!(address.country(), "");
        assert!(address.needs_review());
        assert_eq!(address.preserved_lines(), ["Flat 2", "Springfield"]);
    }

    #[test]
    fn inv_p2_editing_to_a_complete_address_clears_review_and_old_lines() {
        let mut property = Property::restore(PropertyParts {
            id: PropertyId::from_raw(3),
            address: needs_review_parts(),
            units: Vec::new(),
        })
        .unwrap();

        property.edit_address(address());

        assert!(!property.address().needs_review());
        assert!(property.address().preserved_lines().is_empty());
        assert_eq!(property.address().city(), "Springfield");
    }
}
