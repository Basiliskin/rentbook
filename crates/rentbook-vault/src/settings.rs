//! Installation-wide settings. The currency is written once at setup and has no update path.

use rentbook_core::shared::Currency;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::VaultError;

const INSTALLATION_CURRENCY: &str = "installation_currency";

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
}
