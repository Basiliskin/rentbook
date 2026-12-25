use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::billing::{post_due_rent_in, PostRentResultDto};
use rentbook_app_lib::commands::leases::{
    draft_lease_in, list_leases_in, sign_lease_in, LeaseDisplayStatus, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::{Opened, Session};
use rentbook_core::billing::domain::{EntryKind, LeaseLedger};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{FixedClock, LeaseId, RentPeriod};
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn session_on(dir: &Path, today: Date) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(today))
}

fn set_up_on(dir: &Path, today: Date) -> Session {
    let session = session_on(dir, today);
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn relock(session: &Session) -> Opened {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap()
}

fn lease(session: &Session, label: &str, start: &str, end: &str) -> u64 {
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
    draft_lease_in(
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
    .unwrap()
}

fn signed_lease(session: &Session, label: &str, start: &str, end: &str) -> u64 {
    let id = lease(session, label, start, end);
    sign_lease_in(session, id).unwrap();
    id
}

fn ledger(session: &Session, id: u64) -> Option<LeaseLedger> {
    session
        .with_store(|store, _| {
            store
                .run(
                    |tx| Ok((tx.parts().1.get(LeaseId::from_raw(id))?, Vec::<()>::new())),
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn charged_periods(session: &Session, id: u64) -> Vec<RentPeriod> {
    ledger(session, id)
        .unwrap()
        .entries()
        .iter()
        .filter(|entry| entry.kind() == EntryKind::RentCharge)
        .map(|entry| entry.period().unwrap())
        .collect()
}

fn months(from: &str, through: &str) -> Vec<RentPeriod> {
    let last = RentPeriod::parse(through).unwrap();
    let mut period = RentPeriod::parse(from).unwrap();
    let mut all = vec![period];
    while period != last {
        period = period.next().unwrap();
        all.push(period);
    }
    all
}

fn statuses(session: &Session) -> Vec<(u64, LeaseDisplayStatus)> {
    list_leases_in(session)
        .unwrap()
        .into_iter()
        .map(|row| (row.id, row.display_status))
        .collect()
}

#[test]
fn an_active_lease_with_a_past_start_is_billed_from_its_term_start_on_unlock() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::May, 10));
    let id = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    assert_eq!(ledger(&session, id), None);

    let opened = relock(&session);

    assert_eq!(opened.activation_warning, None);
    assert_eq!(charged_periods(&session, id), months("2026-01", "2026-05"));
    let charges = ledger(&session, id).unwrap();
    assert!(charges
        .entries()
        .iter()
        .all(|entry| entry.signed_amount().minor() == 450_000));
}

#[test]
fn inv_b2_posting_rent_twice_creates_exactly_one_charge_per_period() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::May, 10));
    let id = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    relock(&session);

    assert_eq!(
        post_due_rent_in(&session),
        Ok(PostRentResultDto { posted: 0 })
    );
    assert_eq!(
        post_due_rent_in(&session),
        Ok(PostRentResultDto { posted: 0 })
    );
    relock(&session);

    assert_eq!(charged_periods(&session, id), months("2026-01", "2026-05"));
}

#[test]
fn a_later_unlock_posts_only_the_periods_that_came_due_since() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::March, 10));
    let id = signed_lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    relock(&session);
    assert_eq!(charged_periods(&session, id), months("2026-01", "2026-03"));
    session.lock().unwrap();

    let later = session_on(dir.path(), day(2026, Month::May, 10));
    later.unlock_with_password(PASSWORD).unwrap();

    assert_eq!(charged_periods(&later, id), months("2026-01", "2026-05"));
    assert_eq!(
        post_due_rent_in(&later),
        Ok(PostRentResultDto { posted: 0 })
    );
}

#[test]
fn a_draft_or_signed_lease_is_not_billed() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::May, 10));
    let draft = lease(&session, "Flat A", "2026-01-01", "2026-12-31");
    let future = signed_lease(&session, "Flat B", "2026-09-01", "2027-08-31");

    relock(&session);

    assert_eq!(
        post_due_rent_in(&session),
        Ok(PostRentResultDto { posted: 0 })
    );
    assert_eq!(ledger(&session, draft), None);
    assert_eq!(ledger(&session, future), None);
}

#[test]
fn posting_rent_changes_no_lease_status() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::January, 10));
    let in_holdover = signed_lease(&session, "Flat A", "2025-01-01", "2025-12-31");
    signed_lease(&session, "Flat B", "2026-01-01", "2026-12-31");
    signed_lease(&session, "Flat C", "2026-09-01", "2027-08-31");
    lease(&session, "Flat D", "2026-01-01", "2026-12-31");
    relock(&session);
    let before = statuses(&session);
    session.lock().unwrap();

    let later = session_on(dir.path(), day(2026, Month::May, 10));
    later.unlock_with_password(PASSWORD).unwrap();
    let after_unlock = statuses(&later);
    post_due_rent_in(&later).unwrap();

    assert_eq!(after_unlock, before);
    assert_eq!(statuses(&later), before);
    assert!(before.contains(&(in_holdover, LeaseDisplayStatus::Active)));
    assert!(charged_periods(&later, in_holdover).contains(&RentPeriod::parse("2026-05").unwrap()));
}

#[test]
fn a_locked_session_refuses_to_post_rent() {
    let dir = TempDir::new().unwrap();
    let session = set_up_on(dir.path(), day(2026, Month::May, 10));
    session.lock().unwrap();

    let refused = post_due_rent_in(&session).unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Locked);
}

#[test]
fn the_post_rent_result_serializes_as_the_posted_count() {
    let json = serde_json::to_value(PostRentResultDto { posted: 3 }).unwrap();

    assert_eq!(json, serde_json::json!({ "posted": 3 }));
}
