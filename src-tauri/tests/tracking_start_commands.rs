use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::billing::{post_due_rent_in, set_tracking_start_in};
use rentbook_app_lib::commands::leases::{
    discard_lease_in, draft_lease_in, draft_renewal_in, list_leases_in, sign_lease_in,
    DraftLeaseTerms, LeaseRowDto, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::application::AppError;
use rentbook_core::billing::application::{arrears, ArrearsRow};
use rentbook_core::billing::domain::{BillingError, EntryKind, LeaseLedger};
use rentbook_core::leasing::application::RepositoryLeaseTerms;
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{Currency, FixedClock, LeaseId, RentPeriod};
use rentbook_store::migrations;
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const BEFORE_TRACKING_MIGRATION: usize = 5;
const TODAY: (i32, Month, u8) = (2026, Month::May, 10);

fn today() -> Date {
    let (year, month, day) = TODAY;
    Date::from_calendar_date(year, month, day).unwrap()
}

fn session_on(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(today()))
}

fn set_up(dir: &Path) -> Session {
    let session = session_on(dir);
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn relock(session: &Session) {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

/// A vault last opened before lease tracking existed, holding one Active lease (id 1).
fn old_vault_session(dir: &Path) -> Session {
    let pending = begin_setup(dir, ils(), PASSWORD, Argon2Params::insecure_for_tests()).unwrap();
    let words = pending.recovery_words().join(" ");
    let vault =
        confirm_setup_with(&pending, &words, &migrations()[..BEFORE_TRACKING_MIGRATION]).unwrap();
    vault
        .connection()
        .execute_batch(
            "INSERT INTO leasing_tenant (id, display_name) VALUES (1, 'Invented Tenant'); \
             INSERT INTO leasing_lease \
             (id, unit_id, term_start, term_end, due_day, deposit_minor, deposit_currency, status) \
             VALUES (1, 10, '2026-03-01', '2027-02-28', 1, 900000, 'ILS', 'ACTIVE'); \
             INSERT INTO leasing_lease_tenant (lease_id, position, tenant_id) VALUES (1, 0, 1); \
             INSERT INTO leasing_rent_schedule (lease_id, effective_from, amount_minor, currency) \
             VALUES (1, '2026-03', 450000, 'ILS');",
        )
        .unwrap();
    vault.lock();
    let session = session_on(dir);
    session.unlock_with_password(PASSWORD).unwrap();
    session
}

struct Fixture {
    unit_id: u64,
    tenant_id: u64,
}

fn fixture(session: &Session, label: &str) -> Fixture {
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
    let tenant_id = add_tenant_in(
        session,
        TenantDetails {
            display_name: "Invented Tenant".into(),
            ..TenantDetails::default()
        },
    )
    .unwrap();
    Fixture { unit_id, tenant_id }
}

fn terms(at: &Fixture, start: &str, end: &str) -> LeaseTerms {
    LeaseTerms {
        unit_id: at.unit_id,
        tenant_ids: vec![at.tenant_id],
        start: start.into(),
        end: end.into(),
        rent: 450_000,
        due_day: 15,
        deposit: 900_000,
        notice_days: None,
    }
}

fn tracked(terms: LeaseTerms, start: Option<&str>, balance: Option<i64>) -> DraftLeaseTerms {
    DraftLeaseTerms {
        terms,
        tracking_start: start.map(str::to_owned),
        opening_balance: balance,
    }
}

fn row(session: &Session, id: u64) -> LeaseRowDto {
    list_leases_in(session)
        .unwrap()
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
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

fn entries_of(session: &Session, id: u64, kind: EntryKind) -> Vec<(Option<RentPeriod>, i64)> {
    ledger(session, id)
        .unwrap()
        .entries()
        .iter()
        .filter(|entry| entry.kind() == kind)
        .map(|entry| (entry.period(), entry.signed_amount().minor()))
        .collect()
}

fn charged_periods(session: &Session, id: u64) -> Vec<String> {
    entries_of(session, id, EntryKind::RentCharge)
        .into_iter()
        .map(|(period, _)| period.unwrap().to_string())
        .collect()
}

fn arrears_rows(session: &Session) -> Vec<ArrearsRow> {
    session
        .with_store(|store, today| {
            store
                .run(
                    |tx| {
                        let (leases, ledgers, tracking) = tx.rent_posting();
                        let rows = arrears(
                            &RepositoryLeaseTerms(leases),
                            &*ledgers,
                            &*tracking,
                            &FixedClock::new(today),
                        )?
                        .arrears;
                        Ok((rows, Vec::<()>::new()))
                    },
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn refusal<T: std::fmt::Debug>(result: Result<T, CommandError>) -> CommandError {
    let refused = result.unwrap_err();
    assert!(
        !refused.message.chars().any(|c| c.is_ascii_digit()),
        "{refused:?} names an id"
    );
    refused
}

#[test]
fn a_two_year_old_lease_entered_with_a_zero_opening_balance_posts_no_past_rent() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let id = draft_lease_in(
        &session,
        tracked(
            terms(&at, "2024-05-01", "2027-04-30"),
            Some("2026-05-01"),
            Some(0),
        ),
    )
    .unwrap();
    assert!(!row(&session, id).needs_tracking_start);

    sign_lease_in(&session, id).unwrap();
    relock(&session);

    assert_eq!(charged_periods(&session, id), ["2026-05"]);
    assert_eq!(
        entries_of(&session, id, EntryKind::OpeningBalance),
        [(None, 0)]
    );
    assert!(arrears_rows(&session)
        .iter()
        .all(|row| row.lease_id != LeaseId::from_raw(id)));
}

#[test]
fn a_lease_entered_without_a_tracking_start_is_billed_from_its_term_start() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let id = draft_lease_in(&session, terms(&at, "2026-02-01", "2027-01-31")).unwrap();
    sign_lease_in(&session, id).unwrap();

    relock(&session);

    assert_eq!(
        charged_periods(&session, id),
        ["2026-02", "2026-03", "2026-04", "2026-05"]
    );
}

#[test]
fn an_opening_balance_alone_means_owed_from_the_tracking_start_and_carries_its_sign() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let owing = fixture(&session, "Flat A");
    let crediting = fixture(&session, "Flat B");
    let no_amount = fixture(&session, "Flat C");
    let owes = draft_lease_in(
        &session,
        tracked(
            terms(&owing, "2025-01-01", "2026-12-31"),
            Some("2026-04-01"),
            Some(120_000),
        ),
    )
    .unwrap();
    let credit = draft_lease_in(
        &session,
        tracked(
            terms(&crediting, "2025-01-01", "2026-12-31"),
            Some("2026-04-01"),
            Some(-50_000),
        ),
    )
    .unwrap();
    let zero = draft_lease_in(
        &session,
        tracked(
            terms(&no_amount, "2025-01-01", "2026-12-31"),
            Some("2026-04-01"),
            None,
        ),
    )
    .unwrap();
    for id in [owes, credit, zero] {
        sign_lease_in(&session, id).unwrap();
    }

    relock(&session);

    for (id, opening) in [(owes, 120_000), (credit, -50_000), (zero, 0)] {
        assert_eq!(
            entries_of(&session, id, EntryKind::OpeningBalance)
                .iter()
                .map(|(_, minor)| *minor)
                .collect::<Vec<_>>(),
            [opening]
        );
        assert_eq!(charged_periods(&session, id), ["2026-04", "2026-05"]);
    }
}

#[test]
fn an_opening_balance_without_a_tracking_start_is_refused_and_drafts_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");

    let refused = refusal(draft_lease_in(
        &session,
        tracked(terms(&at, "2025-01-01", "2026-12-31"), None, Some(120_000)),
    ));

    assert_eq!(
        refused,
        CommandError::validation("enter a tracking start with the opening balance")
    );
    assert!(list_leases_in(&session).unwrap().is_empty());
}

#[test]
fn a_refused_tracking_start_at_entry_leaves_no_draft_behind() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let entry = |start: &str| {
        draft_lease_in(
            &session,
            tracked(terms(&at, "2026-03-01", "2027-02-28"), Some(start), Some(0)),
        )
    };

    assert_eq!(
        refusal(entry("2026-02-28")).kind,
        ErrorKind::TrackingStartBeforeTermStart
    );
    assert_eq!(
        refusal(entry("2026-05-11")).kind,
        ErrorKind::TrackingStartInFuture
    );
    assert_eq!(
        refusal(entry("2026-5-01")),
        CommandError::validation("enter each date as YYYY-MM-DD")
    );
    assert!(list_leases_in(&session).unwrap().is_empty());
}

#[test]
fn leases_of_an_old_vault_need_a_tracking_start_and_new_ones_do_not() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    assert!(row(&session, 1).needs_tracking_start);
    assert_eq!(ledger(&session, 1), None);

    let at = fixture(&session, "Flat B");
    let fresh = draft_lease_in(&session, terms(&at, "2026-06-01", "2027-05-31")).unwrap();

    assert!(!row(&session, fresh).needs_tracking_start);
}

#[test]
fn inv_b10_a_held_lease_takes_its_tracking_start_once() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());

    set_tracking_start_in(&session, 1, "2026-04-01", Some(-30_000)).unwrap();

    assert!(!row(&session, 1).needs_tracking_start);
    assert_eq!(
        refusal(set_tracking_start_in(&session, 1, "2026-04-01", Some(0))).kind,
        ErrorKind::TrackingStartAlreadySet
    );
    post_due_rent_in(&session).unwrap();
    assert_eq!(
        entries_of(&session, 1, EntryKind::OpeningBalance),
        [(None, -30_000)]
    );
    assert_eq!(charged_periods(&session, 1), ["2026-04", "2026-05"]);
}

#[test]
fn a_held_lease_refuses_a_tracking_start_outside_its_term_start_to_today() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());

    assert_eq!(
        refusal(set_tracking_start_in(&session, 1, "2026-02-28", None)).kind,
        ErrorKind::TrackingStartBeforeTermStart
    );
    assert_eq!(
        refusal(set_tracking_start_in(&session, 1, "2026-05-11", None)).kind,
        ErrorKind::TrackingStartInFuture
    );
    assert_eq!(
        refusal(set_tracking_start_in(&session, 1, "2026-1-05", None)),
        CommandError::validation("enter each date as YYYY-MM-DD")
    );
    assert!(row(&session, 1).needs_tracking_start);
}

#[test]
fn a_lease_that_was_never_held_refuses_a_tracking_start() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let id = draft_lease_in(&session, terms(&at, "2026-03-01", "2027-02-28")).unwrap();

    assert_eq!(
        refusal(set_tracking_start_in(&session, id, "2026-04-01", None)).kind,
        ErrorKind::TrackingStartAlreadySet
    );
}

#[test]
fn a_discarded_draft_takes_its_tracking_start_with_it() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let first = fixture(&session, "Flat A");
    let discarded = draft_lease_in(
        &session,
        tracked(
            terms(&first, "2025-01-01", "2026-12-31"),
            Some("2026-04-01"),
            Some(120_000),
        ),
    )
    .unwrap();

    discard_lease_in(&session, discarded).unwrap();
    let second = fixture(&session, "Flat B");
    let reused = draft_lease_in(&session, terms(&second, "2026-03-01", "2027-02-28")).unwrap();
    sign_lease_in(&session, reused).unwrap();
    relock(&session);

    assert_eq!(reused, discarded);
    assert!(!row(&session, reused).needs_tracking_start);
    assert_eq!(entries_of(&session, reused, EntryKind::OpeningBalance), []);
    assert_eq!(
        charged_periods(&session, reused),
        ["2026-03", "2026-04", "2026-05"]
    );
}

#[test]
fn a_renewal_is_entered_without_a_tracking_start() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let prior = draft_lease_in(&session, terms(&at, "2026-01-01", "2026-12-31")).unwrap();
    sign_lease_in(&session, prior).unwrap();
    relock(&session);

    let renewal =
        draft_renewal_in(&session, prior, terms(&at, "2027-01-01", "2027-12-31")).unwrap();

    assert!(!row(&session, renewal).needs_tracking_start);
    assert_eq!(
        refusal(set_tracking_start_in(&session, renewal, "2026-05-01", None)).kind,
        ErrorKind::TrackingStartAlreadySet
    );
}

#[test]
fn draft_lease_terms_read_the_webview_json() {
    let json = serde_json::json!({
        "unitId": 3,
        "tenantIds": [4],
        "start": "2024-05-01",
        "end": "2027-04-30",
        "rent": 450000,
        "dueDay": 15,
        "deposit": 900000,
        "trackingStart": "2026-05-01",
        "openingBalance": -30000,
    });

    let terms: DraftLeaseTerms = serde_json::from_value(json).unwrap();

    assert_eq!(terms.tracking_start.as_deref(), Some("2026-05-01"));
    assert_eq!(terms.opening_balance, Some(-30_000));
    assert_eq!(terms.terms.unit_id, 3);
    assert_eq!(terms.terms.due_day, 15);
}

#[test]
fn draft_lease_terms_without_tracking_fields_read_as_none() {
    let json = serde_json::json!({
        "unitId": 3,
        "tenantIds": [4],
        "start": "2026-05-01",
        "end": "2027-04-30",
        "rent": 450000,
        "dueDay": 1,
        "deposit": 0,
    });

    let terms: DraftLeaseTerms = serde_json::from_value(json).unwrap();

    assert_eq!(terms.tracking_start, None);
    assert_eq!(terms.opening_balance, None);
}

#[test]
fn tracking_refusals_name_no_lease_and_other_billing_errors_stay_generic() {
    for (error, kind) in [
        (
            BillingError::TrackingStartBeforeTermStart,
            ErrorKind::TrackingStartBeforeTermStart,
        ),
        (
            BillingError::TrackingStartInFuture,
            ErrorKind::TrackingStartInFuture,
        ),
        (
            BillingError::TrackingStartAlreadySet,
            ErrorKind::TrackingStartAlreadySet,
        ),
    ] {
        assert_eq!(CommandError::from(AppError::from(error)).kind, kind);
    }

    for other in [
        BillingError::ZeroAdjustment,
        BillingError::OpeningBalanceNotFirst,
    ] {
        let mapped = CommandError::from(AppError::from(other));
        assert_eq!(mapped.kind, ErrorKind::Domain);
        assert_eq!(
            mapped.message,
            "the change breaks one of the rules for these records"
        );
    }
}
