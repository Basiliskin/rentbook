use proptest::prelude::*;
use rentbook_core::properties::domain::{
    PropertiesError, Property, PropertyAddress, PropertyAddressParts, PropertyParts, UnitParts,
    UnitSpecs,
};
use rentbook_core::shared::{PropertyId, UnitId};

fn unit(raw: u64) -> UnitId {
    UnitId::from_raw(raw)
}

fn property() -> Property {
    let address =
        PropertyAddress::new("Invented Street", Some("12"), "Springfield", None, "ZZ").unwrap();
    Property::new(PropertyId::from_raw(1), address)
}

fn property_with_unit(specs: UnitSpecs) -> Property {
    let mut property = property();
    property.add_unit(unit(1), "Apt 1", specs).unwrap();
    property
}

fn specs(beds: Option<u8>, baths: Option<u8>, area_sqm: Option<u32>) -> UnitSpecs {
    UnitSpecs {
        beds,
        baths,
        area_sqm,
        notes: None,
    }
}

fn add(specs: UnitSpecs) -> Result<(), PropertiesError> {
    property().add_unit(unit(1), "Apt 1", specs)
}

fn edit(specs: UnitSpecs) -> Result<(), PropertiesError> {
    property_with_unit(UnitSpecs::default()).edit_unit(unit(1), "Apt 1", specs)
}

fn both(specs: UnitSpecs) -> [Result<(), PropertiesError>; 2] {
    [add(specs.clone()), edit(specs)]
}

#[test]
fn inv_p3_beds_accept_zero_and_fifty_and_refuse_fifty_one() {
    assert_eq!(both(specs(Some(0), None, None)), [Ok(()), Ok(())]);
    assert_eq!(both(specs(Some(50), None, None)), [Ok(()), Ok(())]);
    let refused = Err(PropertiesError::BedsOutOfRange);
    assert_eq!(
        both(specs(Some(51), None, None)),
        [refused.clone(), refused]
    );
}

#[test]
fn inv_p3_baths_accept_zero_and_fifty_and_refuse_fifty_one() {
    assert_eq!(both(specs(None, Some(0), None)), [Ok(()), Ok(())]);
    assert_eq!(both(specs(None, Some(50), None)), [Ok(()), Ok(())]);
    let refused = Err(PropertiesError::BathsOutOfRange);
    assert_eq!(
        both(specs(None, Some(51), None)),
        [refused.clone(), refused]
    );
}

#[test]
fn inv_p3_area_accepts_one_to_one_hundred_thousand() {
    assert_eq!(both(specs(None, None, Some(1))), [Ok(()), Ok(())]);
    assert_eq!(both(specs(None, None, Some(100_000))), [Ok(()), Ok(())]);
    let refused = Err(PropertiesError::AreaOutOfRange);
    assert_eq!(
        both(specs(None, None, Some(0))),
        [refused.clone(), refused.clone()]
    );
    assert_eq!(
        both(specs(None, None, Some(100_001))),
        [refused.clone(), refused]
    );
}

#[test]
fn inv_p3_specs_that_are_not_given_are_accepted() {
    assert_eq!(both(specs(None, None, None)), [Ok(()), Ok(())]);
}

#[test]
fn inv_p3_the_first_field_out_of_range_is_reported_beds_then_baths_then_area() {
    assert_eq!(
        add(specs(Some(51), Some(51), Some(0))),
        Err(PropertiesError::BedsOutOfRange)
    );
    assert_eq!(
        add(specs(Some(2), Some(51), Some(0))),
        Err(PropertiesError::BathsOutOfRange)
    );
}

#[test]
fn inv_p3_a_refused_add_stores_no_unit() {
    let mut property = property();

    let _ = property.add_unit(unit(1), "Apt 1", specs(Some(60), None, None));

    assert!(property.units().is_empty());
}

#[test]
fn inv_p3_a_refused_edit_leaves_the_previous_specs() {
    let before = UnitSpecs {
        notes: Some("Corner flat".into()),
        ..specs(Some(2), Some(1), Some(70))
    };
    let mut property = property_with_unit(before.clone());

    let refused = property.edit_unit(unit(1), "Renamed", specs(Some(2), Some(1), Some(0)));

    assert_eq!(refused, Err(PropertiesError::AreaOutOfRange));
    let stored = property.unit(unit(1)).unwrap();
    assert_eq!(stored.specs(), &before);
    assert_eq!(stored.label(), "Apt 1");
}

#[test]
fn inv_p3_restore_loads_a_unit_with_out_of_range_specs() {
    let stored = specs(Some(200), Some(120), Some(0));
    let parts = PropertyParts {
        id: PropertyId::from_raw(2),
        address: PropertyAddressParts {
            street: "Invented Street".into(),
            house_number: None,
            city: "Springfield".into(),
            postal_code: None,
            country: "ZZ".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        },
        units: vec![UnitParts {
            id: unit(4),
            label: "Old loft".into(),
            specs: stored.clone(),
        }],
    };

    let property = Property::restore(parts).unwrap();

    assert_eq!(property.unit(unit(4)).unwrap().specs(), &stored);
}

proptest! {
    #[test]
    fn inv_p3_any_specs_inside_the_ranges_are_accepted_on_add_and_edit(
        beds in proptest::option::of(0u8..=50),
        baths in proptest::option::of(0u8..=50),
        area in proptest::option::of(1u32..=100_000),
    ) {
        let [added, edited] = both(specs(beds, baths, area));
        prop_assert_eq!(added, Ok(()));
        prop_assert_eq!(edited, Ok(()));
    }

    #[test]
    fn inv_p3_beds_or_baths_above_fifty_are_refused(value in 51u8..=u8::MAX) {
        prop_assert_eq!(add(specs(Some(value), None, None)), Err(PropertiesError::BedsOutOfRange));
        prop_assert_eq!(edit(specs(None, Some(value), None)), Err(PropertiesError::BathsOutOfRange));
    }
}
