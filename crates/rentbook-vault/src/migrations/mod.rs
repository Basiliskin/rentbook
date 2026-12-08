use std::collections::BTreeSet;

use rusqlite::{params, Connection};

use crate::error::VaultError;

/// A numbered SQL script recorded in `schema_migrations` once applied.
///
/// The vault treats the SQL as opaque, so other crates can supply their own migrations.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    version: i64,
    sql: &'static str,
}

impl Migration {
    pub const fn new(version: i64, sql: &'static str) -> Self {
        Self { version, sql }
    }
}

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    sql: include_str!("0001_init.sql"),
}];

/// The highest schema version this build knows how to create.
pub const LATEST_SCHEMA_VERSION: i64 = 1;

/// Brings the database up to [`LATEST_SCHEMA_VERSION`] with the vault's own migrations only.
///
/// Fails with [`VaultError::SchemaTooNew`] on a database that already has caller-supplied
/// migrations applied; use [`run_migrations_with`] for those.
pub fn run_migrations(conn: &mut Connection) -> Result<(), VaultError> {
    run_migrations_with(conn, &[])
}

/// Applies the vault's migrations, then `extra`; the only way the schema changes.
///
/// `extra` must be strictly increasing and every version must be above
/// [`LATEST_SCHEMA_VERSION`]; otherwise [`VaultError::InvalidMigrationList`] is returned before
/// anything is applied. Each pending migration runs in its own transaction together with its
/// `schema_migrations` row, so a failed migration leaves neither its tables nor its version
/// behind. A database whose highest applied version is above the last one in the combined list
/// is refused with [`VaultError::SchemaTooNew`].
pub fn run_migrations_with(conn: &mut Connection, extra: &[Migration]) -> Result<(), VaultError> {
    validate_extra(extra)?;
    let combined: Vec<Migration> = MIGRATIONS.iter().chain(extra).copied().collect();
    apply(conn, &combined)
}

pub(crate) fn validate_extra(extra: &[Migration]) -> Result<(), VaultError> {
    let mut previous = LATEST_SCHEMA_VERSION;
    for migration in extra {
        if migration.version <= previous {
            return Err(VaultError::InvalidMigrationList {
                version: migration.version,
            });
        }
        previous = migration.version;
    }
    Ok(())
}

fn apply(conn: &mut Connection, migrations: &[Migration]) -> Result<(), VaultError> {
    let supported = migrations.last().map_or(0, |m| m.version);
    let applied = applied_versions(conn)?;
    if let Some(&found) = applied.last() {
        if found > supported {
            return Err(VaultError::SchemaTooNew { found, supported });
        }
    }

    for migration in migrations.iter().filter(|m| !applied.contains(&m.version)) {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) \
             VALUES (?1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![migration.version],
        )?;
        tx.commit()?;
    }
    Ok(())
}

/// The highest schema version a database may carry when opened with `extra`, which must already
/// have passed [`validate_extra`].
pub(crate) fn supported_version(extra: &[Migration]) -> i64 {
    extra.last().map_or(LATEST_SCHEMA_VERSION, |m| m.version)
}

/// The highest version recorded in `schema_migrations`, counting caller-supplied migrations.
pub(crate) fn max_applied_version(conn: &Connection) -> Result<i64, VaultError> {
    Ok(applied_versions(conn)?.last().copied().unwrap_or(0))
}

fn applied_versions(conn: &Connection) -> Result<BTreeSet<i64>, VaultError> {
    let tracked: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master \
         WHERE type = 'table' AND name = 'schema_migrations')",
        [],
        |row| row.get(0),
    )?;
    if !tracked {
        return Ok(BTreeSet::new());
    }
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations")?;
    let versions = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(versions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn latest_schema_version_matches_the_embedded_list() {
        assert_eq!(MIGRATIONS.last().unwrap().version, LATEST_SCHEMA_VERSION);
        assert!(MIGRATIONS.windows(2).all(|w| w[0].version < w[1].version));
    }

    #[test]
    fn supported_version_is_the_last_caller_migration_or_the_vault_latest() {
        assert_eq!(supported_version(&[]), LATEST_SCHEMA_VERSION);
        let extra = [
            Migration::new(2, "CREATE TABLE invented_a (id INTEGER);"),
            Migration::new(5, "CREATE TABLE invented_b (id INTEGER);"),
        ];
        assert_eq!(supported_version(&extra), 5);
    }

    #[test]
    fn inv_s5_failing_migration_rolls_back_and_is_not_recorded() {
        let mut conn = Connection::open_in_memory().unwrap();
        let failing = [
            Migration {
                version: 1,
                sql: include_str!("0001_init.sql"),
            },
            Migration {
                version: 2,
                sql: "CREATE TABLE half_done (id INTEGER); INSERT INTO missing_table VALUES (1);",
            },
        ];

        assert!(apply(&mut conn, &failing).is_err());

        assert_eq!(table_names(&conn), ["schema_migrations", "settings"]);
        let versions: Vec<i64> = conn
            .prepare("SELECT version FROM schema_migrations")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(versions, [1]);
    }
}
