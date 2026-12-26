use std::collections::HashSet;

use rentbook_core::billing::application::{LeaseLedgerRepository, LedgerRepositoryError};
use rentbook_core::billing::domain::{AllocationKind, EntryKind, LeaseLedger, PostOutcome};
use rentbook_core::shared::{Currency, LeaseId, LedgerEntryId, Money, RentPeriod};
use rentbook_store::{migrations, SqliteLeaseLedgerRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use rusqlite::{Connection, ErrorCode};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "correct horse battery staple";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn date(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
}

fn period(text: &str) -> RentPeriod {
    RentPeriod::parse(text).unwrap()
}

fn open_vault_with(migrations: &[rentbook_vault::Migration]) -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations).unwrap();
    (dir, vault)
}

fn open_vault() -> (TempDir, UnlockedVault) {
    open_vault_with(migrations())
}

fn relock(vault: UnlockedVault) -> UnlockedVault {
    let locked = vault.lock();
    unlock_with_password_with(locked.dir(), PASSWORD, migrations()).unwrap()
}

fn repo(conn: &Connection) -> SqliteLeaseLedgerRepository<'_> {
    SqliteLeaseLedgerRepository::new(conn, ils())
}

fn lease(id: u64) -> LeaseId {
    LeaseId::from_raw(id)
}

fn is_storage_fault<T: std::fmt::Debug>(result: Result<T, LedgerRepositoryError>) -> bool {
    matches!(result, Err(LedgerRepositoryError::Storage(_)))
}

fn posted(outcome: PostOutcome) -> LedgerEntryId {
    match outcome {
        PostOutcome::Posted(id) => id,
        PostOutcome::AlreadyPosted => panic!("rent already posted"),
    }
}

/// A ledger with every entry kind, a reversed payment whose allocations were released, and
/// both empty and missing notes and payers.
fn every_kind_ledger(id: u64) -> LeaseLedger {
    let mut ledger = LeaseLedger::new(lease(id), ils());
    ledger
        .post_opening_balance(date(2026, 1, 1), shekels(10_000), Some(String::new()))
        .unwrap();
    ledger
        .post_rent_charge(period("2026-01"), date(2026, 1, 5), shekels(450_000))
        .unwrap();
    let payment = ledger
        .record_payment(date(2026, 1, 6), shekels(300_000), Some(String::new()))
        .unwrap();
    ledger
        .add_adjustment(date(2026, 1, 10), shekels(-5_000), "rounding")
        .unwrap();
    ledger
        .post_rent_charge(period("2026-02"), date(2026, 2, 5), shekels(450_000))
        .unwrap();
    ledger.reverse(payment, date(2026, 2, 6), None).unwrap();
    ledger
        .record_payment(date(2026, 2, 7), shekels(200_000), None)
        .unwrap();
    ledger
        .post_deposit_transfer(shekels(100_000), date(2026, 2, 28))
        .unwrap();
    ledger
        .post_write_off(
            true,
            shekels(50_000),
            "tenant left the country",
            date(2026, 3, 1),
        )
        .unwrap();
    ledger
}

fn rent_ledger(id: u64, months: &[&str]) -> LeaseLedger {
    let mut ledger = LeaseLedger::new(lease(id), ils());
    for month in months {
        let period = period(month);
        posted(
            ledger
                .post_rent_charge(period, period.first_day(), shekels(450_000))
                .unwrap(),
        );
    }
    ledger
}

fn count(conn: &Connection, table: &str, lease_id: u64) -> i64 {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM {table} WHERE lease_id = ?1"),
        [i64::try_from(lease_id).unwrap()],
        |row| row.get(0),
    )
    .unwrap()
}

type StoredEntry = (i64, i64, String, i64, Option<String>, Option<String>);

fn stored_entries(conn: &Connection, lease_id: u64) -> Vec<StoredEntry> {
    conn.prepare(
        "SELECT rowid, entry_id, type, amount_minor, note, payer FROM billing_entry \
         WHERE lease_id = ?1 ORDER BY entry_id",
    )
    .unwrap()
    .query_map([i64::try_from(lease_id).unwrap()], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn schema_names(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM sqlite_master ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn schema_versions(conn: &Connection) -> Vec<i64> {
    conn.prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn assert_billing_schema(conn: &Connection) {
    let names = schema_names(conn);
    for expected in [
        "billing_ledger",
        "billing_entry",
        "billing_allocation",
        "one_rent_charge_per_period",
    ] {
        assert!(names.iter().any(|n| n == expected), "{expected} missing");
    }
    assert_eq!(
        schema_versions(conn),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]
    );
}

#[test]
fn migration_three_creates_the_billing_tables_and_the_backstop_index() {
    let (_dir, vault) = open_vault();
    assert_billing_schema(vault.connection());
}

#[test]
fn a_vault_at_version_two_is_upgraded_to_version_three_on_unlock() {
    let (_dir, vault) = open_vault_with(&migrations()[..1]);
    assert_eq!(schema_versions(vault.connection()), [1, 2]);
    assert!(!schema_names(vault.connection())
        .iter()
        .any(|n| n.starts_with("billing_")));

    let vault = relock(vault);

    assert_billing_schema(vault.connection());
}

#[test]
fn a_ledger_with_every_entry_kind_reads_back_equal() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let ledger = every_kind_ledger(1);
    let kinds: HashSet<EntryKind> = ledger.entries().iter().map(|e| e.kind()).collect();
    assert_eq!(kinds.len(), 7, "{kinds:?}");
    assert!(ledger
        .allocations()
        .iter()
        .any(|a| matches!(a.kind(), AllocationKind::Released { .. })));

    repo(conn).save(ledger.clone()).unwrap();

    assert_eq!(repo(conn).get(lease(1)), Ok(Some(ledger)));
}

#[test]
fn a_saved_ledger_survives_locking_and_unlocking_the_vault() {
    let (_dir, vault) = open_vault();
    let ledger = every_kind_ledger(1);
    repo(vault.connection()).save(ledger.clone()).unwrap();

    let vault = relock(vault);

    assert_eq!(repo(vault.connection()).get(lease(1)), Ok(Some(ledger)));
}

#[test]
fn empty_notes_and_payers_are_stored_as_empty_text_not_null() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let ledger = every_kind_ledger(1);
    repo(conn).save(ledger.clone()).unwrap();

    let rows = stored_entries(conn, 1);
    let note_of = |kind: &str| rows.iter().find(|r| r.2 == kind).unwrap().4.clone();
    assert_eq!(note_of("OPENING_BALANCE"), Some(String::new()));
    assert_eq!(note_of("ADJUSTMENT"), Some("rounding".to_owned()));
    assert_eq!(note_of("RENT_CHARGE"), None);
    assert_eq!(note_of("REVERSAL"), None);
    let payers: Vec<_> = rows
        .iter()
        .filter(|r| r.2 == "PAYMENT")
        .map(|r| r.5.clone())
        .collect();
    assert_eq!(payers, [Some(String::new()), None]);
    assert_eq!(repo(conn).get(lease(1)), Ok(Some(ledger)));
}

#[test]
fn a_ledger_saved_without_entries_reads_back_empty() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let ledger = LeaseLedger::new(lease(4), ils());

    repo(conn).save(ledger.clone()).unwrap();

    assert_eq!(repo(conn).get(lease(4)), Ok(Some(ledger)));
    assert_eq!(repo(conn).get(lease(5)), Ok(None));
}

#[test]
fn all_returns_every_ledger_ordered_by_lease_id() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    for id in [3, 1, 2] {
        repo.save(rent_ledger(id, &["2026-01"])).unwrap();
    }

    let ids: Vec<u64> = repo
        .all()
        .unwrap()
        .iter()
        .map(|l| l.lease_id().raw())
        .collect();

    assert_eq!(ids, [1, 2, 3]);
}

#[test]
fn saving_again_appends_only_the_new_rows() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    let mut ledger = rent_ledger(1, &["2026-01", "2026-02"]);
    repo.save(ledger.clone()).unwrap();
    let before = stored_entries(conn, 1);

    ledger
        .record_payment(date(2026, 2, 10), shekels(500_000), Some("Dana".into()))
        .unwrap();
    posted(
        ledger
            .post_rent_charge(period("2026-03"), date(2026, 3, 1), shekels(450_000))
            .unwrap(),
    );
    repo.save(ledger.clone()).unwrap();
    repo.save(ledger.clone()).unwrap();

    let after = stored_entries(conn, 1);
    assert_eq!(after.len(), 4);
    assert_eq!(after[..2], before[..]);
    assert_eq!(
        count(conn, "billing_allocation", 1),
        i64::try_from(ledger.allocations().len()).unwrap()
    );
    assert_eq!(repo.get(lease(1)), Ok(Some(ledger)));
}

#[test]
fn saving_a_ledger_shorter_than_the_stored_one_is_refused() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.save(rent_ledger(1, &["2026-01", "2026-02", "2026-03"]))
        .unwrap();
    let before = stored_entries(conn, 1);

    let result = repo.save(rent_ledger(1, &["2026-01", "2026-02"]));

    assert!(is_storage_fault(result));
    assert_eq!(stored_entries(conn, 1), before);
}

#[test]
fn saving_a_ledger_whose_stored_entry_differs_is_refused() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    let mut stored = rent_ledger(1, &["2026-01"]);
    stored
        .record_payment(date(2026, 1, 3), shekels(450_000), Some("Dana".into()))
        .unwrap();
    repo.save(stored).unwrap();
    let before = stored_entries(conn, 1);
    let allocations_before = count(conn, "billing_allocation", 1);

    let mut different = rent_ledger(1, &["2026-01"]);
    different
        .record_payment(date(2026, 1, 3), shekels(450_000), Some("Noa".into()))
        .unwrap();
    let result = repo.save(different);

    assert!(is_storage_fault(result));
    assert_eq!(stored_entries(conn, 1), before);
    assert_eq!(count(conn, "billing_allocation", 1), allocations_before);
}

#[test]
fn saving_a_ledger_whose_stored_amount_differs_is_refused() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.save(rent_ledger(1, &["2026-01"])).unwrap();
    let before = stored_entries(conn, 1);

    let mut different = LeaseLedger::new(lease(1), ils());
    different
        .post_rent_charge(period("2026-01"), date(2026, 1, 1), shekels(460_000))
        .unwrap();

    assert!(is_storage_fault(repo.save(different)));
    assert_eq!(stored_entries(conn, 1), before);
}

#[test]
fn saving_into_a_ledger_stored_in_another_currency_is_refused() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.save(rent_ledger(1, &["2026-01"])).unwrap();
    conn.execute("UPDATE billing_ledger SET currency = 'USD'", [])
        .unwrap();

    let result = repo.save(rent_ledger(1, &["2026-01", "2026-02"]));

    assert!(is_storage_fault(result));
    assert_eq!(count(conn, "billing_entry", 1), 1);
}

#[test]
fn a_ledger_in_a_currency_other_than_the_installation_is_refused_before_it_is_written() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let usd = Currency::new("USD").unwrap();

    let result = repo(conn).save(LeaseLedger::new(lease(1), usd));

    assert!(is_storage_fault(result));
    assert_eq!(repo(conn).get(lease(1)), Ok(None));
}

#[test]
fn a_second_rent_charge_for_a_period_is_refused_by_the_backstop_index() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    repo(conn).save(rent_ledger(1, &["2026-01"])).unwrap();

    let raw = conn.execute(
        "INSERT INTO billing_entry (lease_id, entry_id, type, amount_minor, currency, period, date) \
         VALUES (1, 2, 'RENT_CHARGE', 450000, 'ILS', '2026-01', '2026-01-02')",
        [],
    );

    match raw {
        Err(rusqlite::Error::SqliteFailure(error, Some(message))) => {
            assert_eq!(error.code, ErrorCode::ConstraintViolation);
            assert!(message.contains("billing_entry.period"), "{message}");
        }
        other => panic!("duplicate rent charge accepted: {other:?}"),
    }
}

#[test]
fn a_save_that_hits_the_backstop_index_is_a_storage_fault_and_leaves_nothing_behind() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    conn.execute_batch(
        "PRAGMA foreign_keys = OFF; \
         INSERT INTO billing_entry (lease_id, entry_id, type, amount_minor, currency, period, date) \
         VALUES (1, 9, 'RENT_CHARGE', 450000, 'ILS', '2026-01', '2026-01-01'); \
         PRAGMA foreign_keys = ON;",
    )
    .unwrap();

    let result = repo(conn).save(rent_ledger(1, &["2026-01"]));

    assert!(is_storage_fault(result));
    assert!(conn.is_autocommit(), "savepoint left open");
    assert_eq!(count(conn, "billing_ledger", 1), 0);
    assert_eq!(count(conn, "billing_entry", 1), 1);
}

#[test]
fn corrupt_stored_rows_are_storage_faults() {
    let corruptions = [
        "UPDATE billing_entry SET type = 'REFUND' WHERE entry_id = 2",
        "UPDATE billing_entry SET date = '2026-13-40' WHERE entry_id = 2",
        "UPDATE billing_entry SET currency = 'USD' WHERE entry_id = 2",
        "UPDATE billing_entry SET period = '2026-1' WHERE type = 'RENT_CHARGE' AND entry_id = 2",
        "UPDATE billing_entry SET entry_id = -2 WHERE entry_id = 2",
        "UPDATE billing_allocation SET amount_minor = amount_minor + 1 WHERE position = 0",
        "UPDATE billing_allocation SET kind = 'MOVED' WHERE position = 0",
        "UPDATE billing_allocation SET currency = 'USD' WHERE position = 0",
        "UPDATE billing_allocation SET released_position = 0 WHERE kind = 'APPLIED'",
        "UPDATE billing_allocation SET released_position = NULL WHERE kind = 'RELEASED'",
        "UPDATE billing_allocation SET released_position = -1 WHERE kind = 'RELEASED'",
        "UPDATE billing_ledger SET currency = 'USD'",
        "UPDATE billing_ledger SET currency = 'ils'",
    ];
    for corruption in corruptions {
        let (_dir, vault) = open_vault();
        let conn = vault.connection();
        repo(conn).save(every_kind_ledger(1)).unwrap();
        assert!(conn.execute(corruption, []).unwrap() > 0, "{corruption}");

        assert!(
            is_storage_fault(repo(conn).get(lease(1))),
            "{corruption} loaded"
        );
        assert!(
            is_storage_fault(repo(conn).all()),
            "{corruption} loaded by all"
        );
    }
}

#[test]
fn writes_join_the_callers_transaction_and_roll_back_with_it() {
    let (_dir, mut vault) = open_vault();
    {
        let tx = vault.connection_mut().transaction().unwrap();
        let mut repo = SqliteLeaseLedgerRepository::new(&tx, ils());
        repo.save(every_kind_ledger(1)).unwrap();
        assert!(repo.get(lease(1)).unwrap().is_some());
    }
    assert_eq!(repo(vault.connection()).get(lease(1)), Ok(None));
}

#[test]
fn a_failed_save_releases_its_savepoint_inside_the_callers_transaction() {
    let (_dir, mut vault) = open_vault();
    {
        let tx = vault.connection_mut().transaction().unwrap();
        let mut repo = SqliteLeaseLedgerRepository::new(&tx, ils());
        repo.save(rent_ledger(1, &["2026-01", "2026-02"])).unwrap();
        assert!(is_storage_fault(repo.save(rent_ledger(1, &["2026-01"]))));
        repo.save(rent_ledger(2, &["2026-01"])).unwrap();
        tx.commit().unwrap();
    }
    let ids: Vec<u64> = repo(vault.connection())
        .all()
        .unwrap()
        .iter()
        .map(|l| l.lease_id().raw())
        .collect();
    assert_eq!(ids, [1, 2]);
}
