use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::billing::{
    add_lease_adjustment_in, get_lease_ledger_in, record_payment_in, reverse_ledger_entry_in,
    set_tracking_start_in, LedgerLineDto,
};
use rentbook_app_lib::commands::leases::{draft_lease_in, sign_lease_in, LeaseTerms};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::billing::domain::{LeaseLedger, LeaseTracking};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{Currency, FixedClock, LeaseId};
use rentbook_store::migrations;
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const BEFORE_TRACKING_MIGRATION: usize = 5;
const TODAY: &str = "2026-05-10";
const TOMORROW: &str = "2026-05-11";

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
        due_day: 1,
        deposit: 900_000,
        notice_days: None,
    }
}

/// A lease running since March, billed for March to May and nothing paid yet.
fn billed_lease(session: &Session) -> u64 {
    let at = fixture(session, "Flat A");
    let id = draft_lease_in(session, terms(&at, "2026-03-01", "2027-02-28")).unwrap();
    sign_lease_in(session, id).unwrap();
    relock(session);
    id
}

fn stored(session: &Session, id: u64) -> (Option<LeaseLedger>, Option<LeaseTracking>) {
    session
        .with_store(|store, _| {
            store
                .run(
                    |tx| {
                        let (_, ledgers, tracking) = tx.rent_posting();
                        let lease_id = LeaseId::from_raw(id);
                        let stored = (ledgers.get(lease_id)?, tracking.get(lease_id)?);
                        Ok((stored, Vec::<()>::new()))
                    },
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap()
}

fn refusal(result: Result<(), CommandError>) -> CommandError {
    result.unwrap_err()
}

fn refused(kind: ErrorKind, message: &str) -> CommandError {
    CommandError {
        kind,
        ..CommandError::validation(message)
    }
}

fn line(entry_id: u64, kind: &str, date: &str, amount: i64, running_balance: i64) -> LedgerLineDto {
    LedgerLineDto {
        entry_id: Some(entry_id),
        kind: kind.into(),
        date: date.into(),
        period: None,
        amount,
        payer: None,
        pending: false,
        reversed: false,
        can_undo: false,
        note: None,
        running_balance,
    }
}

fn undone(line: &LedgerLineDto) -> LedgerLineDto {
    LedgerLineDto {
        reversed: true,
        can_undo: false,
        ..line.clone()
    }
}

#[test]
fn an_adjustment_reads_back_after_unlocking_with_its_trimmed_note() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let mut expected = get_lease_ledger_in(&session, id).unwrap();

    add_lease_adjustment_in(
        &session,
        id,
        true,
        25_000,
        "2026-04-20",
        "  Invented broken window ",
    )
    .unwrap();
    relock(&session);

    expected.lines.push(LedgerLineDto {
        can_undo: true,
        note: Some("Invented broken window".into()),
        ..line(4, "Adjustment", "2026-04-20", 25_000, 1_375_000)
    });
    expected.closing_balance = 1_375_000;
    assert_eq!(get_lease_ledger_in(&session, id).unwrap(), expected);
}

#[test]
fn owes_more_raises_the_closing_balance_and_owes_less_lowers_it_by_the_same_amount() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let closing = || get_lease_ledger_in(&session, id).unwrap().closing_balance;
    let before = closing();

    add_lease_adjustment_in(&session, id, true, 25_000, TODAY, "Invented fee").unwrap();
    assert_eq!(closing(), before + 25_000);

    add_lease_adjustment_in(&session, id, false, 25_000, TODAY, "Invented fee waived").unwrap();
    assert_eq!(closing(), before);
}

#[test]
fn inv_b21_each_allowed_kind_reads_back_undone_after_unlocking() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    record_payment_in(
        &session,
        id,
        200_000,
        "2026-03-05",
        Some("Invented Payer".into()),
    )
    .unwrap();
    add_lease_adjustment_in(&session, id, false, 30_000, "2026-04-20", "Invented repair").unwrap();
    let mut expected = get_lease_ledger_in(&session, id).unwrap();

    for (kind, reversal_amount) in [
        ("Payment", 200_000),
        ("RentCharge", -450_000),
        ("Adjustment", 30_000),
    ] {
        let at = expected
            .lines
            .iter()
            .position(|line| line.kind == kind)
            .unwrap();
        assert!(expected.lines[at].can_undo, "{kind}");
        let entry_id = expected.lines[at].entry_id.unwrap();

        reverse_ledger_entry_in(&session, id, entry_id).unwrap();
        relock(&session);

        expected.lines[at] = undone(&expected.lines[at]);
        expected.closing_balance += reversal_amount;
        let shown = get_lease_ledger_in(&session, id).unwrap();
        expected.lines.push(line(
            expected.lines.len() as u64 + 1,
            "Reversal",
            TODAY,
            reversal_amount,
            expected.closing_balance,
        ));
        assert_eq!(shown, expected, "{kind}");
    }
}

#[test]
fn an_undo_that_is_not_allowed_is_refused_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    reverse_ledger_entry_in(&session, id, 1).unwrap();
    let before = stored(&session, id);

    for (entry_id, message) in [
        (1, "this ledger line has already been undone"),
        (
            4,
            "only a payment, a rent charge or an adjustment can be undone",
        ),
        (731, "that ledger line is not on record"),
    ] {
        assert_eq!(
            refusal(reverse_ledger_entry_in(&session, id, entry_id)),
            refused(ErrorKind::Domain, message)
        );
    }
    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_bad_adjustment_is_refused_and_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let before = stored(&session, id);

    for (amount, date, note, message) in [
        (
            10_000,
            "2026-5-01",
            "Invented fee",
            "enter each date as YYYY-MM-DD",
        ),
        (
            10_000,
            TOMORROW,
            "Invented fee",
            "an adjustment cannot be dated after today",
        ),
        (
            0,
            TODAY,
            "Invented fee",
            "an adjustment must be more than zero",
        ),
        (
            -10_000,
            TODAY,
            "Invented fee",
            "an adjustment must be more than zero",
        ),
        (
            10_000,
            TODAY,
            "   ",
            "an adjustment needs a note saying why it was made",
        ),
    ] {
        for owes_more in [true, false] {
            assert_eq!(
                refusal(add_lease_adjustment_in(
                    &session, id, owes_more, amount, date, note
                )),
                refused(ErrorKind::Validation, message)
            );
        }
    }
    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_refused_adjustment_keeps_the_pending_opening_balance() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    set_tracking_start_in(&session, 1, "2026-04-01", Some(30_000)).unwrap();
    let pending = stored(&session, 1);
    assert!(matches!(
        pending,
        (None, Some(LeaseTracking::Pending { .. }))
    ));
    let view = get_lease_ledger_in(&session, 1).unwrap();
    assert_eq!(view.lines.len(), 1);
    assert_eq!(view.lines[0].entry_id, None);
    assert!(!view.lines[0].can_undo);

    assert_eq!(
        refusal(add_lease_adjustment_in(
            &session, 1, true, 10_000, TODAY, " "
        )),
        refused(
            ErrorKind::Validation,
            "an adjustment needs a note saying why it was made"
        )
    );
    assert_eq!(stored(&session, 1), pending);
    assert_eq!(
        refusal(add_lease_adjustment_in(
            &session,
            1,
            true,
            10_000,
            "2026-03-31",
            "Invented fee"
        )),
        refused(
            ErrorKind::PaymentBeforeTrackingStart,
            "the date cannot be before the lease's tracking start"
        )
    );
    assert_eq!(stored(&session, 1), pending);
}

#[test]
fn inv_b22_held_and_unbilled_leases_refuse_adjustments() {
    let old_dir = TempDir::new().unwrap();
    let held = old_vault_session(old_dir.path());
    assert_eq!(
        refusal(add_lease_adjustment_in(
            &held,
            1,
            true,
            10_000,
            TODAY,
            "Invented fee"
        )),
        refused(
            ErrorKind::LeaseNeedsTrackingStart,
            "this lease needs a tracking start before its ledger can be changed"
        )
    );
    assert_eq!(stored(&held, 1), (None, Some(LeaseTracking::Held)));

    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let signed = draft_lease_in(&session, terms(&at, "2026-06-01", "2027-05-31")).unwrap();
    sign_lease_in(&session, signed).unwrap();
    assert_eq!(
        refusal(add_lease_adjustment_in(
            &session,
            signed,
            true,
            10_000,
            TODAY,
            "Invented fee"
        )),
        refused(
            ErrorKind::LeaseNotBilledYet,
            "the ledger can be changed once the lease has started"
        )
    );
    assert_eq!(stored(&session, signed).0, None);
}

#[test]
fn both_corrections_refuse_an_unknown_lease_and_a_locked_vault() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let unknown = refused(ErrorKind::Domain, "that lease is not on record");

    assert_eq!(
        refusal(add_lease_adjustment_in(
            &session,
            731,
            true,
            10_000,
            TODAY,
            "Invented fee"
        )),
        unknown
    );
    assert_eq!(refusal(reverse_ledger_entry_in(&session, 731, 1)), unknown);

    session.lock().unwrap();
    assert_eq!(
        refusal(add_lease_adjustment_in(
            &session,
            id,
            true,
            10_000,
            TODAY,
            "Invented fee"
        ))
        .kind,
        ErrorKind::Locked
    );
    assert_eq!(
        refusal(reverse_ledger_entry_in(&session, id, 1)).kind,
        ErrorKind::Locked
    );
}
