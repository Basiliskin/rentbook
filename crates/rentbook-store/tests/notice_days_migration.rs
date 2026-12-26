use rentbook_core::leasing::application::LeaseRepository;
use rentbook_core::leasing::domain::{EndReason, LeaseStatus};
use rentbook_core::shared::{Currency, LeaseId};
use rentbook_store::{migrations, SqliteLeaseRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_NOTICE_MIGRATION: usize = 14;
const NOTICE_VERSION: i64 = 16;
const LATEST_VERSION: i64 = 17;
const ENDED_LEASE: i64 = 1;
const RENEWAL: i64 = 2;
const ACTIVE_LEASE: i64 = 3;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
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

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .unwrap();
    stmt.query_map([table], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

struct StoredLease {
    id: i64,
    unit: i64,
    term: (&'static str, &'static str),
    status: &'static str,
    end: Option<(&'static str, &'static str)>,
    renewed_from: Option<i64>,
    tenant: i64,
}

fn insert_lease(conn: &Connection, lease: StoredLease) {
    conn.execute(
        "INSERT INTO leasing_lease (id, unit_id, term_start, term_end, due_day, deposit_minor, \
         deposit_currency, status, end_reason, actual_end, renewed_from_id) \
         VALUES (?1, ?2, ?3, ?4, 5, 900000, 'ILS', ?5, ?6, ?7, ?8)",
        params![
            lease.id,
            lease.unit,
            lease.term.0,
            lease.term.1,
            lease.status,
            lease.end.map(|e| e.0),
            lease.end.map(|e| e.1),
            lease.renewed_from
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO leasing_lease_tenant (lease_id, position, tenant_id) VALUES (?1, 0, ?2)",
        params![lease.id, lease.tenant],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO leasing_rent_schedule (lease_id, effective_from, amount_minor, currency) \
         VALUES (?1, ?2, 450000, 'ILS')",
        params![lease.id, &lease.term.0[..7]],
    )
    .unwrap();
}

/// A schema-15 vault with an Ended lease, its Active renewal, and an Active lease on another unit.
fn vault_at_schema_15(profile: &TempDir) -> UnlockedVault {
    let old = new_vault(profile, &migrations()[..BEFORE_NOTICE_MIGRATION]);
    let conn = old.connection();
    assert_eq!(last_version(conn), NOTICE_VERSION - 1);
    assert!(!columns(conn, "leasing_lease").contains(&"notice_days".to_owned()));
    for (id, name) in [(1, "Invented Tenant One"), (2, "Invented Tenant Two")] {
        conn.execute(
            "INSERT INTO leasing_tenant (id, display_name, email) VALUES (?1, ?2, ?3)",
            params![id, name, format!("tenant{id}@example.test")],
        )
        .unwrap();
    }
    for lease in [
        StoredLease {
            id: ENDED_LEASE,
            unit: 1,
            term: ("2025-01-01", "2025-12-31"),
            status: "ENDED",
            end: Some(("RENEWED", "2025-12-31")),
            renewed_from: None,
            tenant: 1,
        },
        StoredLease {
            id: RENEWAL,
            unit: 1,
            term: ("2026-01-01", "2026-12-31"),
            status: "ACTIVE",
            end: None,
            renewed_from: Some(ENDED_LEASE),
            tenant: 1,
        },
        StoredLease {
            id: ACTIVE_LEASE,
            unit: 2,
            term: ("2026-03-01", "2027-02-28"),
            status: "ACTIVE",
            end: None,
            renewed_from: None,
            tenant: 2,
        },
    ] {
        insert_lease(conn, lease);
    }
    old
}

#[test]
fn a_vault_at_schema_15_upgrades_and_its_leases_have_no_notice_period() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_schema_15(&profile);

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    assert_eq!(last_version(conn), LATEST_VERSION);
    let stored: Vec<Option<i64>> = conn
        .prepare("SELECT notice_days FROM leasing_lease ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(stored, [None, None, None]);

    let leases = SqliteLeaseRepository::new(conn, ils()).all().unwrap();
    let ids: Vec<u64> = leases.iter().map(|l| l.id().raw()).collect();
    assert_eq!(ids, [1, 2, 3]);
    for lease in &leases {
        assert_eq!(lease.notice_days(), None, "lease {}", lease.id().raw());
        assert_eq!(lease.notice_deadline(), None, "lease {}", lease.id().raw());
    }
    assert_eq!(leases[0].status(), LeaseStatus::Ended);
    assert_eq!(leases[0].end_reason(), Some(EndReason::Renewed));
    assert_eq!(
        leases[1].renewed_from_id(),
        Some(LeaseId::from_raw(ENDED_LEASE as u64))
    );
    assert_eq!(leases[2].status(), LeaseStatus::Active);
}
