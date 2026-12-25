use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::arrears::{get_arrears_in, ArrearsRowDto};
use rentbook_app_lib::commands::billing::write_off_lease_debt_in;
use rentbook_app_lib::commands::leases::{
    cancel_lease_in, draft_lease_in, end_lease_in, sign_lease_in, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::billing::domain::{EntryKind, LeaseLedger, LeaseTracking};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{FixedClock, LeaseId};
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const REASON: &str = "tenant left the country";
const RENT: i64 = 450_000;

fn today() -> Date {
    Date::from_calendar_date(2026, Month::May, 10).unwrap()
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

fn terms(session: &Session, label: &str, start: &str, end: &str) -> LeaseTerms {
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
    LeaseTerms {
        unit_id,
        tenant_ids: vec![tenant_id],
        start: start.into(),
        end: end.into(),
        rent: RENT,
        due_day: 1,
        deposit: 900_000,
        notice_days: None,
    }
}

fn signed_lease(session: &Session, label: &str, start: &str, end: &str) -> u64 {
    let id = draft_lease_in(session, terms(session, label, start, end)).unwrap();
    sign_lease_in(session, id).unwrap();
    id
}

struct Leases {
    ended: u64,
    cancelled: u64,
    active: u64,
}

impl Leases {
    fn ids(&self) -> [u64; 3] {
        [self.ended, self.cancelled, self.active]
    }
}

/// `ended` ran from April, was billed April and May (900.00 owed, nothing paid) and ended in
/// May; `cancelled` was cancelled before its June start and has no ledger; `active` has owed
/// March to May since March.
fn three_leases(session: &Session) -> Leases {
    let ended = signed_lease(session, "Flat A", "2026-04-01", "2027-03-31");
    let cancelled = signed_lease(session, "Flat B", "2026-06-01", "2027-05-31");
    let active = signed_lease(session, "Flat C", "2026-03-01", "2027-02-28");
    cancel_lease_in(session, cancelled).unwrap();
    relock(session);
    end_lease_in(session, ended, "2026-05-05").unwrap();
    Leases {
        ended,
        cancelled,
        active,
    }
}

type Stored = Vec<(Option<LeaseLedger>, Option<LeaseTracking>)>;

fn stored(session: &Session, ids: &[u64]) -> Stored {
    session
        .with_store(|store, _| {
            store
                .run(
                    |tx| {
                        let (_, ledgers, tracking) = tx.rent_posting();
                        let mut rows = Vec::new();
                        for &id in ids {
                            let lease_id = LeaseId::from_raw(id);
                            rows.push((ledgers.get(lease_id)?, tracking.get(lease_id)?));
                        }
                        Ok((rows, Vec::<()>::new()))
                    },
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn ledger(session: &Session, id: u64) -> LeaseLedger {
    stored(session, &[id]).remove(0).0.unwrap()
}

fn arrears_row(session: &Session, id: u64) -> Option<ArrearsRowDto> {
    get_arrears_in(session)
        .unwrap()
        .arrears
        .into_iter()
        .find(|row| row.lease_id == id)
}

fn arrears_outstanding(row: &ArrearsRowDto) -> Vec<(String, i64)> {
    row.overdue
        .iter()
        .map(|charge| (charge.period.clone(), charge.outstanding))
        .collect()
}

fn assert_refused_unchanged(
    session: &Session,
    leases: &Leases,
    lease_id: u64,
    amount: i64,
    reason: &str,
    kind: ErrorKind,
    message: &str,
) {
    let before = stored(session, &leases.ids());

    let refused = write_off_lease_debt_in(session, lease_id, amount, reason.into()).unwrap_err();

    assert_eq!(refused.kind, kind);
    assert_eq!(refused.message, message);
    assert_eq!(stored(session, &leases.ids()), before);
}

#[test]
fn a_partial_write_off_on_an_ended_lease_stores_one_dated_write_off_with_the_reason() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);
    let before = ledger(&session, leases.ended);
    assert_eq!(before.total_outstanding().unwrap().minor(), 2 * RENT);

    write_off_lease_debt_in(&session, leases.ended, 100_000, REASON.into()).unwrap();

    let after = ledger(&session, leases.ended);
    assert_eq!(after.entries().len(), before.entries().len() + 1);
    let added = after.entries().last().unwrap();
    assert_eq!(added.kind(), EntryKind::WriteOff);
    assert_eq!(added.note(), Some(REASON));
    assert_eq!(added.date(), today());
    // 900.00 owed - 100.00 written off = 800.00
    assert_eq!(after.total_outstanding().unwrap().minor(), 800_000);
    assert_eq!(after.credit().unwrap(), before.credit().unwrap());
    // The write-off pays the oldest charge first: April 450.00 - 100.00 = 350.00.
    assert_eq!(
        arrears_outstanding(&arrears_row(&session, leases.ended).unwrap()),
        vec![
            ("2026-04".to_owned(), 350_000),
            ("2026-05".to_owned(), RENT)
        ]
    );
}

#[test]
fn writing_off_everything_owed_drops_the_lease_from_arrears() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);
    assert!(arrears_row(&session, leases.ended).is_some());

    write_off_lease_debt_in(&session, leases.ended, 2 * RENT, REASON.into()).unwrap();

    assert_eq!(
        ledger(&session, leases.ended)
            .total_outstanding()
            .unwrap()
            .minor(),
        0
    );
    assert!(arrears_row(&session, leases.ended).is_none());
    assert!(arrears_row(&session, leases.active).is_some());
}

#[test]
fn a_lease_that_has_not_ended_is_refused_and_nothing_changes() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.active,
        100_000,
        REASON,
        ErrorKind::LeaseNotEnded,
        "debt can only be written off on an ended lease",
    );
}

#[test]
fn an_empty_reason_is_refused_and_nothing_changes() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.ended,
        100_000,
        "",
        ErrorKind::MissingWriteOffReason,
        "a write-off needs a reason",
    );
}

#[test]
fn a_whitespace_only_reason_is_refused_and_nothing_changes() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.ended,
        100_000,
        "  \t ",
        ErrorKind::MissingWriteOffReason,
        "a write-off needs a reason",
    );
}

#[test]
fn one_minor_unit_more_than_owed_is_refused_without_naming_amounts() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.ended,
        2 * RENT + 1,
        REASON,
        ErrorKind::WriteOffExceedsOwed,
        "that is more than this lease still owes",
    );
}

#[test]
fn an_ended_lease_with_no_ledger_has_no_open_charge_and_nothing_changes() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);
    assert_eq!(stored(&session, &[leases.cancelled]), vec![(None, None)]);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.cancelled,
        100_000,
        REASON,
        ErrorKind::NoOpenCharge,
        "this lease has no unpaid charge to write off",
    );
}

#[test]
fn a_zero_amount_still_maps_to_the_redacted_domain_refusal() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        leases.ended,
        0,
        REASON,
        ErrorKind::Domain,
        "the change breaks one of the rules for these records",
    );
}

#[test]
fn an_unknown_lease_is_refused_as_domain_without_naming_the_id() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let leases = three_leases(&session);

    assert_refused_unchanged(
        &session,
        &leases,
        99,
        100_000,
        REASON,
        ErrorKind::Domain,
        "that lease is not on record",
    );
}
