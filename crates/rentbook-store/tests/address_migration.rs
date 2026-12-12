use rentbook_core::properties::application::PropertyRepository;
use rentbook_core::properties::domain::PropertyAddressParts;
use rentbook_core::shared::{Currency, PropertyId};
use rentbook_store::{migrations, SqlitePropertyRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, unlock_with_password_with,
    Argon2Params, UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const BEFORE_ADDRESS_MIGRATION: usize = 4;

fn old_schema_vault(profile: &TempDir) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        Currency::new("ILS").unwrap(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, &migrations()[..BEFORE_ADDRESS_MIGRATION]).unwrap()
}

/// Property 1 has three lines stored at gapped positions, property 2 has none.
fn seed_old_shape(conn: &Connection) {
    for id in [1, 2] {
        conn.execute("INSERT INTO properties_property (id) VALUES (?1)", [id])
            .unwrap();
    }
    for (position, line) in [
        (5, "Invented Town 0000"),
        (0, "7 Invented Lane"),
        (2, "Flat 3"),
    ] {
        conn.execute(
            "INSERT INTO properties_address_line (property_id, position, line) \
             VALUES (1, ?1, ?2)",
            params![position, line],
        )
        .unwrap();
    }
}

fn needs_review(street: &str, preserved_lines: &[&str]) -> PropertyAddressParts {
    PropertyAddressParts {
        street: street.into(),
        house_number: None,
        city: String::new(),
        postal_code: None,
        country: String::new(),
        needs_review: true,
        preserved_lines: preserved_lines.iter().map(|&line| line.into()).collect(),
    }
}

fn stored_address(conn: &Connection, id: i64) -> PropertyAddressParts {
    let mut stmt = conn
        .prepare(
            "SELECT line FROM properties_preserved_address_line \
             WHERE property_id = ?1 ORDER BY position",
        )
        .unwrap();
    let preserved_lines = stmt
        .query_map([id], |row| row.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap();
    conn.query_row(
        "SELECT street, house_number, city, postal_code, country, needs_review \
         FROM properties_property WHERE id = ?1",
        [id],
        |row| {
            Ok(PropertyAddressParts {
                street: row.get(0)?,
                house_number: row.get(1)?,
                city: row.get(2)?,
                postal_code: row.get(3)?,
                country: row.get(4)?,
                needs_review: row.get(5)?,
                preserved_lines,
            })
        },
    )
    .unwrap()
}

fn assert_converted(conn: &Connection) {
    assert_eq!(
        stored_address(conn, 1),
        needs_review("7 Invented Lane", &["Flat 3", "Invented Town 0000"])
    );
    assert_eq!(stored_address(conn, 2), needs_review("", &[]));

    let old_table_left: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'properties_address_line')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!old_table_left);

    let restored = SqlitePropertyRepository::new(conn).all().unwrap();
    assert_eq!(restored.len(), 2);
    let first = restored[0].address();
    assert_eq!(first.street(), "7 Invented Lane");
    assert!(first.needs_review());
    assert_eq!(first.preserved_lines(), ["Flat 3", "Invented Town 0000"]);
    assert_eq!(restored[1].address().street(), "");
}

fn times_recorded(conn: &Connection, version: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
        [version],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn inv_s17_address_migration_moves_line_one_to_street_and_runs_once() {
    let profile = TempDir::new().unwrap();
    let vault = old_schema_vault(&profile);
    seed_old_shape(vault.connection());

    let vault = unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap();
    assert_converted(vault.connection());
    let before = SqlitePropertyRepository::new(vault.connection())
        .all()
        .unwrap();

    let vault = unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();
    assert_converted(conn);
    assert_eq!(SqlitePropertyRepository::new(conn).all().unwrap(), before);
    assert_eq!(
        stored_address(conn, 1),
        needs_review("7 Invented Lane", &["Flat 3", "Invented Town 0000"])
    );
    assert_eq!(times_recorded(conn, 6), 1);
    assert!(SqlitePropertyRepository::new(conn)
        .get(PropertyId::from_raw(2))
        .unwrap()
        .is_some());
}

#[test]
fn inv_s17_an_imported_older_export_is_migrated_on_unlock() {
    let source_profile = TempDir::new().unwrap();
    let source = old_schema_vault(&source_profile);
    seed_old_shape(source.connection());
    let out = TempDir::new().unwrap();
    let file = out.path().join("rentbook.export");
    let outcome = source.export_to(&file, CREATED_AT, &[]).unwrap();
    assert!(outcome.left_out.is_empty());

    let target = TempDir::new().unwrap();
    import_with_password_with(target.path(), &file, PASSWORD, migrations()).unwrap();
    let imported = unlock_with_password_with(target.path(), PASSWORD, migrations()).unwrap();

    assert_converted(imported.connection());
    assert_eq!(times_recorded(imported.connection(), 6), 1);
}
