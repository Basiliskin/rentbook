use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::leases::{
    change_rent_in, draft_lease_in, end_lease_in, list_leases_in, sign_lease_in, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::CommandError;
use rentbook_app_lib::session::Session;
use rentbook_core::leasing::application::LeaseRepository;
use rentbook_core::leasing::domain::{EndReason, Lease, LeaseStatus, TenantDetails};
use rentbook_core::shared::{FixedClock, LeaseId};
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn unlocked_on(dir: &Path, today: Date) -> Session {
    let session = Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(today));
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

/// Drafts and signs a lease on a fresh unit; it becomes Active at the next unlock.
fn signed_lease(session: &Session, label: &str, start: &str, end: &str) -> u64 {
    let property = add_property_in(
        session,
        AddressInput {
            street: format!("{label} Invented St"),
            city: "Haifa".into(),
            country: "IL".into(),
            ..AddressInput::default()
        },
    )
    .unwrap();
    let no_specs = UnitSpecsInput {
        beds: None,
        baths: None,
        area_sqm: None,
        notes: None,
    };
    let unit_id = add_unit_in(session, property, label, no_specs).unwrap();
    let tenant = add_tenant_in(
        session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap();
    let lease = draft_lease_in(
        session,
        LeaseTerms {
            unit_id,
            tenant_ids: vec![tenant],
            start: start.into(),
            end: end.into(),
            rent: 450_000,
            due_day: 1,
            deposit: 900_000,
        },
    )
    .unwrap();
    sign_lease_in(session, lease).unwrap();
    lease
}

fn activate(session: &Session) {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
}

fn reload(session: &Session, id: u64) -> Lease {
    session
        .with_store(|store, _| {
            store
                .run(|tx| Ok((LeaseRepository::all(tx)?, Vec::<()>::new())), &[])
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
        .into_iter()
        .find(|lease| lease.id() == LeaseId::from_raw(id))
        .unwrap()
}

fn assert_ended(session: &Session, id: u64, reason: EndReason, actual_end: Date) {
    let lease = reload(session, id);
    assert_eq!(lease.status(), LeaseStatus::Ended);
    assert_eq!(lease.end_reason(), Some(reason));
    assert_eq!(lease.actual_end(), Some(actual_end));
}

#[test]
fn ending_an_active_lease_before_its_term_end_records_terminated() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let lease = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);
    assert_eq!(reload(&session, lease).status(), LeaseStatus::Active);

    end_lease_in(&session, lease, "2026-04-30").unwrap();

    assert_ended(
        &session,
        lease,
        EndReason::Terminated,
        day(2026, Month::April, 30),
    );
}

#[test]
fn ending_an_active_lease_on_or_after_its_term_end_records_moved_out() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let on_term_end = signed_lease(&session, "Flat A", "2026-01-01", "2026-03-31");
    let in_holdover = signed_lease(&session, "Flat B", "2026-01-01", "2026-03-31");
    activate(&session);

    end_lease_in(&session, on_term_end, "2026-03-31").unwrap();
    end_lease_in(&session, in_holdover, "2026-05-01").unwrap();

    assert_ended(
        &session,
        on_term_end,
        EndReason::MovedOut,
        day(2026, Month::March, 31),
    );
    assert_ended(
        &session,
        in_holdover,
        EndReason::MovedOut,
        day(2026, Month::May, 1),
    );
}

#[test]
fn an_active_lease_can_be_ended_on_a_date_after_today() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let lease = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);

    end_lease_in(&session, lease, "2026-08-31").unwrap();

    assert_ended(
        &session,
        lease,
        EndReason::Terminated,
        day(2026, Month::August, 31),
    );
}

#[test]
fn a_rent_change_from_a_month_already_begun_is_the_current_rent_from_that_month() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let lease = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);

    change_rent_in(&session, lease, "2026-04", 480_000).unwrap();

    let row = list_leases_in(&session)
        .unwrap()
        .into_iter()
        .find(|row| row.id == lease)
        .unwrap();
    assert_eq!(row.current_rent, 480_000);
    assert_eq!(row.currency, "ILS");
    let reloaded = reload(&session, lease);
    assert_eq!(
        reloaded.rent_on(day(2026, Month::April, 1)).minor(),
        480_000
    );
    assert_eq!(
        reloaded.rent_on(day(2026, Month::March, 31)).minor(),
        450_000
    );
}
