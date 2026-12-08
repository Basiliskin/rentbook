use crate::shared::{PropertyId, UnitId};

use super::errors::PropertiesError;

/// Free-text address lines, each trimmed; blank lines are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    lines: Vec<String>,
}

impl Address {
    pub fn new(lines: Vec<String>) -> Result<Self, PropertiesError> {
        let lines: Vec<String> = lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        if lines.is_empty() {
            return Err(PropertiesError::EmptyAddress);
        }
        Ok(Self { lines })
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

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
    pub address_lines: Vec<String>,
    pub units: Vec<UnitParts>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    id: PropertyId,
    address: Address,
    units: Vec<Unit>,
}

impl Property {
    pub fn new(id: PropertyId, address: Address) -> Self {
        Self {
            id,
            address,
            units: Vec::new(),
        }
    }

    /// Rebuilds a stored property, re-checking every unit through the same path `add_unit` uses.
    pub fn restore(parts: PropertyParts) -> Result<Self, PropertiesError> {
        let mut property = Self::new(parts.id, Address::new(parts.address_lines)?);
        for unit in parts.units {
            property.add_unit(unit.id, &unit.label, unit.specs)?;
        }
        Ok(property)
    }

    pub fn id(&self) -> PropertyId {
        self.id
    }

    pub fn address(&self) -> &Address {
        &self.address
    }

    pub fn units(&self) -> &[Unit] {
        &self.units
    }

    pub fn unit(&self, unit_id: UnitId) -> Option<&Unit> {
        self.units.iter().find(|unit| unit.id == unit_id)
    }

    pub fn edit_address(&mut self, address: Address) {
        self.address = address;
    }

    /// INV-P1: the label must not already be used by another unit of this property.
    pub fn add_unit(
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
    pub fn edit_unit(
        &mut self,
        id: UnitId,
        label: &str,
        specs: UnitSpecs,
    ) -> Result<(), PropertiesError> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_id(raw: u64) -> UnitId {
        UnitId::from_raw(raw)
    }

    fn address() -> Address {
        Address::new(vec!["12 Invented Street".into(), "Springfield".into()]).unwrap()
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
            address_lines: vec!["12 Invented Street".into()],
            units: vec![unit_parts(1, "Apt 1"), unit_parts(2, "Apt 1")],
        };

        assert_eq!(Property::restore(parts), Err(duplicate("Apt 1")));
    }

    #[test]
    fn restore_refuses_a_unit_id_listed_twice() {
        let parts = PropertyParts {
            id: PropertyId::from_raw(1),
            address_lines: vec!["12 Invented Street".into()],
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
            address_lines: vec!["12 Invented Street".into(), "Springfield".into()],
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
            property.address().lines(),
            ["12 Invented Street", "Springfield"]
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
    fn address_with_only_blank_lines_is_refused() {
        assert_eq!(Address::new(vec![]), Err(PropertiesError::EmptyAddress));
        assert_eq!(
            Address::new(vec!["  ".into(), "".into()]),
            Err(PropertiesError::EmptyAddress)
        );
    }

    #[test]
    fn address_lines_are_trimmed_and_blank_lines_dropped() {
        let address = Address::new(vec![" 12 Invented Street ".into(), " ".into()]).unwrap();

        assert_eq!(address.lines(), ["12 Invented Street"]);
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
        let moved = Address::new(vec!["3 Other Road".into()]).unwrap();

        property.edit_address(moved.clone());

        assert_eq!(property.address(), &moved);
    }
}
