use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::leases::{
    cancel_lease_in, change_rent_in, discard_lease_in, draft_lease_in, draft_renewal_in,
    end_lease_in, list_leases_in, sign_lease_in, LeaseDisplayStatus, LeaseRowDto, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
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
            notice_days: None,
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

fn listed(session: &Session, id: u64) -> LeaseRowDto {
    list_leases_in(session)
        .unwrap()
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

fn renewal_terms(session: &Session, prior: u64, start: &str, end: &str) -> LeaseTerms {
    let predecessor = reload(session, prior);
    LeaseTerms {
        unit_id: predecessor.unit_id().raw(),
        tenant_ids: predecessor.tenant_ids().iter().map(|id| id.raw()).collect(),
        start: start.into(),
        end: end.into(),
        rent: 480_000,
        due_day: 1,
        deposit: 900_000,
        notice_days: None,
    }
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

    change_rent_in(&session, lease, "2026-04", 480_000).unwrap();
    activate(&session);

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

#[test]
fn a_renewal_drafted_from_an_active_lease_activates_and_ends_the_predecessor_as_renewed() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let prior = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);

    let terms = renewal_terms(&session, prior, "2026-05-10", "2027-05-09");
    let renewal = draft_renewal_in(&session, prior, terms).unwrap();
    let rows = list_leases_in(&session).unwrap();
    let drafted = rows.iter().find(|row| row.id == renewal).unwrap();
    assert_eq!(drafted.display_status, LeaseDisplayStatus::Draft);
    assert_eq!(drafted.start, "2026-05-10");
    assert_eq!(
        reload(&session, renewal).renewed_from_id(),
        Some(LeaseId::from_raw(prior))
    );

    sign_lease_in(&session, renewal).unwrap();
    activate(&session);

    let rows = list_leases_in(&session).unwrap();
    let status_of = |id| rows.iter().find(|row| row.id == id).unwrap().display_status;
    assert_eq!(status_of(renewal), LeaseDisplayStatus::Active);
    assert_eq!(status_of(prior), LeaseDisplayStatus::Ended);
    assert_ended(
        &session,
        prior,
        EndReason::Renewed,
        day(2026, Month::May, 9),
    );
}

#[test]
fn an_active_row_before_its_term_end_suggests_a_year_from_the_day_after_the_term() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let id = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);

    let row = listed(&session, id);

    assert_eq!(row.display_status, LeaseDisplayStatus::Active);
    assert_eq!(row.renewal_start.as_deref(), Some("2027-01-01"));
    assert_eq!(row.renewal_end.as_deref(), Some("2027-12-31"));
    assert!(!row.has_pending_renewal);
}

#[test]
fn a_holdover_row_suggests_a_renewal_starting_today() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let id = signed_lease(&session, "Flat A", "2025-05-01", "2026-04-30");
    activate(&session);

    let row = listed(&session, id);

    assert!(row.is_holdover);
    assert_eq!(row.renewal_start.as_deref(), Some("2026-05-10"));
    assert_eq!(row.renewal_end.as_deref(), Some("2027-05-09"));
}

#[test]
fn rows_that_are_not_active_carry_no_renewal_dates() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let id = signed_lease(&session, "Flat A", "2026-06-01", "2027-05-31");

    let row = listed(&session, id);

    assert_eq!(row.display_status, LeaseDisplayStatus::Signed);
    assert_eq!(row.renewal_start, None);
    assert_eq!(row.renewal_end, None);
}

#[test]
fn a_predecessor_has_a_pending_renewal_only_while_its_renewal_is_draft_or_signed() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let prior = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    let other = signed_lease(&session, "Flat B", "2026-01-01", "2026-12-31");
    activate(&session);

    let terms = renewal_terms(&session, prior, "2027-01-01", "2027-12-31");
    let renewal = draft_renewal_in(&session, prior, terms).unwrap();
    assert!(listed(&session, prior).has_pending_renewal);
    assert!(!listed(&session, renewal).has_pending_renewal);
    assert!(!listed(&session, other).has_pending_renewal);

    sign_lease_in(&session, renewal).unwrap();
    assert!(listed(&session, prior).has_pending_renewal);
    assert_eq!(listed(&session, renewal).renewal_start, None);

    cancel_lease_in(&session, renewal).unwrap();
    assert_eq!(
        listed(&session, renewal).display_status,
        LeaseDisplayStatus::Cancelled
    );
    assert!(!listed(&session, prior).has_pending_renewal);
}

fn is_listed(session: &Session, id: u64) -> bool {
    list_leases_in(session)
        .unwrap()
        .iter()
        .any(|row| row.id == id)
}

fn is_stored(session: &Session, id: u64) -> bool {
    session
        .with_store(|store, _| {
            store
                .run(|tx| Ok((LeaseRepository::all(tx)?, Vec::<()>::new())), &[])
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
        .iter()
        .any(|lease| lease.id() == LeaseId::from_raw(id))
}

#[test]
fn discarding_a_draft_removes_it_with_its_tenants_and_rent_schedule_and_only_it() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let kept = signed_lease(&session, "Flat A", "2026-06-01", "2027-05-31");
    let kept_before = listed(&session, kept);
    let draft = draft_lease_in(
        &session,
        renewal_terms(&session, kept, "2027-06-01", "2028-05-31"),
    )
    .unwrap();
    change_rent_in(&session, draft, "2027-09", 500_000).unwrap();
    assert_eq!(reload(&session, draft).tenant_ids().len(), 1);

    discard_lease_in(&session, draft).unwrap();

    assert!(!is_listed(&session, draft));
    assert!(!is_stored(&session, draft));
    assert_eq!(listed(&session, kept), kept_before);
    assert_eq!(
        discard_lease_in(&session, draft),
        Err(CommandError {
            kind: ErrorKind::Domain,
            message: "that lease is not on record".into(),
            existing_document_id: None,
        })
    );
}

#[test]
fn discarding_a_draft_renewal_lets_its_predecessor_be_renewed_again() {
    let dir = TempDir::new().unwrap();
    let session = unlocked_on(dir.path(), day(2026, Month::May, 10));
    let prior = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    activate(&session);

    let terms = renewal_terms(&session, prior, "2027-01-01", "2027-12-31");
    let renewal = draft_renewal_in(&session, prior, terms.clone()).unwrap();
    assert!(listed(&session, prior).has_pending_renewal);

    discard_lease_in(&session, renewal).unwrap();

    let predecessor = listed(&session, prior);
    assert!(!predecessor.has_pending_renewal);
    assert_eq!(predecessor.display_status, LeaseDisplayStatus::Active);
    assert!(!is_listed(&session, renewal));

    let redrafted = draft_renewal_in(&session, prior, terms).unwrap();
    assert!(listed(&session, prior).has_pending_renewal);
    assert_eq!(
        listed(&session, redrafted).display_status,
        LeaseDisplayStatus::Draft
    );
}
