use rentbook_core::leasing::application::{LeaseRepository, LeaseRepositoryError};
use rentbook_core::leasing::domain::{EndReason, Lease, LeaseParts, LeaseStatus, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use rentbook_store::{migrations, SqliteLeaseRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use rusqlite::{params, Connection};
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

fn new_lease(id: u64, unit: u64, tenants: &[u64], start: Date, end: Date) -> NewLease {
    NewLease {
        id: LeaseId::from_raw(id),
        unit_id: UnitId::from_raw(unit),
        tenant_ids: tenants.iter().copied().map(TenantId::from_raw).collect(),
        term: DateRange::new(start, end).unwrap(),
        rent: shekels(450_000),
        due_day: 5,
        deposit: shekels(900_000),
        notice_days: None,
    }
}

fn draft(id: u64, unit: u64) -> Lease {
    Lease::draft(new_lease(
        id,
        unit,
        &[1],
        date(2026, 1, 1),
        date(2026, 12, 31),
    ))
    .unwrap()
}

fn signed(id: u64, unit: u64) -> Lease {
    let mut lease = draft(id, unit);
    lease.sign().unwrap();
    lease
}

fn active(id: u64, unit: u64) -> Lease {
    let mut lease = signed(id, unit);
    lease.activate(date(2026, 1, 1)).unwrap();
    lease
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

fn relock(vault: UnlockedVault) -> UnlockedVault {
    let locked = vault.lock();
    unlock_with_password_with(locked.dir(), PASSWORD, migrations()).unwrap()
}

fn repo(conn: &Connection) -> SqliteLeaseRepository<'_> {
    SqliteLeaseRepository::new(conn, ils())
}

fn count(conn: &Connection, table: &str, lease_id: u64) -> i64 {
    let id = i64::try_from(lease_id).unwrap();
    conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM {table} WHERE {} = ?1",
            id_column(table)
        ),
        [id],
        |row| row.get(0),
    )
    .unwrap()
}

fn id_column(table: &str) -> &'static str {
    if table == "leasing_lease" {
        "id"
    } else {
        "lease_id"
    }
}

fn is_storage_fault<T: std::fmt::Debug>(result: Result<T, LeaseRepositoryError>) -> bool {
    matches!(result, Err(LeaseRepositoryError::Storage(_)))
}

fn every_lease_shape() -> Vec<Lease> {
    let draft_with_unsorted_tenants = Lease::draft(new_lease(
        1,
        1,
        &[3, 1],
        date(2026, 1, 1),
        date(2026, 12, 31),
    ))
    .unwrap();

    let mut active_with_rent_changes = active(3, 3);
    for (from, amount) in [("2026-04", 470_000), ("2026-09", 495_000)] {
        active_with_rent_changes
            .change_rent(period(from), shekels(amount), period("2026-01"))
            .unwrap();
    }

    let mut moved_out = active(4, 4);
    moved_out.end(date(2026, 12, 31)).unwrap();

    let mut terminated = active(5, 5);
    terminated.end(date(2026, 6, 15)).unwrap();

    let mut renewed = active(6, 6);
    let renewal = Lease::draft_renewal(
        &renewed,
        new_lease(7, 6, &[2, 9], date(2027, 1, 1), date(2027, 12, 31)),
    )
    .unwrap();
    renewed.end_for_renewal(&renewal).unwrap();

    let mut cancelled = signed(8, 8);
    cancelled.cancel(date(2025, 12, 20)).unwrap();

    let leases = vec![
        draft_with_unsorted_tenants,
        signed(2, 2),
        active_with_rent_changes,
        moved_out,
        terminated,
        renewed,
        renewal,
        cancelled,
    ];
    let reasons: Vec<_> = leases.iter().filter_map(Lease::end_reason).collect();
    for reason in [
        EndReason::MovedOut,
        EndReason::Terminated,
        EndReason::Renewed,
        EndReason::Cancelled,
    ] {
        assert!(reasons.contains(&reason), "{reason:?} not covered");
    }
    for status in [
        LeaseStatus::Draft,
        LeaseStatus::Signed,
        LeaseStatus::Active,
        LeaseStatus::Ended,
    ] {
        assert!(
            leases.iter().any(|l| l.status() == status),
            "{status:?} not covered"
        );
    }
    leases
}

#[test]
fn every_lease_shape_round_trips_across_lock_and_unlock() {
    let (_dir, vault) = open_vault();
    let leases = every_lease_shape();
    {
        let mut repo = repo(vault.connection());
        for lease in &leases {
            repo.insert(lease.clone()).unwrap();
        }
    }

    let vault = relock(vault);

    let repo = repo(vault.connection());
    for lease in &leases {
        assert_eq!(repo.get(lease.id()).unwrap().as_ref(), Some(lease));
    }
    assert_eq!(repo.all().unwrap(), leases);
    let reloaded = repo.get(LeaseId::from_raw(1)).unwrap().unwrap();
    assert_eq!(
        reloaded.tenant_ids(),
        [TenantId::from_raw(3), TenantId::from_raw(1)]
    );
    let schedule = repo.get(LeaseId::from_raw(3)).unwrap().unwrap();
    assert_eq!(schedule.rent_schedule().entries().len(), 3);
}

#[test]
fn a_missing_lease_reads_as_none() {
    let (_dir, vault) = open_vault();
    assert_eq!(
        repo(vault.connection()).get(LeaseId::from_raw(42)),
        Ok(None)
    );
}

#[test]
fn all_and_leases_on_unit_are_ordered_by_lease_id() {
    let (_dir, vault) = open_vault();
    let mut repo = repo(vault.connection());
    for id in [3, 1, 2] {
        repo.insert(draft(id, 7)).unwrap();
    }
    repo.insert(draft(4, 8)).unwrap();

    let ids = |leases: Vec<Lease>| leases.iter().map(|l| l.id().raw()).collect::<Vec<_>>();
    assert_eq!(ids(repo.all().unwrap()), [1, 2, 3, 4]);
    assert_eq!(
        ids(repo.leases_on_unit(UnitId::from_raw(7)).unwrap()),
        [1, 2, 3]
    );
    assert_eq!(
        ids(repo.leases_on_unit(UnitId::from_raw(9)).unwrap()),
        [0; 0]
    );
}

#[test]
fn inserting_an_existing_id_is_already_exists_and_keeps_the_stored_lease() {
    let (_dir, vault) = open_vault();
    let mut repo = repo(vault.connection());
    let original = draft(1, 1);
    repo.insert(original.clone()).unwrap();

    let result = repo.insert(signed(1, 2));

    assert_eq!(
        result,
        Err(LeaseRepositoryError::AlreadyExists(LeaseId::from_raw(1)))
    );
    assert_eq!(repo.get(LeaseId::from_raw(1)).unwrap(), Some(original));
}

#[test]
fn save_replaces_the_lease_with_its_tenant_and_schedule_rows() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    let mut lease = active(1, 1);
    repo.insert(lease.clone()).unwrap();

    lease
        .change_rent(period("2026-03"), shekels(460_000), period("2026-01"))
        .unwrap();
    lease
        .change_rent(period("2026-07"), shekels(480_000), period("2026-01"))
        .unwrap();
    let changed = Lease::restore(LeaseParts {
        tenant_ids: vec![
            TenantId::from_raw(5),
            TenantId::from_raw(2),
            TenantId::from_raw(4),
        ],
        ..parts(&lease)
    })
    .unwrap();
    repo.save(changed.clone()).unwrap();

    assert_eq!(repo.get(changed.id()).unwrap(), Some(changed));
    assert_eq!(count(conn, "leasing_rent_schedule", 1), 3);
    assert_eq!(count(conn, "leasing_lease_tenant", 1), 3);
    assert_eq!(count(conn, "leasing_lease", 1), 1);
}

#[test]
fn save_of_a_new_lease_stores_it() {
    let (_dir, vault) = open_vault();
    let mut repo = repo(vault.connection());
    repo.save(signed(9, 1)).unwrap();
    assert_eq!(repo.get(LeaseId::from_raw(9)).unwrap(), Some(signed(9, 1)));
}

#[test]
fn remove_deletes_the_lease_with_its_child_rows_and_only_that_lease() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.insert(draft(1, 1)).unwrap();
    repo.insert(draft(2, 1)).unwrap();

    repo.remove(LeaseId::from_raw(1)).unwrap();

    for table in [
        "leasing_lease",
        "leasing_lease_tenant",
        "leasing_rent_schedule",
    ] {
        assert_eq!(count(conn, table, 1), 0, "{table} kept rows");
        assert_eq!(count(conn, table, 2), 1, "{table} lost the other lease");
    }
    assert_eq!(repo.get(LeaseId::from_raw(1)).unwrap(), None);
}

#[test]
fn writes_join_the_callers_transaction_and_roll_back_with_it() {
    let (_dir, mut vault) = open_vault();
    {
        let tx = vault.connection_mut().transaction().unwrap();
        let mut repo = SqliteLeaseRepository::new(&tx, ils());
        repo.insert(draft(1, 1)).unwrap();
        assert!(repo.get(LeaseId::from_raw(1)).unwrap().is_some());
    }
    assert_eq!(repo(vault.connection()).get(LeaseId::from_raw(1)), Ok(None));
}

#[test]
fn a_second_active_lease_on_a_unit_is_a_storage_fault_not_a_domain_error() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    conn.execute(
        "INSERT INTO leasing_lease (id, unit_id, term_start, term_end, due_day, \
         deposit_minor, deposit_currency, status) \
         VALUES (1, 9, '2026-01-01', '2026-12-31', 5, 900000, 'ILS', 'ACTIVE')",
        [],
    )
    .unwrap();

    let result = repo(conn).save(active(2, 9));

    assert!(
        matches!(result, Err(LeaseRepositoryError::Storage(_))),
        "{result:?}"
    );
    assert_eq!(count(conn, "leasing_lease", 2), 0);
    assert_eq!(count(conn, "leasing_rent_schedule", 2), 0);
}

#[test]
fn a_lease_stored_in_another_currency_fails_to_load() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    repo(conn).insert(draft(1, 1)).unwrap();
    conn.execute("UPDATE leasing_lease SET deposit_currency = 'USD'", [])
        .unwrap();

    assert!(is_storage_fault(repo(conn).get(LeaseId::from_raw(1))));
}

#[test]
fn a_rent_entry_in_another_currency_fails_to_load() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    repo(conn).insert(draft(1, 1)).unwrap();
    conn.execute("UPDATE leasing_rent_schedule SET currency = 'USD'", [])
        .unwrap();

    assert!(is_storage_fault(repo(conn).get(LeaseId::from_raw(1))));
}

#[test]
fn a_lease_in_another_currency_is_refused_before_it_is_written() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let usd = Currency::new("USD").unwrap();

    let result = SqliteLeaseRepository::new(conn, usd).insert(draft(1, 1));

    assert!(is_storage_fault(result));
    assert_eq!(count(conn, "leasing_lease", 1), 0);
}

#[test]
fn an_unknown_status_or_end_reason_fails_to_load() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.insert(draft(1, 1)).unwrap();
    repo.insert(draft(2, 2)).unwrap();
    conn.execute(
        "UPDATE leasing_lease SET status = 'PAUSED' WHERE id = 1",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE leasing_lease SET status = 'ENDED', end_reason = 'EVICTED' WHERE id = 2",
        [],
    )
    .unwrap();

    assert!(is_storage_fault(repo.get(LeaseId::from_raw(1))));
    assert!(is_storage_fault(repo.get(LeaseId::from_raw(2))));
}

#[test]
fn one_corrupt_row_fails_all_and_leases_on_unit_instead_of_being_skipped() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.insert(draft(1, 1)).unwrap();
    repo.insert(draft(2, 1)).unwrap();
    conn.execute(
        "UPDATE leasing_lease SET term_start = '2026-02-30' WHERE id = 2",
        [],
    )
    .unwrap();

    assert!(is_storage_fault(repo.all()));
    assert!(is_storage_fault(repo.leases_on_unit(UnitId::from_raw(1))));
}

#[test]
fn a_row_that_breaks_a_lease_invariant_fails_to_load() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    repo(conn).insert(draft(1, 1)).unwrap();
    conn.execute("UPDATE leasing_lease SET due_day = 31", [])
        .unwrap();

    assert!(is_storage_fault(repo(conn).get(LeaseId::from_raw(1))));
}

#[test]
fn negative_or_oversized_ids_are_storage_faults() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);

    assert!(is_storage_fault(repo.insert(draft(u64::MAX, 1))));
    assert!(is_storage_fault(repo.save(draft(u64::MAX, 1))));
    assert!(is_storage_fault(repo.get(LeaseId::from_raw(u64::MAX))));
    assert!(is_storage_fault(
        repo.leases_on_unit(UnitId::from_raw(u64::MAX))
    ));

    repo.insert(draft(1, 1)).unwrap();
    conn.execute(
        "UPDATE leasing_lease_tenant SET tenant_id = -1 WHERE lease_id = ?1",
        params![1],
    )
    .unwrap();
    assert!(is_storage_fault(repo.get(LeaseId::from_raw(1))));
}

fn active_with_notice(id: u64, notice_days: Option<u16>) -> Lease {
    let mut lease = Lease::draft(NewLease {
        notice_days,
        ..new_lease(id, 1, &[1], date(2026, 7, 1), date(2027, 6, 30))
    })
    .unwrap();
    lease.sign().unwrap();
    lease.activate(date(2026, 7, 1)).unwrap();
    lease
}

#[test]
fn a_notice_period_round_trips_with_its_notice_deadline() {
    let (_dir, vault) = open_vault();
    repo(vault.connection())
        .insert(active_with_notice(1, Some(60)))
        .unwrap();

    let vault = relock(vault);

    let lease = repo(vault.connection())
        .get(LeaseId::from_raw(1))
        .unwrap()
        .unwrap();
    assert_eq!(lease, active_with_notice(1, Some(60)));
    assert_eq!(lease.notice_days(), Some(60));
    assert_eq!(lease.notice_deadline(), Some(date(2027, 5, 1)));
}

#[test]
fn saving_a_changed_notice_period_updates_the_stored_one() {
    let (_dir, vault) = open_vault();
    let mut repo = repo(vault.connection());
    let mut lease = active_with_notice(1, Some(60));
    repo.insert(lease.clone()).unwrap();

    lease.set_notice_days(Some(30)).unwrap();
    repo.save(lease.clone()).unwrap();
    assert_eq!(
        repo.get(lease.id()).unwrap().unwrap().notice_days(),
        Some(30)
    );

    lease.set_notice_days(None).unwrap();
    repo.save(lease.clone()).unwrap();
    assert_eq!(repo.get(lease.id()).unwrap().unwrap().notice_days(), None);
}

#[test]
fn inv_l20_saving_a_notice_period_keeps_tenants_schedule_and_renewal_link() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    let mut prior = active(1, 1);
    prior
        .change_rent(period("2026-04"), shekels(470_000), period("2026-01"))
        .unwrap();
    let mut renewal = Lease::draft_renewal(
        &prior,
        new_lease(2, 1, &[4, 2], date(2027, 1, 1), date(2027, 12, 31)),
    )
    .unwrap();
    repo.insert(prior.clone()).unwrap();
    repo.insert(renewal.clone()).unwrap();

    prior.set_notice_days(Some(45)).unwrap();
    renewal.set_notice_days(Some(90)).unwrap();
    repo.save(prior.clone()).unwrap();
    repo.save(renewal.clone()).unwrap();

    for (saved, notice) in [(&prior, 45), (&renewal, 90)] {
        let stored = repo.get(saved.id()).unwrap().unwrap();
        assert_eq!(stored.notice_days(), Some(notice));
        assert_eq!(stored.tenant_ids(), saved.tenant_ids());
        assert_eq!(stored.rent_schedule(), saved.rent_schedule());
        assert_eq!(stored.renewed_from_id(), saved.renewed_from_id());
    }
    assert_eq!(
        repo.get(renewal.id()).unwrap().unwrap().renewed_from_id(),
        Some(prior.id())
    );
    assert_eq!(count(conn, "leasing_rent_schedule", 1), 2);
    assert_eq!(count(conn, "leasing_lease_tenant", 2), 2);
}

#[test]
fn a_stored_notice_period_outside_u16_fails_to_load() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let mut repo = repo(conn);
    repo.insert(draft(1, 1)).unwrap();
    repo.insert(draft(2, 2)).unwrap();
    conn.execute("UPDATE leasing_lease SET notice_days = -1 WHERE id = 1", [])
        .unwrap();
    conn.execute(
        "UPDATE leasing_lease SET notice_days = 70000 WHERE id = 2",
        [],
    )
    .unwrap();

    assert!(is_storage_fault(repo.get(LeaseId::from_raw(1))));
    assert!(is_storage_fault(repo.get(LeaseId::from_raw(2))));
}

#[test]
fn migration_two_creates_the_leasing_tables_and_the_backstop_index() {
    let (_dir, vault) = open_vault();
    let conn = vault.connection();
    let names: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE name LIKE 'leasing_%' \
             OR name = 'one_active_lease_per_unit' ORDER BY name",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for expected in [
        "leasing_lease",
        "leasing_lease_tenant",
        "leasing_rent_schedule",
        "one_active_lease_per_unit",
    ] {
        assert!(names.iter().any(|n| n == expected), "{expected} missing");
    }
    let versions: Vec<i64> = conn
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        versions,
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]
    );
}

fn parts(lease: &Lease) -> LeaseParts {
    LeaseParts {
        id: lease.id(),
        unit_id: lease.unit_id(),
        tenant_ids: lease.tenant_ids().to_vec(),
        term: lease.term(),
        rent_schedule: lease
            .rent_schedule()
            .entries()
            .iter()
            .map(|e| (e.effective_from(), e.amount()))
            .collect(),
        due_day: lease.due_day(),
        deposit: lease.deposit(),
        status: lease.status(),
        end_reason: lease.end_reason(),
        actual_end: lease.actual_end(),
        renewed_from_id: lease.renewed_from_id(),
        notice_days: lease.notice_days(),
    }
}
