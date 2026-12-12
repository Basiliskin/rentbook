use rentbook_core::billing::application::LeaseTrackingRepository;
use rentbook_core::billing::domain::LeaseTracking;
use rentbook_core::shared::{Currency, LeaseId, Money};
use rentbook_store::{migrations, SqliteLeaseTrackingRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password_with, unlock_with_password_with,
    Argon2Params, UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const BEFORE_TRACKING_MIGRATION: usize = 5;
const TRACKING_VERSION: i64 = 7;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn old_schema_vault(profile: &TempDir) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, &migrations()[..BEFORE_TRACKING_MIGRATION]).unwrap()
}

fn insert_lease(conn: &Connection, id: i64, unit_id: i64, status: &str) {
    conn.execute(
        "INSERT INTO leasing_lease \
         (id, unit_id, term_start, term_end, due_day, deposit_minor, deposit_currency, status) \
         VALUES (?1, ?2, '2026-03-01', '2027-02-28', 1, 900000, 'ILS', ?3)",
        params![id, unit_id, status],
    )
    .unwrap();
}

fn seed_old_shape(conn: &Connection) {
    insert_lease(conn, 1, 10, "ACTIVE");
    insert_lease(conn, 2, 20, "SIGNED");
}

fn tracking(conn: &Connection) -> SqliteLeaseTrackingRepository<'_> {
    SqliteLeaseTrackingRepository::new(conn, ils())
}

fn held(conn: &Connection) -> Vec<u64> {
    tracking(conn)
        .held_lease_ids()
        .unwrap()
        .into_iter()
        .map(|id| id.raw())
        .collect()
}

fn times_recorded(conn: &Connection, version: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
        [version],
        |row| row.get(0),
    )
    .unwrap()
}

fn relock(vault: UnlockedVault) -> UnlockedVault {
    unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap()
}

#[test]
fn leases_of_an_old_vault_come_back_held_and_only_once() {
    let profile = TempDir::new().unwrap();
    let vault = old_schema_vault(&profile);
    seed_old_shape(vault.connection());

    let mut vault = relock(vault);
    assert_eq!(held(vault.connection()), [1, 2]);
    assert_eq!(times_recorded(vault.connection(), TRACKING_VERSION), 1);

    let started = LeaseTracking::Pending {
        tracking_start: date!(2026 - 04 - 01),
        opening_balance: Money::new(120_000, ils(), ils()).unwrap(),
    };
    {
        let conn = vault.connection_mut();
        let mut repo = tracking(conn);
        repo.put(LeaseId::from_raw(1), started).unwrap();
        repo.remove(LeaseId::from_raw(2)).unwrap();
        insert_lease(conn, 3, 30, "DRAFT");
    }

    let vault = relock(vault);
    let conn = vault.connection();
    assert_eq!(times_recorded(conn, TRACKING_VERSION), 1);
    assert_eq!(held(conn), Vec::<u64>::new());
    let repo = tracking(conn);
    assert_eq!(repo.get(LeaseId::from_raw(1)), Ok(Some(started)));
    assert_eq!(repo.get(LeaseId::from_raw(2)), Ok(None));
    assert_eq!(repo.get(LeaseId::from_raw(3)), Ok(None));
}

#[test]
fn leases_of_an_imported_older_export_come_back_held() {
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

    assert_eq!(held(imported.connection()), [1, 2]);
    assert_eq!(times_recorded(imported.connection(), TRACKING_VERSION), 1);
}
