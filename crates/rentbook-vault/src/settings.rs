//! Installation-wide settings. The currency and the installation id are written once and have no
//! update path.

use rand_core::{OsRng, RngCore};
use rentbook_core::shared::Currency;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::VaultError;

const INSTALLATION_CURRENCY: &str = "installation_currency";
const INSTALLATION_ID_KEY: &str = "installation_id";
const INSTALLATION_ID_BYTES: usize = 16;

/// Plain `INSERT`: a second call fails on the primary key instead of replacing the currency.
pub(crate) fn write_installation_currency(
    conn: &Connection,
    currency: Currency,
) -> Result<(), VaultError> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)",
        params![INSTALLATION_CURRENCY, currency.as_str()],
    )?;
    Ok(())
}

pub(crate) fn read_installation_currency(conn: &Connection) -> Result<Currency, VaultError> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![INSTALLATION_CURRENCY],
            |row| row.get(0),
        )
        .optional()?;
    stored
        .and_then(|code| Currency::new(&code).ok())
        .ok_or(VaultError::CorruptSettings)
}

/// Adds an id to a profile that has none; an existing id is never replaced.
pub(crate) fn ensure_installation_id(conn: &Connection) -> Result<(), VaultError> {
    conn.execute(
        "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
        params![INSTALLATION_ID_KEY, new_installation_id()],
    )?;
    Ok(())
}

pub(crate) fn read_installation_id(conn: &Connection) -> Result<String, VaultError> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![INSTALLATION_ID_KEY],
            |row| row.get(0),
        )
        .optional()?;
    stored
        .filter(|id| is_well_formed_installation_id(id))
        .ok_or(VaultError::CorruptSettings)
}

fn new_installation_id() -> String {
    let mut bytes = [0u8; INSTALLATION_ID_BYTES];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_well_formed_installation_id(id: &str) -> bool {
    id.len() == INSTALLATION_ID_BYTES * 2
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrations::run_migrations;

    fn migrated() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn).unwrap();
        conn
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    #[test]
    fn inv_s8_currency_is_stored_as_its_code_text() {
        let conn = migrated();
        write_installation_currency(&conn, ils()).unwrap();
        let stored: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'installation_currency'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "ILS");
        assert_eq!(read_installation_currency(&conn).unwrap(), ils());
    }

    #[test]
    fn inv_s8_second_write_fails_and_keeps_the_first_currency() {
        let conn = migrated();
        write_installation_currency(&conn, ils()).unwrap();
        let usd = Currency::new("USD").unwrap();
        assert!(matches!(
            write_installation_currency(&conn, usd),
            Err(VaultError::Sqlite(_))
        ));
        assert_eq!(read_installation_currency(&conn).unwrap(), ils());
    }

    #[test]
    fn inv_s8_missing_currency_reads_as_corrupt_settings() {
        let conn = migrated();
        assert!(matches!(
            read_installation_currency(&conn),
            Err(VaultError::CorruptSettings)
        ));
    }

    fn with_installation_id(value: &str) -> Connection {
        let conn = migrated();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('installation_id', ?1)",
            params![value],
        )
        .unwrap();
        conn
    }

    #[test]
    fn inv_s11_generated_id_reads_back() {
        let conn = migrated();
        ensure_installation_id(&conn).unwrap();
        let id = read_installation_id(&conn).unwrap();
        assert_eq!(id.len(), 32);
    }

    #[test]
    fn inv_s11_ensure_keeps_an_existing_id() {
        let conn = migrated();
        ensure_installation_id(&conn).unwrap();
        let first = read_installation_id(&conn).unwrap();
        ensure_installation_id(&conn).unwrap();
        assert_eq!(read_installation_id(&conn).unwrap(), first);
    }

    #[test]
    fn inv_s11_missing_installation_id_reads_as_corrupt_settings() {
        let conn = migrated();
        assert!(matches!(
            read_installation_id(&conn),
            Err(VaultError::CorruptSettings)
        ));
    }

    #[test]
    fn inv_s11_malformed_installation_id_reads_as_corrupt_settings() {
        let malformed = [
            "0".repeat(31),
            "0".repeat(33),
            "ABCDEF0123456789ABCDEF0123456789".to_owned(),
            format!("g{}", "0".repeat(31)),
            String::new(),
        ];
        for value in malformed {
            let conn = with_installation_id(&value);
            assert!(
                matches!(
                    read_installation_id(&conn),
                    Err(VaultError::CorruptSettings)
                ),
                "accepted {value:?}"
            );
        }
    }

    #[test]
    fn inv_s11_well_formed_installation_id_is_accepted() {
        let id = "0123456789abcdef0123456789abcdef";
        let conn = with_installation_id(id);
        assert_eq!(read_installation_id(&conn).unwrap(), id);
    }
}
