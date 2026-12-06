use std::fs;
use std::path::{Path, PathBuf};

use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup_with, run_migrations_with, unlock_with_password,
    unlock_with_password_with, unlock_with_recovery_words, unlock_with_recovery_words_with,
    Argon2Params, Migration,
};
use rentbook_vault::{open_database, run_migrations, MasterKey, VaultError, LATEST_SCHEMA_VERSION};
use rusqlite::Connection;
use tempfile::TempDir;

const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

fn db_path(dir: &TempDir) -> PathBuf {
    dir.path().join("rentbook.db")
}

fn migrated_database(path: &Path, mk: &MasterKey) {
    let mut conn = open_database(path, &mk.db_key()).unwrap();
    run_migrations(&mut conn).unwrap();
}

fn query_strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = conn.prepare(sql).unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn user_tables(conn: &Connection) -> Vec<String> {
    query_strings(
        conn,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
}

fn recorded_versions(conn: &Connection) -> Vec<i64> {
    let mut stmt = conn
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn inv_s4_database_file_has_no_plain_sqlite_header() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    migrated_database(&path, &MasterKey::generate());

    let bytes = fs::read(&path).unwrap();
    assert!(bytes.len() >= SQLITE_HEADER.len());
    assert_ne!(&bytes[..SQLITE_HEADER.len()], SQLITE_HEADER);
}

#[test]
fn inv_s4_reopens_with_the_same_key() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    let mk = MasterKey::generate();
    migrated_database(&path, &mk);

    let conn = open_database(&path, &mk.db_key()).unwrap();
    assert_eq!(user_tables(&conn), ["schema_migrations", "settings"]);
}

#[test]
fn inv_s4_different_key_is_rejected_at_open() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    migrated_database(&path, &MasterKey::generate());

    let result = open_database(&path, &MasterKey::generate().db_key());
    assert!(matches!(result, Err(VaultError::WrongDatabaseKey)));
}

#[test]
fn inv_s4_opening_without_a_key_cannot_read() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    migrated_database(&path, &MasterKey::generate());

    let conn = Connection::open(&path).unwrap();
    let read = conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    });
    assert!(read.is_err());
}

#[test]
fn inv_s5_running_migrations_twice_records_each_version_once() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    let mk = MasterKey::generate();
    let mut conn = open_database(&path, &mk.db_key()).unwrap();

    run_migrations(&mut conn).unwrap();
    run_migrations(&mut conn).unwrap();

    let expected: Vec<i64> = (1..=LATEST_SCHEMA_VERSION).collect();
    assert_eq!(recorded_versions(&conn), expected);
    let unstamped: i64 = conn
        .query_row(
            "SELECT count(*) FROM schema_migrations WHERE applied_at IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unstamped, 0);
}

#[test]
fn inv_s5_newer_schema_is_rejected_and_left_unchanged() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    let mk = MasterKey::generate();
    let mut conn = open_database(&path, &mk.db_key()).unwrap();
    run_migrations(&mut conn).unwrap();
    let future = LATEST_SCHEMA_VERSION + 1;
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, 'invented')",
        [future],
    )
    .unwrap();
    let tables_before = user_tables(&conn);

    let result = run_migrations(&mut conn);

    assert!(matches!(
        result,
        Err(VaultError::SchemaTooNew { found, supported })
            if found == future && supported == LATEST_SCHEMA_VERSION
    ));
    assert_eq!(user_tables(&conn), tables_before);
    let mut expected: Vec<i64> = (1..=LATEST_SCHEMA_VERSION).collect();
    expected.push(future);
    assert_eq!(recorded_versions(&conn), expected);
}

#[test]
fn inv_s5_wrongly_keyed_connection_is_not_migrated() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    migrated_database(&path, &MasterKey::generate());

    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\"", "ab".repeat(32)))
        .unwrap();

    assert!(run_migrations(&mut conn).is_err());
}

#[test]
fn migration_one_creates_only_schema_migrations_and_settings() {
    let dir = TempDir::new().unwrap();
    let path = db_path(&dir);
    let mk = MasterKey::generate();
    migrated_database(&path, &mk);

    let conn = open_database(&path, &mk.db_key()).unwrap();
    assert_eq!(user_tables(&conn), ["schema_migrations", "settings"]);
    let null_value = conn.execute(
        "INSERT INTO settings (key, value) VALUES ('currency', NULL)",
        [],
    );
    assert!(null_value.is_err());
}

const PASSWORD: &str = "invented-password-for-tests";
const DUMMY_VERSION: i64 = LATEST_SCHEMA_VERSION + 1;
const DUMMY_EXTRA: &[Migration] = &[Migration::new(
    DUMMY_VERSION,
    "CREATE TABLE dummy_extra (id INTEGER PRIMARY KEY);",
)];

fn has_table(conn: &Connection, name: &str) -> bool {
    user_tables(conn).iter().any(|t| t == name)
}

#[test]
fn inv_s5_extra_migrations_run_once() {
    let mut conn = Connection::open_in_memory().unwrap();

    run_migrations_with(&mut conn, DUMMY_EXTRA).unwrap();
    run_migrations_with(&mut conn, DUMMY_EXTRA).unwrap();

    assert_eq!(recorded_versions(&conn), [1, 2]);
    assert_eq!(
        user_tables(&conn)
            .iter()
            .filter(|t| *t == "dummy_extra")
            .count(),
        1
    );
}

#[test]
fn inv_s5_failing_extra_migration_rolls_back_and_is_not_recorded() {
    let mut conn = Connection::open_in_memory().unwrap();
    let failing = [Migration::new(
        DUMMY_VERSION,
        "CREATE TABLE dummy_extra (id INTEGER); INSERT INTO missing_table VALUES (1);",
    )];

    assert!(run_migrations_with(&mut conn, &failing).is_err());

    assert!(!has_table(&conn, "dummy_extra"));
    assert_eq!(recorded_versions(&conn), [1]);
}

#[test]
fn inv_s5_newer_than_combined_list_is_rejected() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations_with(&mut conn, DUMMY_EXTRA).unwrap();
    let future = DUMMY_VERSION + 1;
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, 'invented')",
        [future],
    )
    .unwrap();

    let result = run_migrations_with(&mut conn, DUMMY_EXTRA);

    assert!(matches!(
        result,
        Err(VaultError::SchemaTooNew { found, supported })
            if found == future && supported == DUMMY_VERSION
    ));
}

fn assert_extra_list_refused_untouched(extra: &[Migration], bad_version: i64) {
    let mut conn = Connection::open_in_memory().unwrap();

    let result = run_migrations_with(&mut conn, extra);

    assert!(matches!(
        result,
        Err(VaultError::InvalidMigrationList { version }) if version == bad_version
    ));
    assert!(user_tables(&conn).is_empty());
}

#[test]
fn unsorted_extra_list_is_refused_before_anything_runs() {
    assert_extra_list_refused_untouched(
        &[
            Migration::new(3, "CREATE TABLE a (id INTEGER);"),
            Migration::new(2, "CREATE TABLE b (id INTEGER);"),
        ],
        2,
    );
}

#[test]
fn duplicate_extra_versions_are_refused_before_anything_runs() {
    assert_extra_list_refused_untouched(
        &[
            Migration::new(2, "CREATE TABLE a (id INTEGER);"),
            Migration::new(2, "CREATE TABLE b (id INTEGER);"),
        ],
        2,
    );
}

#[test]
fn extra_version_not_above_the_vault_list_is_refused_before_anything_runs() {
    for version in [LATEST_SCHEMA_VERSION, 0, -1] {
        assert_extra_list_refused_untouched(
            &[Migration::new(version, "CREATE TABLE a (id INTEGER);")],
            version,
        );
    }
}

fn set_up_with_extra(dir: &Path) -> String {
    let currency = Currency::new("ILS").unwrap();
    let pending = begin_setup(dir, currency, PASSWORD, Argon2Params::insecure_for_tests()).unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, DUMMY_EXTRA).unwrap();
    assert!(has_table(vault.connection(), "dummy_extra"));
    vault.lock();
    words
}

#[test]
fn vault_set_up_with_extra_list_unlocks_by_password_only_with_the_list() {
    let dir = TempDir::new().unwrap();
    set_up_with_extra(dir.path());

    let vault = unlock_with_password_with(dir.path(), PASSWORD, DUMMY_EXTRA).unwrap();
    assert!(has_table(vault.connection(), "dummy_extra"));
    assert_eq!(recorded_versions(vault.connection()), [1, 2]);
    vault.lock();

    assert!(matches!(
        unlock_with_password(dir.path(), PASSWORD),
        Err(VaultError::SchemaTooNew {
            found: 2,
            supported: 1
        })
    ));
}

#[test]
fn vault_set_up_with_extra_list_unlocks_by_recovery_words_only_with_the_list() {
    let dir = TempDir::new().unwrap();
    let words = set_up_with_extra(dir.path());

    let vault = unlock_with_recovery_words_with(dir.path(), &words, DUMMY_EXTRA).unwrap();
    assert!(has_table(vault.connection(), "dummy_extra"));
    assert_eq!(recorded_versions(vault.connection()), [1, 2]);
    vault.lock();

    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &words),
        Err(VaultError::SchemaTooNew {
            found: 2,
            supported: 1
        })
    ));
}
