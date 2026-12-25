use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::arrears::get_arrears_in;
use rentbook_app_lib::commands::billing::{record_payment_in, set_tracking_start_in};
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
use serde_json::json;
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

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

/// A vault last opened before lease tracking existed, holding one Active lease (id 1) since
/// March, due on the 1st.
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

fn relock(session: &Session) {
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
}

fn terms(session: &Session, label: &str) -> LeaseTerms {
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
        start: "2026-03-01".into(),
        end: "2027-02-28".into(),
        rent: 450_000,
        due_day: 1,
        deposit: 900_000,
        notice_days: None,
    }
}

/// A signed lease running since March, billed for March to May once the vault is reopened.
fn signed_lease(session: &Session, label: &str) -> u64 {
    let id = draft_lease_in(session, terms(session, label)).unwrap();
    sign_lease_in(session, id).unwrap();
    id
}

/// On an old vault: lease 1 owes a 300.00 opening balance from before its April tracking
/// start, still Pending; lease 2 owes March (part paid), April and May; lease 3 overpaid into
/// credit. Tracking starts after the reopen, as unlock posting would enter the balance.
fn three_leases(session: &Session) -> (u64, u64, u64) {
    let owing = signed_lease(session, "Flat A");
    let in_credit = signed_lease(session, "Flat B");
    relock(session);
    record_payment_in(session, owing, 200_000, "2026-03-05", None).unwrap();
    record_payment_in(session, in_credit, 1_400_000, "2026-05-10", None).unwrap();
    set_tracking_start_in(session, 1, "2026-04-01", Some(30_000)).unwrap();
    (1, owing, in_credit)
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

#[test]
fn arrears_serializes_overdue_pending_and_credit_rows_with_camel_case_keys() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    let (pending, owing, in_credit) = three_leases(&session);

    let json = serde_json::to_value(get_arrears_in(&session).unwrap()).unwrap();

    assert_eq!(
        json,
        json!({
            "currency": "ILS",
            "arrears": [
                {
                    "leaseId": pending,
                    "overdue": [
                        { "chargeId": null, "pending": true, "period": "2026-03",
                          "outstanding": 30_000, "agingDays": 70 },
                    ],
                },
                {
                    "leaseId": owing,
                    "overdue": [
                        { "chargeId": 1, "pending": false, "period": "2026-03",
                          "outstanding": 250_000, "agingDays": 70 },
                        { "chargeId": 2, "pending": false, "period": "2026-04",
                          "outstanding": 450_000, "agingDays": 39 },
                        { "chargeId": 3, "pending": false, "period": "2026-05",
                          "outstanding": 450_000, "agingDays": 9 },
                    ],
                },
            ],
            "inCredit": [{ "leaseId": in_credit, "credit": 50_000 }],
        })
    );
}

#[test]
fn an_empty_vault_has_no_arrears_and_no_credit() {
    let dir = TempDir::new().unwrap();
    let session = set_up(dir.path());

    let json = serde_json::to_value(get_arrears_in(&session).unwrap()).unwrap();

    assert_eq!(
        json,
        json!({ "currency": "ILS", "arrears": [], "inCredit": [] })
    );
}

#[test]
fn reading_arrears_twice_leaves_ledgers_and_pending_records_unchanged() {
    let dir = TempDir::new().unwrap();
    let session = old_vault_session(dir.path());
    let (pending, owing, in_credit) = three_leases(&session);
    let ids = [pending, owing, in_credit];
    let before = stored(&session, &ids);

    let first = get_arrears_in(&session).unwrap();
    let second = get_arrears_in(&session).unwrap();

    assert_eq!(first, second);
    assert_eq!(stored(&session, &ids), before);
    assert!(matches!(
        before[0],
        (None, Some(LeaseTracking::Pending { .. }))
    ));
}

#[test]
fn a_pending_record_for_an_unknown_lease_is_refused_as_domain_without_naming_the_id() {
    let dir = TempDir::new().unwrap();
    let setup = begin_setup(
        dir.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = setup.recovery_words().join(" ");
    let vault = confirm_setup_with(&setup, &words, migrations()).unwrap();
    vault
        .connection()
        .execute_batch(
            "INSERT INTO billing_lease_tracking \
             (lease_id, state, tracking_start, opening_minor, opening_currency) \
             VALUES (99, 'PENDING', '2026-04-01', 30000, 'ILS');",
        )
        .unwrap();
    vault.lock();
    let session = session_on(dir.path());
    session.unlock_with_password(PASSWORD).unwrap();

    let refused = get_arrears_in(&session).unwrap_err();

    assert_eq!(refused.kind, ErrorKind::Domain);
    assert_eq!(refused.message, "that lease is not on record");
}
