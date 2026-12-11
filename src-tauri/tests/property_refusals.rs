use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, edit_property_in, edit_unit_in, list_properties_in, AddressInput,
    UnitSpecsInput,
};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::{Property, PropertyAddress, PropertyAddressParts};
use rentbook_core::shared::{Currency, PropertyId};
use rentbook_store::SqlitePropertyRepository;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;

const PASSWORD: &str = "invented-correct-horse";
const BEDS: &str = "beds must be a whole number from 0 to 50";
const BATHS: &str = "baths must be a whole number from 0 to 50";
const AREA: &str = "area must be between 1 and 100000 m²";
const COUNTRY: &str = "choose a country from the list";

fn unlocked(dir: &Path) -> Session {
    let session = Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    );
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn address(street: &str, city: &str, country: &str) -> AddressInput {
    AddressInput {
        street: street.into(),
        house_number: None,
        city: city.into(),
        postal_code: None,
        country: country.into(),
    }
}

fn property(session: &Session) -> u64 {
    add_property_in(session, address("12 Invented St", "Haifa", "IL")).unwrap()
}

fn add_address(input: AddressInput) -> Result<u64, CommandError> {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    add_property_in(&session, input)
}

/// A vault whose one property carries an address still awaiting review, as migration 0006
/// leaves the old free-line records, opened by a fresh session.
fn session_with_a_needs_review_property(dir: &Path) -> Session {
    let pending = rentbook_vault::begin_setup(
        dir,
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault =
        rentbook_vault::confirm_setup_with(&pending, &words, rentbook_store::migrations()).unwrap();
    let address = PropertyAddress::restore(PropertyAddressParts {
        street: "7 Invented Lane".into(),
        house_number: None,
        city: String::new(),
        postal_code: None,
        country: String::new(),
        needs_review: true,
        preserved_lines: vec!["Flat 3".into(), "Invented Town 0000".into()],
    });
    SqlitePropertyRepository::new(vault.connection())
        .insert(Property::new(PropertyId::from_raw(1), address))
        .unwrap();
    drop(vault);

    let session = Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    );
    session.unlock_with_password(PASSWORD).unwrap();
    session
}

fn specs(beds: Option<f64>, baths: Option<f64>, area_sqm: Option<f64>) -> UnitSpecsInput {
    UnitSpecsInput {
        beds,
        baths,
        area_sqm,
        notes: None,
    }
}

fn refusal(kind: ErrorKind, message: &str) -> CommandError {
    CommandError {
        kind,
        message: message.into(),
        existing_document_id: None,
    }
}

fn add(specs: UnitSpecsInput) -> Result<u64, CommandError> {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let property = property(&session);
    add_unit_in(&session, property, "Flat A", specs)
}

#[test]
fn inv_p3_beds_fifty_one_is_refused_as_invalid_beds() {
    assert_eq!(
        add(specs(Some(51.0), None, None)),
        Err(refusal(ErrorKind::InvalidBeds, BEDS))
    );
}

#[test]
fn inv_p3_fractional_baths_are_refused_as_invalid_baths() {
    assert_eq!(
        add(specs(None, Some(2.5), None)),
        Err(refusal(ErrorKind::InvalidBaths, BATHS))
    );
}

#[test]
fn inv_p3_area_zero_is_refused_as_invalid_area() {
    assert_eq!(
        add(specs(None, None, Some(0.0))),
        Err(refusal(ErrorKind::InvalidArea, AREA))
    );
}

#[test]
fn inv_p3_beds_beyond_the_stored_width_are_refused_as_invalid_beds() {
    assert_eq!(
        add(specs(Some(300.0), None, None)),
        Err(refusal(ErrorKind::InvalidBeds, BEDS))
    );
}

#[test]
fn inv_p3_negative_beds_are_refused_as_invalid_beds() {
    assert_eq!(
        add(specs(Some(-1.0), None, None)),
        Err(refusal(ErrorKind::InvalidBeds, BEDS))
    );
}

#[test]
fn inv_p3_area_beyond_u32_is_refused_as_invalid_area() {
    assert_eq!(
        add(specs(None, None, Some(5_000_000_000.0))),
        Err(refusal(ErrorKind::InvalidArea, AREA))
    );
}

#[test]
fn inv_p3_edit_unit_refuses_out_of_range_specs_and_keeps_the_old_ones() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let property = property(&session);
    let unit = add_unit_in(&session, property, "Flat A", specs(Some(2.0), None, None)).unwrap();

    let refused = edit_unit_in(
        &session,
        unit,
        "Flat A",
        specs(Some(51.0), None, Some(70.0)),
    );

    assert_eq!(refused, Err(refusal(ErrorKind::InvalidBeds, BEDS)));
    let listed = list_properties_in(&session).unwrap();
    assert_eq!(listed[0].units[0].specs.beds, Some(2));
    assert_eq!(listed[0].units[0].specs.area_sqm, None);
}

#[test]
fn inv_p3_whole_numbers_in_range_are_stored() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let property = property(&session);

    add_unit_in(
        &session,
        property,
        "Flat A",
        specs(Some(50.0), Some(0.0), Some(100_000.0)),
    )
    .unwrap();

    let stored = &list_properties_in(&session).unwrap()[0].units[0].specs;
    assert_eq!(
        (stored.beds, stored.baths, stored.area_sqm),
        (Some(50), Some(0), Some(100_000))
    );
}

#[test]
fn inv_p3_out_of_range_specs_from_json_reach_the_specific_refusal() {
    let input: UnitSpecsInput = serde_json::from_str(r#"{"beds":300,"areaSqm":-4}"#).unwrap();

    assert_eq!(add(input), Err(refusal(ErrorKind::InvalidBeds, BEDS)));
}

#[test]
fn inv_p2_a_blank_street_is_refused_as_missing_street() {
    assert_eq!(
        add_address(address("   ", "Haifa", "IL")),
        Err(refusal(
            ErrorKind::MissingStreet,
            "an address needs a street"
        ))
    );
}

#[test]
fn inv_p2_a_blank_city_is_refused_as_missing_city() {
    assert_eq!(
        add_address(address("12 Invented St", " ", "IL")),
        Err(refusal(ErrorKind::MissingCity, "an address needs a city"))
    );
}

#[test]
fn inv_p2_an_unknown_country_code_is_refused_as_invalid_country() {
    assert_eq!(
        add_address(address("12 Invented St", "Haifa", "XX")),
        Err(refusal(ErrorKind::InvalidCountry, COUNTRY))
    );
}

#[test]
fn inv_p2_a_malformed_country_code_is_refused_as_invalid_country() {
    for country in ["ISR", "1", ""] {
        assert_eq!(
            add_address(address("12 Invented St", "Haifa", country)),
            Err(refusal(ErrorKind::InvalidCountry, COUNTRY)),
            "{country:?}"
        );
    }
}

#[test]
fn inv_p2_a_padded_lowercase_country_code_is_stored_uppercase() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());

    add_property_in(&session, address("12 Invented St", "Haifa", " il ")).unwrap();

    assert_eq!(
        list_properties_in(&session).unwrap()[0].address.country,
        "IL"
    );
}

#[test]
fn inv_p2_optional_parts_left_out_of_the_json_list_as_none() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let input: AddressInput =
        serde_json::from_str(r#"{"street":"Invented St","city":"Haifa","country":"IL"}"#).unwrap();

    add_property_in(&session, input).unwrap();

    let listed = &list_properties_in(&session).unwrap()[0].address;
    assert_eq!((&listed.house_number, &listed.postal_code), (&None, &None));
}

#[test]
fn inv_p2_a_refused_edit_keeps_the_stored_address() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let property = property(&session);

    let refused = edit_property_in(&session, property, address("1 Other St", "Haifa", "XX"));

    assert_eq!(refused, Err(refusal(ErrorKind::InvalidCountry, COUNTRY)));
    assert_eq!(
        list_properties_in(&session).unwrap()[0].address.street,
        "12 Invented St"
    );
}

#[test]
fn inv_p2_a_needs_review_property_lists_with_its_old_lines() {
    let dir = TempDir::new().unwrap();
    let session = session_with_a_needs_review_property(dir.path());

    let listed = &list_properties_in(&session).unwrap()[0].address;

    assert!(listed.needs_review);
    assert_eq!(listed.street, "7 Invented Lane");
    assert_eq!(listed.preserved_lines, ["Flat 3", "Invented Town 0000"]);
}

#[test]
fn inv_p2_saving_a_complete_address_clears_needs_review() {
    let dir = TempDir::new().unwrap();
    let session = session_with_a_needs_review_property(dir.path());

    edit_property_in(
        &session,
        1,
        AddressInput {
            house_number: Some("7".into()),
            postal_code: Some("0000".into()),
            ..address("Invented Lane", "Invented Town", "IL")
        },
    )
    .unwrap();

    let listed = &list_properties_in(&session).unwrap()[0].address;
    assert!(!listed.needs_review);
    assert!(listed.preserved_lines.is_empty());
    assert_eq!(
        (listed.house_number.as_deref(), listed.city.as_str()),
        (Some("7"), "Invented Town")
    );
}
