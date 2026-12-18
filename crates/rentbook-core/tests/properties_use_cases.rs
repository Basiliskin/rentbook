use std::collections::HashSet;

use rentbook_core::application::AppError;
use rentbook_core::properties::application::{
    add_property, add_unit, edit_property, edit_unit, PropertyRepository, PropertyRepositoryError,
    RepositoryUnitLookup, UnitLookup,
};
use rentbook_core::properties::domain::{PropertiesError, Property, PropertyAddress, UnitSpecs};
use rentbook_core::shared::{PropertyId, UnitId};

#[derive(Default)]
struct Properties(Vec<Property>);

impl PropertyRepository for Properties {
    fn get(&self, id: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(self.0.iter().find(|property| property.id() == id).cloned())
    }
    fn insert(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        if self.get(property.id())?.is_some() {
            return Err(PropertyRepositoryError::AlreadyExists(property.id()));
        }
        self.0.push(property);
        Ok(())
    }
    fn save(&mut self, property: Property) -> Result<(), PropertyRepositoryError> {
        let stored = self
            .0
            .iter_mut()
            .find(|stored| stored.id() == property.id())
            .ok_or(PropertyRepositoryError::NotFound(property.id()))?;
        *stored = property;
        Ok(())
    }
    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        Ok(self.0.clone())
    }
    fn property_with_unit(
        &self,
        unit_id: UnitId,
    ) -> Result<Option<Property>, PropertyRepositoryError> {
        Ok(self
            .0
            .iter()
            .find(|property| property.unit(unit_id).is_some())
            .cloned())
    }
    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        let highest = self.0.iter().map(|property| property.id().raw()).max();
        Ok(PropertyId::from_raw(highest.unwrap_or(0) + 1))
    }
    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        let highest = self
            .0
            .iter()
            .flat_map(|property| property.units())
            .map(|unit| unit.id().raw())
            .max();
        Ok(UnitId::from_raw(highest.unwrap_or(0) + 1))
    }
}

struct BrokenProperties;

impl PropertyRepository for BrokenProperties {
    fn get(&self, _: PropertyId) -> Result<Option<Property>, PropertyRepositoryError> {
        Err(fault())
    }
    fn insert(&mut self, _: Property) -> Result<(), PropertyRepositoryError> {
        Err(fault())
    }
    fn save(&mut self, _: Property) -> Result<(), PropertyRepositoryError> {
        Err(fault())
    }
    fn all(&self) -> Result<Vec<Property>, PropertyRepositoryError> {
        Err(fault())
    }
    fn property_with_unit(&self, _: UnitId) -> Result<Option<Property>, PropertyRepositoryError> {
        Err(fault())
    }
    fn next_property_id(&self) -> Result<PropertyId, PropertyRepositoryError> {
        Err(fault())
    }
    fn next_unit_id(&self) -> Result<UnitId, PropertyRepositoryError> {
        Err(fault())
    }
}

fn fault() -> PropertyRepositoryError {
    PropertyRepositoryError::Storage("disk unplugged".into())
}

fn address(street: &str) -> PropertyAddress {
    PropertyAddress::new(street, None, "Testville", None, "ZZ").unwrap()
}

fn no_specs() -> UnitSpecs {
    UnitSpecs::default()
}

#[test]
fn empty_repository_hands_out_id_one_for_properties_and_units() {
    let properties = Properties::default();

    assert_eq!(properties.next_property_id(), Ok(PropertyId::from_raw(1)));
    assert_eq!(properties.next_unit_id(), Ok(UnitId::from_raw(1)));
}

#[test]
fn add_property_takes_the_next_id_and_stores_the_address() {
    let mut properties = Properties::default();

    let first = add_property(&mut properties, address("12 Invented Street")).unwrap();
    let second = add_property(&mut properties, address("3 Other Road")).unwrap();

    assert_eq!(first, PropertyId::from_raw(1));
    assert_eq!(second, PropertyId::from_raw(2));
    let stored = properties.get(second).unwrap().unwrap();
    assert_eq!(stored.address(), &address("3 Other Road"));
    assert!(stored.units().is_empty());
}

#[test]
fn unit_ids_never_repeat_across_properties() {
    let mut properties = Properties::default();
    let north = add_property(&mut properties, address("1 North Lane")).unwrap();
    let south = add_property(&mut properties, address("2 South Lane")).unwrap();

    let ids = [
        add_unit(&mut properties, north, "Apt 1", no_specs()).unwrap(),
        add_unit(&mut properties, south, "Apt 1", no_specs()).unwrap(),
        add_unit(&mut properties, north, "Apt 2", no_specs()).unwrap(),
        add_unit(&mut properties, south, "Apt 2", no_specs()).unwrap(),
    ];

    let distinct: HashSet<_> = ids.iter().collect();
    assert_eq!(distinct.len(), 4);
    let stored: Vec<UnitId> = properties
        .all()
        .unwrap()
        .iter()
        .flat_map(|property| property.units().iter().map(|unit| unit.id()))
        .collect();
    assert_eq!(stored.iter().collect::<HashSet<_>>().len(), 4);
}

#[test]
fn next_unit_id_follows_a_unit_added_earlier_in_the_same_repository() {
    let mut properties = Properties::default();
    let property = add_property(&mut properties, address("1 North Lane")).unwrap();
    let first = add_unit(&mut properties, property, "Apt 1", no_specs()).unwrap();

    assert_eq!(
        properties.next_unit_id(),
        Ok(UnitId::from_raw(first.raw() + 1))
    );
}

#[test]
fn add_unit_refuses_a_duplicate_label_as_a_properties_error() {
    let mut properties = Properties::default();
    let property = add_property(&mut properties, address("1 North Lane")).unwrap();
    add_unit(&mut properties, property, "Apt 1", no_specs()).unwrap();

    assert_eq!(
        add_unit(&mut properties, property, "Apt 1", no_specs()),
        Err(AppError::Properties(PropertiesError::DuplicateUnitLabel(
            "Apt 1".into()
        )))
    );
    assert_eq!(properties.get(property).unwrap().unwrap().units().len(), 1);
}

#[test]
fn add_unit_to_an_unknown_property_is_refused() {
    let mut properties = Properties::default();

    assert_eq!(
        add_unit(
            &mut properties,
            PropertyId::from_raw(9),
            "Apt 1",
            no_specs()
        ),
        Err(AppError::PropertyNotFound(PropertyId::from_raw(9)))
    );
}

#[test]
fn edit_unit_changes_label_and_specs_in_place() {
    let mut properties = Properties::default();
    let property = add_property(&mut properties, address("1 North Lane")).unwrap();
    let unit = add_unit(&mut properties, property, "Apt 1", no_specs()).unwrap();
    let specs = UnitSpecs {
        beds: Some(2),
        baths: Some(1),
        area_sqm: Some(55),
        notes: Some("Faces the garden".into()),
    };

    edit_unit(&mut properties, unit, "Garden flat", specs.clone()).unwrap();

    let stored = properties.property_with_unit(unit).unwrap().unwrap();
    let edited = stored.unit(unit).unwrap();
    assert_eq!(edited.label(), "Garden flat");
    assert_eq!(edited.specs(), &specs);
}

#[test]
fn edit_unit_refuses_another_units_label_and_an_unknown_unit() {
    let mut properties = Properties::default();
    let property = add_property(&mut properties, address("1 North Lane")).unwrap();
    add_unit(&mut properties, property, "A", no_specs()).unwrap();
    let b = add_unit(&mut properties, property, "B", no_specs()).unwrap();

    assert_eq!(
        edit_unit(&mut properties, b, "A", no_specs()),
        Err(AppError::Properties(PropertiesError::DuplicateUnitLabel(
            "A".into()
        )))
    );
    assert_eq!(
        edit_unit(&mut properties, UnitId::from_raw(99), "Z", no_specs()),
        Err(AppError::UnitNotFound(UnitId::from_raw(99)))
    );
}

#[test]
fn edit_property_replaces_the_address_and_refuses_an_unknown_property() {
    let mut properties = Properties::default();
    let property = add_property(&mut properties, address("1 North Lane")).unwrap();

    edit_property(&mut properties, property, address("1 North Lane, Floor 2")).unwrap();

    assert_eq!(
        properties.get(property).unwrap().unwrap().address(),
        &address("1 North Lane, Floor 2")
    );
    assert_eq!(
        edit_property(&mut properties, PropertyId::from_raw(9), address("x")),
        Err(AppError::PropertyNotFound(PropertyId::from_raw(9)))
    );
}

#[test]
fn unit_lookup_finds_units_on_any_property_and_not_invented_ids() {
    let mut properties = Properties::default();
    add_property(&mut properties, address("1 North Lane")).unwrap();
    let south = add_property(&mut properties, address("2 South Lane")).unwrap();
    let unit = add_unit(&mut properties, south, "Apt 1", no_specs()).unwrap();

    let lookup = RepositoryUnitLookup(&properties);

    assert_eq!(lookup.unit_exists(unit), Ok(true));
    assert_eq!(lookup.unit_exists(UnitId::from_raw(404)), Ok(false));
}

#[test]
fn unit_lookup_names_the_property_a_unit_is_on_and_which_properties_exist() {
    let mut properties = Properties::default();
    let north = add_property(&mut properties, address("1 North Lane")).unwrap();
    let south = add_property(&mut properties, address("2 South Lane")).unwrap();
    let north_flat = add_unit(&mut properties, north, "Apt 1", no_specs()).unwrap();
    let south_flat = add_unit(&mut properties, south, "Apt 1", no_specs()).unwrap();

    let lookup = RepositoryUnitLookup(&properties);

    assert_eq!(lookup.unit_property(north_flat), Ok(Some(north)));
    assert_eq!(lookup.unit_property(south_flat), Ok(Some(south)));
    assert_eq!(lookup.unit_property(UnitId::from_raw(404)), Ok(None));
    assert_eq!(lookup.property_exists(south), Ok(true));
    assert_eq!(lookup.property_exists(PropertyId::from_raw(404)), Ok(false));
}

#[test]
fn storage_faults_surface_as_storage_errors_not_as_missing_rows() {
    let mut broken = BrokenProperties;

    assert_eq!(
        add_property(&mut broken, address("1 North Lane")),
        Err(AppError::Storage("disk unplugged".into()))
    );
    assert_eq!(
        edit_unit(&mut broken, UnitId::from_raw(1), "A", no_specs()),
        Err(AppError::Storage("disk unplugged".into()))
    );
    assert_eq!(
        RepositoryUnitLookup(&broken)
            .unit_exists(UnitId::from_raw(1))
            .map_err(AppError::from),
        Err(AppError::Storage("disk unplugged".into()))
    );
    assert_eq!(
        RepositoryUnitLookup(&broken)
            .unit_property(UnitId::from_raw(1))
            .map_err(AppError::from),
        Err(AppError::Storage("disk unplugged".into()))
    );
    assert_eq!(
        RepositoryUnitLookup(&broken)
            .property_exists(PropertyId::from_raw(1))
            .map_err(AppError::from),
        Err(AppError::Storage("disk unplugged".into()))
    );
}
