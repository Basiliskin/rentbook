use std::fs;
use std::path::{Path, PathBuf};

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
