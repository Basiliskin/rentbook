use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::billing::{
    get_lease_ledger_in, post_due_rent_in, preview_payment_in, record_payment_in,
    set_tracking_start_in, LedgerLineDto, LedgerViewDto, PaymentAllocationDto, PaymentSplitDto,
};
use rentbook_app_lib::commands::leases::{
    discard_lease_in, draft_lease_in, sign_lease_in, DraftLeaseTerms, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::add_tenant_in;
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::application::AppError;
use rentbook_core::billing::domain::{BillingError, EntryKind, LeaseLedger, LeaseTracking};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{Currency, FixedClock, LeaseId, Money, MoneyError};
use rentbook_store::migrations;
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params};
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const BEFORE_TRACKING_MIGRATION: usize = 5;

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

fn tracked(terms: LeaseTerms, start: &str, balance: i64) -> DraftLeaseTerms {
    DraftLeaseTerms {
        terms,
        tracking_start: Some(start.into()),
        opening_balance: Some(balance),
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

fn kinds(session: &Session, id: u64) -> Vec<EntryKind> {
    stored(session, id)
        .0
        .unwrap()
        .entries()
        .iter()
        .map(|entry| entry.kind())
        .collect()
}

fn allocation(charge_id: u64, period: Option<&str>, amount: i64) -> PaymentAllocationDto {
    PaymentAllocationDto {
        charge_id,
        period: period.map(str::to_owned),
        amount,
    }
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
fn preview_and_record_split_a_payment_oldest_charge_first_with_the_rest_as_credit() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    record_payment_in(&session, id, 200_000, "2026-03-05", None).unwrap();

    let previewed = preview_payment_in(&session, id, 1_200_000, "2026-05-10").unwrap();
    let saved = record_payment_in(&session, id, 1_200_000, "2026-05-10", None).unwrap();

    assert_eq!(previewed, saved);
    assert_eq!(
        saved,
        PaymentSplitDto {
            allocations: vec![
                allocation(1, Some("2026-03"), 250_000),
                allocation(2, Some("2026-04"), 450_000),
                allocation(3, Some("2026-05"), 450_000),
            ],
            credit: 50_000,
        }
    );

    let with_credit = preview_payment_in(&session, id, 10_000, "2026-05-10").unwrap();
    assert_eq!(
        with_credit,
        record_payment_in(&session, id, 10_000, "2026-05-10", None).unwrap()
    );
    assert_eq!(with_credit.allocations, []);
    assert_eq!(with_credit.credit, 10_000);
}

#[test]
fn a_preview_changes_nothing_stored() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    record_payment_in(&session, id, 200_000, "2026-03-05", None).unwrap();
    let before = stored(&session, id);

    preview_payment_in(&session, id, 500_000, "2026-05-10").unwrap();

    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_preview_leaves_a_pending_opening_balance_pending() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    set_tracking_start_in(&session, 1, "2026-04-01", Some(30_000)).unwrap();
    let pending = stored(&session, 1);

    let previewed = preview_payment_in(&session, 1, 10_000, "2026-04-05").unwrap();

    assert_eq!(previewed.allocations, [allocation(1, None, 10_000)]);
    assert_eq!(stored(&session, 1), pending);
    assert!(matches!(
        pending,
        (None, Some(LeaseTracking::Pending { .. }))
    ));
}

#[test]
fn inv_b10_a_payment_before_posting_writes_the_opening_balance_first_and_posting_follows() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    set_tracking_start_in(&session, 1, "2026-04-01", Some(30_000)).unwrap();

    let split = record_payment_in(&session, 1, 10_000, "2026-04-05", None).unwrap();

    assert_eq!(
        kinds(&session, 1),
        [EntryKind::OpeningBalance, EntryKind::Payment]
    );
    assert_eq!(stored(&session, 1).1, None);
    assert_eq!(
        serde_json::to_value(&split).unwrap(),
        serde_json::json!({
            "allocations": [{ "chargeId": 1, "period": null, "amount": 10_000 }],
            "credit": 0,
        })
    );

    post_due_rent_in(&session).unwrap();
    let kinds = kinds(&session, 1);
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EntryKind::OpeningBalance)
            .count(),
        1
    );
    assert_eq!(
        kinds,
        [
            EntryKind::OpeningBalance,
            EntryKind::Payment,
            EntryKind::RentCharge,
            EntryKind::RentCharge,
        ]
    );
}

#[test]
fn inv_b12_a_held_lease_refuses_payments() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());

    assert_eq!(
        refusal(preview_payment_in(&session, 1, 10_000, "2026-05-01")).kind,
        ErrorKind::LeaseNeedsTrackingStart
    );
    assert_eq!(
        refusal(record_payment_in(&session, 1, 10_000, "2026-05-01", None)).kind,
        ErrorKind::LeaseNeedsTrackingStart
    );
    assert_eq!(stored(&session, 1), (None, Some(LeaseTracking::Held)));
}

#[test]
fn inv_b12_draft_and_signed_leases_refuse_payments_and_write_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let draft_at = fixture(&session, "Flat A");
    let draft = draft_lease_in(
        &session,
        tracked(
            terms(&draft_at, "2026-03-01", "2027-02-28"),
            "2026-04-01",
            30_000,
        ),
    )
    .unwrap();
    let signed_at = fixture(&session, "Flat B");
    let signed = draft_lease_in(&session, terms(&signed_at, "2026-06-01", "2027-05-31")).unwrap();
    sign_lease_in(&session, signed).unwrap();

    for id in [draft, signed] {
        assert_eq!(
            refusal(preview_payment_in(&session, id, 10_000, "2026-05-01")).kind,
            ErrorKind::LeaseNotBilledYet
        );
        assert_eq!(
            refusal(record_payment_in(&session, id, 10_000, "2026-05-01", None)).kind,
            ErrorKind::LeaseNotBilledYet
        );
        assert_eq!(stored(&session, id).0, None);
    }
    assert!(matches!(
        stored(&session, draft).1,
        Some(LeaseTracking::Pending { .. })
    ));
}

#[test]
fn inv_b12_a_new_draft_reusing_a_discarded_id_inherits_nothing_and_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let first = fixture(&session, "Flat A");
    let discarded = draft_lease_in(
        &session,
        tracked(
            terms(&first, "2026-03-01", "2027-02-28"),
            "2026-04-01",
            30_000,
        ),
    )
    .unwrap();
    discard_lease_in(&session, discarded).unwrap();
    let second = fixture(&session, "Flat B");
    let reused = draft_lease_in(&session, terms(&second, "2026-03-01", "2027-02-28")).unwrap();

    assert_eq!(reused, discarded);
    assert_eq!(
        refusal(record_payment_in(
            &session,
            reused,
            10_000,
            "2026-05-01",
            None
        ))
        .kind,
        ErrorKind::LeaseNotBilledYet
    );
    assert_eq!(stored(&session, reused), (None, None));
}

#[test]
fn a_payment_dated_before_the_tracking_start_is_refused_without_the_core_text() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let id = draft_lease_in(
        &session,
        tracked(terms(&at, "2026-03-01", "2027-02-28"), "2026-04-01", 0),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    relock(&session);
    let before = stored(&session, id);

    let refused = refusal(record_payment_in(&session, id, 10_000, "2026-03-31", None));

    assert_eq!(refused.kind, ErrorKind::PaymentBeforeTrackingStart);
    assert!(!refused.message.contains("opening balance dated"));
    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_zero_or_negative_payment_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let before = stored(&session, id);

    for amount in [0, -10_000] {
        assert_eq!(
            refusal(preview_payment_in(&session, id, amount, "2026-05-01")).kind,
            ErrorKind::NonPositivePayment
        );
        assert_eq!(
            refusal(record_payment_in(&session, id, amount, "2026-05-01", None)).kind,
            ErrorKind::NonPositivePayment
        );
    }
    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_bad_date_is_refused_as_validation() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);

    assert_eq!(
        refusal(record_payment_in(&session, id, 10_000, "2026-5-01", None)),
        CommandError::validation("enter each date as YYYY-MM-DD")
    );
}

#[test]
fn paid_by_is_stored_as_the_payer_and_blank_means_none() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);

    record_payment_in(
        &session,
        id,
        10_000,
        "2026-05-01",
        Some("  Invented Payer ".into()),
    )
    .unwrap();
    record_payment_in(&session, id, 10_000, "2026-05-02", Some("   ".into())).unwrap();

    let ledger = stored(&session, id).0.unwrap();
    let payers: Vec<Option<&str>> = ledger
        .entries()
        .iter()
        .filter(|entry| entry.kind() == EntryKind::Payment)
        .map(|entry| entry.payer())
        .collect();
    assert_eq!(payers, [Some("Invented Payer"), None]);
}

#[test]
fn payment_refusals_map_by_variant_and_other_billing_errors_stay_generic() {
    let zero = Money::zero(ils());
    let opening = today();
    for (error, kind) in [
        (
            BillingError::LeaseNeedsTrackingStart,
            ErrorKind::LeaseNeedsTrackingStart,
        ),
        (
            BillingError::DatedBeforeOpeningBalance {
                date: opening.previous_day().unwrap(),
                opening,
            },
            ErrorKind::PaymentBeforeTrackingStart,
        ),
        (
            BillingError::NonPositivePayment(zero),
            ErrorKind::NonPositivePayment,
        ),
        (
            BillingError::LeaseNotBilledYet,
            ErrorKind::LeaseNotBilledYet,
        ),
    ] {
        assert_eq!(CommandError::from(AppError::from(error)).kind, kind);
    }

    let usd = Currency::new("USD").unwrap();
    let mismatch = BillingError::from(MoneyError::CurrencyMismatch {
        expected: ils(),
        found: usd,
    });
    assert_eq!(
        CommandError::from(AppError::from(mismatch)).kind,
        ErrorKind::Domain
    );
}

fn ledger_line(
    entry_id: u64,
    kind: &str,
    date: &str,
    period: Option<&str>,
    amount: i64,
    running_balance: i64,
) -> LedgerLineDto {
    LedgerLineDto {
        entry_id: Some(entry_id),
        kind: kind.into(),
        date: date.into(),
        period: period.map(str::to_owned),
        amount,
        payer: None,
        pending: false,
        reversed: false,
        can_undo: matches!(kind, "RentCharge" | "Payment"),
        note: None,
        running_balance,
    }
}

#[test]
fn the_ledger_shows_each_line_with_the_balance_after_it_down_to_credit() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    record_payment_in(&session, id, 200_000, "2026-03-05", None).unwrap();

    let partly_paid = get_lease_ledger_in(&session, id).unwrap();

    assert_eq!(
        partly_paid,
        LedgerViewDto {
            lines: vec![
                ledger_line(
                    1,
                    "RentCharge",
                    "2026-03-01",
                    Some("2026-03"),
                    450_000,
                    450_000
                ),
                ledger_line(
                    2,
                    "RentCharge",
                    "2026-04-01",
                    Some("2026-04"),
                    450_000,
                    900_000
                ),
                ledger_line(
                    3,
                    "RentCharge",
                    "2026-05-01",
                    Some("2026-05"),
                    450_000,
                    1_350_000
                ),
                ledger_line(4, "Payment", "2026-03-05", None, -200_000, 1_150_000),
            ],
            closing_balance: 1_150_000,
        }
    );

    record_payment_in(
        &session,
        id,
        1_200_000,
        "2026-05-10",
        Some("Invented Payer".into()),
    )
    .unwrap();
    let overpaid = get_lease_ledger_in(&session, id).unwrap();

    assert_eq!(
        overpaid.lines.last(),
        Some(&LedgerLineDto {
            payer: Some("Invented Payer".into()),
            ..ledger_line(5, "Payment", "2026-05-10", None, -1_200_000, -50_000)
        })
    );
    assert_eq!(overpaid.closing_balance, -50_000);
}

#[test]
fn the_ledger_serializes_with_camel_case_keys_and_null_for_no_value() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    record_payment_in(&session, id, 200_000, "2026-03-05", None).unwrap();

    let json = serde_json::to_value(get_lease_ledger_in(&session, id).unwrap()).unwrap();

    assert_eq!(json["closingBalance"], 1_150_000);
    assert_eq!(
        json["lines"][3],
        serde_json::json!({
            "entryId": 4,
            "kind": "Payment",
            "date": "2026-03-05",
            "period": null,
            "amount": -200_000,
            "payer": null,
            "pending": false,
            "reversed": false,
            "canUndo": true,
            "note": null,
            "runningBalance": 1_150_000,
        })
    );
}

#[test]
fn a_two_year_old_lease_entered_at_zero_shows_no_past_rent() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let at = fixture(&session, "Flat A");
    let id = draft_lease_in(
        &session,
        tracked(terms(&at, "2024-05-01", "2027-04-30"), "2026-05-01", 0),
    )
    .unwrap();
    sign_lease_in(&session, id).unwrap();
    relock(&session);

    let view = get_lease_ledger_in(&session, id).unwrap();

    assert_eq!(
        view.lines,
        [
            ledger_line(1, "OpeningBalance", "2026-05-01", None, 0, 0),
            ledger_line(
                2,
                "RentCharge",
                "2026-05-01",
                Some("2026-05"),
                450_000,
                450_000
            ),
        ]
    );
    record_payment_in(&session, id, 450_000, "2026-05-10", None).unwrap();
    assert_eq!(
        get_lease_ledger_in(&session, id).unwrap().closing_balance,
        0
    );
}

#[test]
fn inv_b13_a_pending_opening_balance_is_one_pending_first_line_and_reading_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    set_tracking_start_in(&session, 1, "2026-04-01", Some(30_000)).unwrap();
    let before = stored(&session, 1);

    let view = get_lease_ledger_in(&session, 1).unwrap();

    assert_eq!(
        view,
        LedgerViewDto {
            lines: vec![LedgerLineDto {
                entry_id: None,
                pending: true,
                ..ledger_line(1, "OpeningBalance", "2026-04-01", None, 30_000, 30_000)
            }],
            closing_balance: 30_000,
        }
    );
    assert_eq!(stored(&session, 1), before);
    assert!(matches!(
        before,
        (None, Some(LeaseTracking::Pending { .. }))
    ));
}

#[test]
fn inv_b13_reading_a_billed_ledger_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let id = billed_lease(&session);
    let before = stored(&session, id);

    get_lease_ledger_in(&session, id).unwrap();

    assert_eq!(stored(&session, id), before);
}

#[test]
fn a_new_draft_reusing_a_discarded_id_shows_an_empty_ledger() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());
    let first = fixture(&session, "Flat A");
    let discarded = draft_lease_in(
        &session,
        tracked(
            terms(&first, "2026-03-01", "2027-02-28"),
            "2026-04-01",
            30_000,
        ),
    )
    .unwrap();
    assert_eq!(
        get_lease_ledger_in(&session, discarded)
            .unwrap()
            .lines
            .len(),
        1
    );
    discard_lease_in(&session, discarded).unwrap();
    let second = fixture(&session, "Flat B");
    let reused = draft_lease_in(&session, terms(&second, "2026-03-01", "2027-02-28")).unwrap();

    assert_eq!(reused, discarded);
    assert_eq!(
        get_lease_ledger_in(&session, reused).unwrap(),
        LedgerViewDto {
            lines: vec![],
            closing_balance: 0,
        }
    );
}

#[test]
fn an_unknown_lease_ledger_is_refused_as_domain_without_naming_the_id() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());

    assert_eq!(
        refusal(get_lease_ledger_in(&session, 999)).kind,
        ErrorKind::Domain
    );
}
