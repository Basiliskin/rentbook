use rentbook_core::properties::application::{PropertyRepository, PropertyRepositoryError};
use rentbook_core::properties::domain::{Address, Property, PropertyParts, UnitParts, UnitSpecs};
use rentbook_core::shared::{Currency, PropertyId, UnitId};
use rentbook_store::{migrations, SqlitePropertyRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;

const PASSWORD: &str = "correct horse battery staple";

fn open_vault_with(migrations: &[Migration]) -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let ils = Currency::new("ILS").unwrap();
    let pending = begin_setup(
        dir.path(),
        ils,
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations).unwrap();
    (dir, vault)
}

fn open_vault() -> (TempDir, UnlockedVault) {
    open_vault_with(migrations())
}

fn unit(id: u64, label: &str, specs: UnitSpecs) -> UnitParts {
    UnitParts {
        id: UnitId::from_raw(id),
        label: label.into(),
        specs,
    }
}

fn property(id: u64, units: Vec<UnitParts>) -> Property {
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(id),
        address_lines: vec![
            "12 Herzl St".into(),
            "Apt building B".into(),
            "Haifa".into(),
        ],
        units,
    })
    .unwrap()
}

fn full_specs() -> UnitSpecs {
    UnitSpecs {
        beds: Some(3),
        baths: Some(2),
        area_sqm: Some(84),
        notes: Some("Balcony faces the sea".into()),
    }
}

fn raw_unit(
    conn: &Connection,
    id: i64,
    property_id: i64,
    position: i64,
    label: &str,
) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO properties_unit (id, property_id, position, label) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, property_id, position, label],
    )
}

#[test]
fn a_property_with_full_and_empty_unit_specs_reads_back_equal() {
    let (_dir, vault) = open_vault();
    let mut repo = SqlitePropertyRepository::new(vault.connection());
    let stored = property(
        1,
        vec![
            unit(10, "Ground floor", full_specs()),
            unit(11, "Roof", UnitSpecs::default()),
        ],
    );

    repo.insert(stored.clone()).unwrap();

    assert_eq!(repo.get(PropertyId::from_raw(1)), Ok(Some(stored.clone())));
    assert_eq!(repo.all(), Ok(vec![stored.clone()]));
    assert_eq!(
        repo.property_with_unit(UnitId::from_raw(11)),
        Ok(Some(stored))
    );
    assert_eq!(repo.property_with_unit(UnitId::from_raw(12)), Ok(None));
    assert_eq!(repo.get(PropertyId::from_raw(2)), Ok(None));
}

#[test]
fn saving_an_edited_property_replaces_its_address_and_units() {
    let (_dir, vault) = open_vault();
    let mut repo = SqlitePropertyRepository::new(vault.connection());
    repo.insert(property(1, vec![unit(10, "A", full_specs())]))
        .unwrap();

    let mut edited = repo.get(PropertyId::from_raw(1)).unwrap().unwrap();
    edited.edit_address(Address::new(vec!["3 Allenby St".into()]).unwrap());
    edited
        .edit_unit(UnitId::from_raw(10), "B", UnitSpecs::default())
        .unwrap();
    edited
        .add_unit(UnitId::from_raw(11), "A", full_specs())
        .unwrap();
    repo.save(edited.clone()).unwrap();

    assert_eq!(repo.get(PropertyId::from_raw(1)), Ok(Some(edited)));
}

#[test]
fn inserting_an_existing_property_id_is_already_exists_and_saving_an_unknown_one_is_not_found() {
    let (_dir, vault) = open_vault();
    let mut repo = SqlitePropertyRepository::new(vault.connection());
    repo.insert(property(1, vec![])).unwrap();

    assert_eq!(
        repo.insert(property(1, vec![unit(10, "A", UnitSpecs::default())])),
        Err(PropertyRepositoryError::AlreadyExists(
            PropertyId::from_raw(1)
        ))
    );
    assert_eq!(
        repo.save(property(2, vec![])),
        Err(PropertyRepositoryError::NotFound(PropertyId::from_raw(2)))
    );
    assert_eq!(
        repo.get(PropertyId::from_raw(1)),
        Ok(Some(property(1, vec![])))
    );
}

#[test]
fn next_ids_follow_the_highest_stored_property_and_unit_across_properties() {
    let (_dir, vault) = open_vault();
    let mut repo = SqlitePropertyRepository::new(vault.connection());
    assert_eq!(repo.next_property_id(), Ok(PropertyId::from_raw(1)));
    assert_eq!(repo.next_unit_id(), Ok(UnitId::from_raw(1)));

    repo.insert(property(4, vec![unit(9, "A", UnitSpecs::default())]))
        .unwrap();
    repo.insert(property(2, vec![unit(3, "A", UnitSpecs::default())]))
        .unwrap();

    assert_eq!(repo.next_property_id(), Ok(PropertyId::from_raw(5)));
    assert_eq!(repo.next_unit_id(), Ok(UnitId::from_raw(10)));
}

#[test]
fn inv_p1_the_database_refuses_a_second_unit_with_the_same_label_in_one_property() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    SqlitePropertyRepository::new(conn)
        .insert(property(1, vec![]))
        .unwrap();
    SqlitePropertyRepository::new(conn)
        .insert(property(2, vec![]))
        .unwrap();

    raw_unit(conn, 10, 1, 0, "A").unwrap();
    assert!(raw_unit(conn, 11, 1, 1, "A").is_err());
    raw_unit(conn, 12, 2, 0, "A").unwrap();
    assert!(
        raw_unit(conn, 10, 2, 1, "B").is_err(),
        "unit ids are unique across properties"
    );
}

#[test]
fn a_stored_unit_the_domain_would_refuse_is_a_storage_error() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    SqlitePropertyRepository::new(conn)
        .insert(property(1, vec![]))
        .unwrap();
    raw_unit(conn, 10, 1, 0, "   ").unwrap();

    let repo = SqlitePropertyRepository::new(conn);
    assert!(matches!(
        repo.get(PropertyId::from_raw(1)),
        Err(PropertyRepositoryError::Storage(_))
    ));
}

#[test]
fn a_vault_at_version_three_gains_the_property_and_tenant_tables_on_unlock() {
    let (_dir, vault) = open_vault_with(&migrations()[..2]);
    let has_table = |conn: &Connection, name: &str| -> bool {
        conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
            [name],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert!(!has_table(vault.connection(), "properties_property"));

    let locked = vault.lock();
    let vault = unlock_with_password_with(locked.dir(), PASSWORD, migrations()).unwrap();

    for table in [
        "properties_property",
        "properties_address_line",
        "properties_unit",
        "leasing_tenant",
    ] {
        assert!(has_table(vault.connection(), table), "{table} missing");
    }
    let mut repo = SqlitePropertyRepository::new(vault.connection());
    repo.insert(property(1, vec![unit(10, "A", full_specs())]))
        .unwrap();
    assert_eq!(repo.all().unwrap().len(), 1);
}
