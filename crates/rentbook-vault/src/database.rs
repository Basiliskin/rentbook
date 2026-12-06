use std::path::Path;

use rusqlite::{Connection, ErrorCode};
use zeroize::Zeroizing;

use crate::error::VaultError;
use crate::keys::{DbKey, KEY_LEN};

const PRAGMA_PREFIX: &str = "PRAGMA key = \"x'";
const PRAGMA_SUFFIX: &str = "'\"";
const PRAGMA_LEN: usize = PRAGMA_PREFIX.len() + 2 * KEY_LEN + PRAGMA_SUFFIX.len();
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Opens (or creates) the SQLCipher database at `path` with the raw `db` subkey.
///
/// The `x'…'` form hands SQLCipher the key itself, so its own passphrase KDF never runs.
/// SQLCipher checks a key only on first read, so the key is confirmed here with a read of
/// `sqlite_master` and a wrong key fails at open, not later.
pub fn open_database(path: &Path, key: &DbKey) -> Result<Connection, VaultError> {
    let conn = Connection::open(path)?;
    conn.execute_batch(&key_pragma(key))?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })
    .map_err(|err| match err.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => VaultError::WrongDatabaseKey,
        _ => VaultError::Sqlite(err),
    })?;
    Ok(conn)
}

fn key_pragma(key: &DbKey) -> Zeroizing<String> {
    // Sized up front: a reallocation would leave an unwiped copy of the key behind.
    let mut pragma = Zeroizing::new(String::with_capacity(PRAGMA_LEN));
    pragma.push_str(PRAGMA_PREFIX);
    for byte in key.as_bytes() {
        pragma.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        pragma.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    pragma.push_str(PRAGMA_SUFFIX);
    pragma
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::MasterKey;

    #[test]
    fn inv_s4_key_pragma_is_raw_hex_and_never_reallocates() {
        let key = MasterKey::generate().db_key();
        let pragma = key_pragma(&key);

        let hex: String = key.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(*pragma, format!("PRAGMA key = \"x'{hex}'\""));
        assert_eq!(pragma.len(), PRAGMA_LEN);
        assert_eq!(pragma.capacity(), PRAGMA_LEN);
    }
}
