use rentbook_core::billing::application::{
    deposit_view, DepositAccountRepository, LeaseLedgerRepository,
};
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::leasing::application::RepositoryLeaseTerms;
use rentbook_core::leasing::domain::{Lease, LeaseStatus, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rentbook_store::{
    migrations, SqliteDepositAccountRepository, SqliteLeaseLedgerRepository, SqliteLeaseRepository,
};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_DEPOSITS_MIGRATION: usize = 12;
const DEPOSITS_VERSION: i64 = 14;
const LATEST_VERSION: i64 = 17;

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

fn last_version(conn: &Connection) -> i64 {
    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
    .unwrap()
}

fn lease(raw: u64, deposit: i64, signed: bool) -> Lease {
    let mut lease = Lease::draft(NewLease {
        id: LeaseId::from_raw(raw),
        unit_id: UnitId::from_raw(10 * raw),
        tenant_ids: vec![TenantId::from_raw(100 + raw)],
        term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(deposit),
        notice_days: None,
    })
    .unwrap();
    if signed {
        lease.sign().unwrap();
    }
    lease
}

fn ledger_with_rent_and_payment(lease_id: LeaseId) -> LeaseLedger {
    let mut ledger = LeaseLedger::new(lease_id, ils());
    ledger
        .post_rent_charge(
            RentPeriod::parse("2026-04").unwrap(),
            date!(2026 - 04 - 01),
            shekels(450_000),
        )
        .unwrap();
    ledger
        .record_payment(
            date!(2026 - 04 - 03),
            shekels(300_000),
            Some("Invented Payer".into()),
        )
        .unwrap();
    ledger
}

/// Writes the lease with raw SQL, since today's repository writes columns a schema-13 vault lacks.
fn insert_at_schema_13(conn: &Connection, lease: &Lease) {
    let id = lease.id().raw() as i64;
    conn.execute(
        "INSERT INTO leasing_lease (id, unit_id, term_start, term_end, due_day, deposit_minor, \
         deposit_currency, status, end_reason, actual_end, renewed_from_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'ILS', ?7, NULL, NULL, NULL)",
        params![
            id,
            lease.unit_id().raw() as i64,
            lease.term().start().to_string(),
            lease.term().end().to_string(),
            lease.due_day(),
            lease.deposit().minor(),
            if lease.status() == LeaseStatus::Signed {
                "SIGNED"
            } else {
                "DRAFT"
            },
        ],
    )
    .unwrap();
    for (position, tenant) in lease.tenant_ids().iter().enumerate() {
        conn.execute(
            "INSERT INTO leasing_lease_tenant (lease_id, position, tenant_id) VALUES (?1, ?2, ?3)",
            params![id, position as i64, tenant.raw() as i64],
        )
        .unwrap();
    }
    for entry in lease.rent_schedule().entries() {
        conn.execute(
            "INSERT INTO leasing_rent_schedule (lease_id, effective_from, amount_minor, currency) \
             VALUES (?1, ?2, ?3, 'ILS')",
            params![
                id,
                entry.effective_from().to_string(),
                entry.amount().minor()
            ],
        )
        .unwrap();
    }
}

#[test]
fn a_vault_at_migration_13_upgrades_with_every_lease_on_an_empty_deposit_account() {
    let profile = TempDir::new().unwrap();
    let old = new_vault(&profile, &migrations()[..BEFORE_DEPOSITS_MIGRATION]);
    assert_eq!(last_version(old.connection()), DEPOSITS_VERSION - 1);
    assert!(!has_table(old.connection(), "billing_deposit_entry"));
    let leases = [lease(1, 900_000, true), lease(2, 0, false)];
    {
        for lease in &leases {
            insert_at_schema_13(old.connection(), lease);
        }
        SqliteLeaseLedgerRepository::new(old.connection(), ils())
            .save(ledger_with_rent_and_payment(LeaseId::from_raw(1)))
            .unwrap();
    }
    let ledgers_before = SqliteLeaseLedgerRepository::new(old.connection(), ils())
        .all()
        .unwrap();

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    assert_eq!(last_version(conn), LATEST_VERSION);
    assert!(has_table(conn, "billing_deposit_entry"));
    let lease_repo = SqliteLeaseRepository::new(conn, ils());
    let deposits = SqliteDepositAccountRepository::new(conn, ils());
    for lease in &leases {
        assert_eq!(deposits.get(lease.id()).unwrap(), None);
        let view = deposit_view(
            &RepositoryLeaseTerms(&lease_repo),
            &deposits,
            lease.id(),
            date!(2026 - 04 - 10),
        )
        .unwrap();
        assert_eq!(view.held, shekels(0));
        assert_eq!(view.still_to_come, lease.deposit());
        assert!(view.lines.is_empty());
    }
    let ledgers_after = SqliteLeaseLedgerRepository::new(conn, ils()).all().unwrap();
    assert_eq!(ledgers_after, ledgers_before);
    assert_eq!(ledgers_after.len(), 1);
}

#[test]
fn the_deposit_table_has_no_foreign_keys_and_stores_amounts_as_integers() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let conn = vault.connection();
    let foreign_keys: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_foreign_key_list('billing_deposit_entry')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(foreign_keys, 0);
    let amount_type: String = conn
        .query_row(
            "SELECT type FROM pragma_table_info('billing_deposit_entry') \
             WHERE name = 'amount_minor'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(amount_type, "INTEGER");
}
