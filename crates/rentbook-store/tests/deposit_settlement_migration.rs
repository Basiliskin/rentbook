use rentbook_core::billing::application::{DepositAccountRepository, LeaseLedgerRepository};
use rentbook_core::billing::domain::DeductionKind;
use rentbook_core::shared::{Currency, DocumentId, LeaseId, Money};
use rentbook_store::{migrations, SqliteDepositAccountRepository, SqliteLeaseLedgerRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::types::Value;
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_SETTLEMENT_MIGRATION: usize = 15;
const SETTLEMENT_VERSION: i64 = 17;

/// Every value the upgrade must leave alone, by the columns a schema-16 vault has.
const OLD_RECORDS: [&str; 6] = [
    "SELECT lease_id, entry_id, kind, amount_minor, currency, date, reverses_entry_id \
     FROM billing_deposit_entry ORDER BY lease_id, entry_id",
    "SELECT lease_id, currency FROM billing_ledger ORDER BY lease_id",
    "SELECT lease_id, entry_id, type, amount_minor, currency, period, date, note, payer, \
     reverses_entry_id FROM billing_entry ORDER BY lease_id, entry_id",
    "SELECT lease_id, position, kind, released_position, credit_entry_id, charge_entry_id, \
     amount_minor, currency FROM billing_allocation ORDER BY lease_id, position",
    "SELECT id, blob_address, size, mime, original_name, added_at, viewable_kind, note \
     FROM documents_document ORDER BY id",
    "SELECT document_id, entity_kind, entity_id FROM documents_link \
     ORDER BY document_id, entity_kind, entity_id",
];

/// A live Hold, a reversed Hold with its reversal, two months of rent with a payment and an
/// undone one, and Documents with and without Links.
const SCHEMA_16_RECORDS: &str = "
INSERT INTO billing_deposit_entry
    (lease_id, entry_id, kind, amount_minor, currency, date, reverses_entry_id)
VALUES
    (1, 1, 'DEPOSIT_HOLD', 600000, 'ILS', '2026-01-05', NULL),
    (1, 2, 'DEPOSIT_HOLD', 250000, 'ILS', '2026-01-06', NULL),
    (1, 3, 'DEPOSIT_HOLD_REVERSAL', NULL, 'ILS', '2026-01-07', 2),
    (2, 1, 'DEPOSIT_HOLD', 100000, 'ILS', '2026-02-01', NULL);

INSERT INTO billing_ledger (lease_id, currency) VALUES (1, 'ILS');
INSERT INTO billing_entry
    (lease_id, entry_id, type, amount_minor, currency, period, date, note, payer,
     reverses_entry_id)
VALUES
    (1, 1, 'RENT_CHARGE', 450000, 'ILS', '2026-10', '2026-10-01', NULL, NULL, NULL),
    (1, 2, 'PAYMENT', -300000, 'ILS', NULL, '2026-10-03', NULL, 'Invented Payer', NULL),
    (1, 3, 'RENT_CHARGE', 450000, 'ILS', '2026-11', '2026-11-01', NULL, NULL, NULL),
    (1, 4, 'REVERSAL', 300000, 'ILS', NULL, '2026-11-02', NULL, NULL, 2);
INSERT INTO billing_allocation
    (lease_id, position, kind, released_position, credit_entry_id, charge_entry_id,
     amount_minor, currency)
VALUES
    (1, 0, 'APPLIED', NULL, 2, 1, 300000, 'ILS'),
    (1, 1, 'RELEASED', 0, 2, 1, 300000, 'ILS');

INSERT INTO documents_document
    (id, blob_address, size, mime, original_name, added_at, viewable_kind, note)
VALUES
    (1, printf('%064x', 1), 2048, 'application/pdf', 'invented-1.pdf', '2026-06-01', 'PDF',
     'invented note'),
    (2, printf('%064x', 2), 4096, 'image/png', 'invented-2.png', '2026-06-02', NULL, NULL);
INSERT INTO documents_link (document_id, entity_kind, entity_id)
VALUES (1, 'LEASE', 1), (1, 'TENANT', 1);
";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn new_vault(profile: &TempDir, migrations: &[Migration]) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, migrations).unwrap()
}

fn relock(vault: UnlockedVault) -> UnlockedVault {
    unlock_with_password_with(vault.lock().dir(), PASSWORD, migrations()).unwrap()
}

fn number(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

fn last_version(conn: &Connection) -> i64 {
    number(conn, "SELECT MAX(version) FROM schema_migrations")
}

fn rows(conn: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut stmt = conn.prepare(sql).unwrap();
    let columns = stmt.column_count();
    stmt.query_map([], |row| (0..columns).map(|at| row.get(at)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn old_records(conn: &Connection) -> [Vec<Vec<Value>>; 6] {
    OLD_RECORDS.map(|sql| rows(conn, sql))
}

fn deposits(conn: &Connection) -> SqliteDepositAccountRepository<'_> {
    SqliteDepositAccountRepository::new(conn, ils())
}

fn vault_at_schema_16(profile: &TempDir) -> UnlockedVault {
    let old = new_vault(profile, &migrations()[..BEFORE_SETTLEMENT_MIGRATION]);
    assert_eq!(last_version(old.connection()), SETTLEMENT_VERSION - 1);
    old.connection().execute_batch(SCHEMA_16_RECORDS).unwrap();
    old
}

#[test]
fn a_vault_at_schema_16_upgrades_with_every_record_unchanged() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_schema_16(&profile);
    let before = old_records(old.connection());
    assert_eq!(before.each_ref().map(Vec::len), [4, 1, 4, 2, 2, 2]);

    let vault = relock(old);
    let conn = vault.connection();

    assert_eq!(last_version(conn), SETTLEMENT_VERSION);
    assert_eq!(old_records(conn), before);
    assert_eq!(
        number(
            conn,
            "SELECT COUNT(*) FROM billing_deposit_entry WHERE deduction_kind IS NOT NULL \
             OR note IS NOT NULL OR ledger_entry_id IS NOT NULL"
        ),
        0
    );
    assert_eq!(
        number(conn, "SELECT COUNT(*) FROM billing_deduction_evidence"),
        0
    );
    let held = |lease| {
        let account = deposits(conn).get(LeaseId::from_raw(lease)).unwrap();
        account.unwrap().held().unwrap()
    };
    assert_eq!([held(1), held(2)], [shekels(600_000), shekels(100_000)]);
    let ledgers = SqliteLeaseLedgerRepository::new(conn, ils()).all().unwrap();
    assert_eq!(ledgers.len(), 1);
    assert_eq!(ledgers[0].total_outstanding(), Ok(shekels(900_000)));
}

#[test]
fn an_upgraded_deposit_account_keeps_a_new_deduction_and_its_evidence() {
    let profile = TempDir::new().unwrap();
    let vault = relock(vault_at_schema_16(&profile));
    let lease = LeaseId::from_raw(1);
    let evidence = [DocumentId::from_raw(2)];
    let mut account = deposits(vault.connection()).get(lease).unwrap().unwrap();
    let deduction = account
        .record_deduction(
            DeductionKind::Damage,
            shekels(40_000),
            date!(2026 - 12 - 03),
            Some("broken door".into()),
        )
        .unwrap();
    let mut store = deposits(vault.connection());
    store.save(account.clone()).unwrap();
    store.add_evidence(lease, deduction, &evidence).unwrap();

    let vault = relock(vault);

    let store = deposits(vault.connection());
    assert_eq!(store.get(lease).unwrap(), Some(account));
    assert_eq!(store.evidence_of(lease, deduction).unwrap(), evidence);
    assert_eq!(store.live_evidence().unwrap(), evidence);
}

#[test]
fn evidence_is_keyed_by_lease_entry_and_document_and_indexed_by_document() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let text = |value: &str| Value::Text(value.into());

    assert_eq!(
        rows(
            vault.connection(),
            "SELECT name FROM pragma_table_info('billing_deduction_evidence') \
             WHERE pk > 0 ORDER BY pk"
        ),
        ["lease_id", "entry_id", "document_id"].map(|name| vec![text(name)])
    );
    assert_eq!(
        rows(
            vault.connection(),
            "SELECT name FROM pragma_index_info('billing_deduction_evidence_by_document')"
        ),
        [vec![text("document_id")]]
    );
}
