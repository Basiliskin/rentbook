use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::arrears::get_arrears_in;
use rentbook_app_lib::commands::billing::{
    get_lease_deposit_in, get_lease_ledger_in, record_deposit_hold_in, record_payment_in,
    reverse_deposit_hold_in, DepositEntryDto, DepositViewDto,
};
use rentbook_app_lib::commands::leases::{
    cancel_lease_in, draft_lease_in, sign_lease_in, LeaseTerms,
};
use rentbook_app_lib::commands::overview::get_overview_summary_in;
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const AGREED: i64 = 900_000;
const TODAY: &str = "2026-05-10";
const TOMORROW: &str = "2026-05-11";

fn today() -> Date {
    Date::from_calendar_date(2026, Month::May, 10).unwrap()
}

fn set_up(dir: &Path) -> Session {
    let session = Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(today()));
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn relock(session: &Session) {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
}

fn draft(session: &Session, label: &str, start: &str, end: &str) -> u64 {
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
    draft_lease_in(
        session,
        LeaseTerms {
            unit_id,
            tenant_ids: vec![tenant_id],
            start: start.into(),
            end: end.into(),
            rent: 450_000,
            due_day: 1,
            deposit: AGREED,
            notice_days: None,
        },
    )
    .unwrap()
}

/// Running since March and billed for March to May.
fn active_lease(session: &Session) -> u64 {
    let id = draft(session, "Flat A", "2026-03-01", "2027-02-28");
    sign_lease_in(session, id).unwrap();
    relock(session);
    id
}

fn signed_lease(session: &Session) -> u64 {
    let id = draft(session, "Flat B", "2026-06-01", "2027-05-31");
    sign_lease_in(session, id).unwrap();
    id
}

fn cancelled_lease(session: &Session) -> u64 {
    let id = draft(session, "Flat C", "2026-07-01", "2027-06-30");
    sign_lease_in(session, id).unwrap();
    cancel_lease_in(session, id).unwrap();
    id
}

fn hold(id: u64, amount: i64, date: &str, reversed: bool) -> DepositEntryDto {
    DepositEntryDto {
        id,
        kind: "Hold".into(),
        amount: Some(amount),
        date: date.into(),
        reversed,
        reverses: None,
    }
}

fn reversal(id: u64, reverses: u64, date: &str) -> DepositEntryDto {
    DepositEntryDto {
        id,
        kind: "HoldReversal".into(),
        amount: None,
        date: date.into(),
        reversed: false,
        reverses: Some(reverses),
    }
}

fn view(held: i64, entries: Vec<DepositEntryDto>) -> DepositViewDto {
    DepositViewDto {
        currency: "ILS".into(),
        agreed: AGREED,
        held,
        still_to_come: AGREED - held,
        entries,
    }
}

fn refusal<T: std::fmt::Debug>(result: Result<T, CommandError>) -> (ErrorKind, String) {
    let refused = result.unwrap_err();
    assert!(
        !refused.message.chars().any(|c| c.is_ascii_digit()),
        "{refused:?} names an id"
    );
    for word in ["security", "guarantee", "income"] {
        assert!(!refused.message.contains(word), "{refused:?}");
    }
    (refused.kind, refused.message)
}

fn refused(kind: ErrorKind, message: &str) -> (ErrorKind, String) {
    (kind, message.to_owned())
}

#[test]
fn a_lease_with_no_deposit_received_shows_the_whole_agreed_deposit_still_to_come() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);

    let shown = get_lease_deposit_in(&session, id).unwrap();

    assert_eq!(shown, view(0, Vec::new()));
    assert_eq!(
        serde_json::to_string(&shown).unwrap(),
        r#"{"currency":"ILS","agreed":900000,"held":0,"stillToCome":900000,"entries":[]}"#
    );
}

#[test]
fn holds_are_accepted_on_signed_active_and_cancelled_leases_and_kept_after_relock() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let active = active_lease(&session);
    let signed = signed_lease(&session);
    let cancelled = cancelled_lease(&session);

    for id in [active, signed, cancelled] {
        let recorded = record_deposit_hold_in(&session, id, 300_000, "2026-05-01").unwrap();
        assert_eq!(
            recorded,
            view(300_000, vec![hold(1, 300_000, "2026-05-01", false)])
        );
    }
    relock(&session);

    for id in [active, signed, cancelled] {
        assert_eq!(
            get_lease_deposit_in(&session, id).unwrap().held,
            300_000,
            "{id}"
        );
    }
}

#[test]
fn a_hold_on_a_draft_lease_is_refused_and_nothing_is_stored() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = draft(&session, "Flat D", "2026-06-01", "2027-05-31");

    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 100_000, TODAY)),
        refused(
            ErrorKind::Domain,
            "a deposit can be recorded once the lease is signed"
        )
    );
    assert_eq!(
        get_lease_deposit_in(&session, id).unwrap(),
        view(0, Vec::new())
    );
}

#[test]
fn a_hold_over_the_deposit_still_to_come_is_refused_and_the_rest_fits_exactly() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);
    record_deposit_hold_in(&session, id, 600_000, TODAY).unwrap();

    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 300_001, TODAY)),
        refused(
            ErrorKind::Domain,
            "that is more than the agreed deposit still to come"
        )
    );
    let full = record_deposit_hold_in(&session, id, 300_000, TODAY).unwrap();
    assert_eq!((full.held, full.still_to_come), (AGREED, 0));
}

#[test]
fn a_hold_dated_today_is_accepted_and_one_dated_tomorrow_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);

    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 100_000, TOMORROW)),
        refused(
            ErrorKind::Validation,
            "the received date cannot be after today"
        )
    );
    let recorded = record_deposit_hold_in(&session, id, 100_000, TODAY).unwrap();
    assert_eq!(recorded.entries, vec![hold(1, 100_000, TODAY, false)]);
}

#[test]
fn a_blank_or_malformed_date_and_a_zero_amount_are_refused_as_validation() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);
    let bad_date = refused(ErrorKind::Validation, "enter each date as YYYY-MM-DD");

    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 100_000, "")),
        bad_date
    );
    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 100_000, "10/05/2026")),
        bad_date
    );
    assert_eq!(
        refusal(record_deposit_hold_in(&session, id, 0, TODAY)),
        refused(
            ErrorKind::Validation,
            "a deposit amount must be more than zero"
        )
    );
    assert_eq!(get_lease_deposit_in(&session, id).unwrap().held, 0);
}

#[test]
fn an_undone_hold_stays_listed_beside_its_reversal_and_cannot_be_undone_twice() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);
    record_deposit_hold_in(&session, id, 400_000, "2026-05-02").unwrap();

    let undone = reverse_deposit_hold_in(&session, id, 1).unwrap();

    let listed = view(
        0,
        vec![hold(1, 400_000, "2026-05-02", true), reversal(2, 1, TODAY)],
    );
    assert_eq!(undone, listed);
    assert_eq!(get_lease_deposit_in(&session, id).unwrap(), listed);
    assert_eq!(
        refusal(reverse_deposit_hold_in(&session, id, 1)),
        refused(ErrorKind::Domain, "this deposit has already been undone")
    );
    assert_eq!(
        refusal(reverse_deposit_hold_in(&session, id, 2)),
        refused(
            ErrorKind::Domain,
            "undoing a deposit cannot itself be undone"
        )
    );
    assert_eq!(
        refusal(reverse_deposit_hold_in(&session, id, 9)),
        refused(ErrorKind::Domain, "that deposit is not on record")
    );
    assert_eq!(get_lease_deposit_in(&session, id).unwrap(), listed);
}

#[test]
fn a_hold_and_its_undo_change_no_rent_figure() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = active_lease(&session);
    record_payment_in(&session, id, 200_000, "2026-03-05", None).unwrap();
    let ledger = get_lease_ledger_in(&session, id).unwrap();
    let arrears = get_arrears_in(&session).unwrap();
    let overview = get_overview_summary_in(&session).unwrap();

    record_deposit_hold_in(&session, id, AGREED, TODAY).unwrap();
    let after_hold = (
        get_lease_ledger_in(&session, id).unwrap(),
        get_arrears_in(&session).unwrap(),
        get_overview_summary_in(&session).unwrap(),
    );
    reverse_deposit_hold_in(&session, id, 1).unwrap();
    let after_undo = (
        get_lease_ledger_in(&session, id).unwrap(),
        get_arrears_in(&session).unwrap(),
        get_overview_summary_in(&session).unwrap(),
    );

    let before = (ledger, arrears, overview);
    assert_eq!(after_hold, before);
    assert_eq!(after_undo, before);
}

#[test]
fn an_unknown_lease_is_refused_by_every_deposit_command_without_naming_the_id() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let unknown = refused(ErrorKind::Domain, "that lease is not on record");

    assert_eq!(refusal(get_lease_deposit_in(&session, 42)), unknown);
    assert_eq!(
        refusal(record_deposit_hold_in(&session, 42, 100_000, TODAY)),
        unknown
    );
    assert_eq!(refusal(reverse_deposit_hold_in(&session, 42, 1)), unknown);
}

#[test]
fn deposit_commands_refuse_while_locked() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = signed_lease(&session);
    session.lock().unwrap();

    assert_eq!(
        get_lease_deposit_in(&session, id).unwrap_err().kind,
        ErrorKind::Locked
    );
    assert_eq!(
        record_deposit_hold_in(&session, id, 100_000, TODAY)
            .unwrap_err()
            .kind,
        ErrorKind::Locked
    );
    assert_eq!(
        reverse_deposit_hold_in(&session, id, 1).unwrap_err().kind,
        ErrorKind::Locked
    );
}
