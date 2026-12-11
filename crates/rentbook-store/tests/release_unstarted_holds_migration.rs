use rentbook_core::billing::application::LeaseTrackingRepository;
use rentbook_core::shared::Currency;
use rentbook_store::{migrations, SqliteLeaseTrackingRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const THROUGH_DOCUMENTS: usize = 7;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn vault_before_release(profile: &TempDir) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, &migrations()[..THROUGH_DOCUMENTS]).unwrap()
}

fn insert_held_lease(conn: &Connection, id: i64, term_start: &str) {
    conn.execute(
        "INSERT INTO leasing_lease \
         (id, unit_id, term_start, term_end, due_day, deposit_minor, deposit_currency, status) \
         VALUES (?1, ?1, ?2, '2999-12-31', 1, 0, 'ILS', 'SIGNED')",
        params![id, term_start],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO billing_lease_tracking (lease_id, state) VALUES (?1, 'HELD')",
        [id],
    )
    .unwrap();
}

fn held(conn: &Connection) -> Vec<u64> {
    SqliteLeaseTrackingRepository::new(conn, ils())
        .held_lease_ids()
        .unwrap()
        .into_iter()
        .map(|id| id.raw())
        .collect()
}

#[test]
fn holds_on_leases_that_have_not_started_are_released_and_started_ones_stay() {
    let profile = TempDir::new().unwrap();
    let vault = vault_before_release(&profile);
    {
        let conn = vault.connection();
        insert_held_lease(conn, 1, "2000-01-01");
        insert_held_lease(conn, 2, "2998-06-01");
        insert_held_lease(conn, 3, "2998-06-01");
        conn.execute(
            "INSERT INTO billing_ledger (lease_id, currency) VALUES (3, 'ILS')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO billing_entry (lease_id, entry_id, type, amount_minor, currency, date) \
             VALUES (3, 1, 'PAYMENT', -100, 'ILS', '2026-01-01')",
            [],
        )
        .unwrap();
        assert_eq!(held(conn), [1, 2, 3]);
    }

    let vault = unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap();

    assert_eq!(held(vault.connection()), [1, 3]);
}
