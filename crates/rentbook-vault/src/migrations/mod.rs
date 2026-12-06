use std::collections::BTreeSet;

use rusqlite::{params, Connection};

use crate::error::VaultError;

struct Migration {
    version: i64,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    sql: include_str!("0001_init.sql"),
}];

/// The highest schema version this build knows how to create.
pub const LATEST_SCHEMA_VERSION: i64 = 1;

/// Brings the database up to [`LATEST_SCHEMA_VERSION`]; the only way the schema changes.
///
/// Each pending migration runs in its own transaction together with its `schema_migrations`
/// row, so a failed migration leaves neither its tables nor its version behind.
pub fn run_migrations(conn: &mut Connection) -> Result<(), VaultError> {
    apply(conn, MIGRATIONS)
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
