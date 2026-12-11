use rentbook_core::billing::application::{LeaseTrackingRepository, LeaseTrackingRepositoryError};
use rentbook_core::billing::domain::LeaseTracking;
use rentbook_core::shared::{Currency, LeaseId, Money};
use rentbook_store::{migrations, SqliteLeaseTrackingRepository};
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params, UnlockedVault};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn open_vault() -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations()).unwrap();
    (dir, vault)
}

fn repo(conn: &Connection) -> SqliteLeaseTrackingRepository<'_> {
    SqliteLeaseTrackingRepository::new(conn, ils())
}

fn pending(minor: i64) -> LeaseTracking {
    LeaseTracking::Pending {
        tracking_start: date!(2026 - 04 - 01),
        opening_balance: Money::new(minor, ils(), ils()).unwrap(),
    }
}

type RawRow = (String, Option<String>, Option<i64>, Option<String>);

fn raw_row(conn: &Connection, lease_id: i64) -> RawRow {
    conn.query_row(
        "SELECT state, tracking_start, opening_minor, opening_currency \
         FROM billing_lease_tracking WHERE lease_id = ?1",
        [lease_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .unwrap()
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

#[test]
fn pending_with_a_debt_a_credit_or_zero_reads_back_equal() {
    let (_dir, vault) = open_vault();
    let mut repo = repo(vault.connection());

    for (raw, minor) in [(1, 120_000), (2, -50_000), (3, 0)] {
        repo.put(LeaseId::from_raw(raw), pending(minor)).unwrap();
        assert_eq!(repo.get(LeaseId::from_raw(raw)), Ok(Some(pending(minor))));
    }
    assert_eq!(repo.held_lease_ids(), Ok(vec![]));
}

#[test]
fn pending_is_stored_as_iso_date_and_integer_minor_plus_currency_text() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    repo(conn).put(LeaseId::from_raw(1), pending(0)).unwrap();
    repo(conn)
        .put(LeaseId::from_raw(2), LeaseTracking::Held)
        .unwrap();

    assert_eq!(
        raw_row(conn, 1),
        (
            "PENDING".into(),
            Some("2026-04-01".into()),
            Some(0),
            Some("ILS".into())
        )
    );
    assert_eq!(raw_row(conn, 2), ("HELD".into(), None, None, None));
    let types: (String, String) = conn
        .query_row(
            "SELECT typeof(tracking_start), typeof(opening_minor) \
             FROM billing_lease_tracking WHERE lease_id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(types, ("text".into(), "integer".into()));
}

#[test]
fn an_unknown_or_incomplete_stored_state_is_a_storage_error() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    conn.execute_batch(
        "PRAGMA ignore_check_constraints = ON; \
         INSERT INTO billing_lease_tracking (lease_id, state) VALUES (1, 'Pending'); \
         INSERT INTO billing_lease_tracking (lease_id, state) VALUES (2, 'PENDING'); \
         PRAGMA ignore_check_constraints = OFF;",
    )
    .unwrap();

    for raw in [1, 2] {
        assert!(matches!(
            repo(conn).get(LeaseId::from_raw(raw)),
            Err(LeaseTrackingRepositoryError::Storage(_))
        ));
    }
    assert!(matches!(
        repo(conn).pending_opening_balances(),
        Err(LeaseTrackingRepositoryError::Storage(_))
    ));
}

#[test]
fn the_state_check_refuses_text_the_reader_would_not_know() {
    let (_dir, vault) = open_vault();
    let refused = vault.connection().execute(
        "INSERT INTO billing_lease_tracking (lease_id, state) VALUES (1, 'pending')",
        [],
    );
    assert!(refused.is_err());
}

#[test]
fn put_replaces_a_held_record_and_remove_leaves_ledger_rows_alone() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    conn.execute_batch(
        "INSERT INTO billing_ledger (lease_id, currency) VALUES (1, 'ILS'); \
         INSERT INTO billing_entry (lease_id, entry_id, type, amount_minor, currency, date) \
         VALUES (1, 1, 'OPENING_BALANCE', 120000, 'ILS', '2026-04-01');",
    )
    .unwrap();
    let mut repo = repo(conn);
    repo.put(LeaseId::from_raw(1), LeaseTracking::Held).unwrap();
    let entries_before = count(conn, "billing_entry");

    repo.put(LeaseId::from_raw(1), pending(120_000)).unwrap();
    assert_eq!(repo.get(LeaseId::from_raw(1)), Ok(Some(pending(120_000))));
    assert_eq!(count(conn, "billing_lease_tracking"), 1);

    repo.remove(LeaseId::from_raw(1)).unwrap();
    assert_eq!(repo.get(LeaseId::from_raw(1)), Ok(None));
    assert_eq!(count(conn, "billing_entry"), entries_before);
    assert_eq!(count(conn, "billing_ledger"), 1);
}
