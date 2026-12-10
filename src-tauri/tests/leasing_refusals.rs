use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::leases::{
    change_rent_in, discard_lease_in, draft_lease_in, draft_renewal_in, end_lease_in,
    list_leases_in, sign_lease_in, LeaseDisplayStatus, LeaseRowDto, LeaseTerms,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::{add_tenant_in, edit_tenant_in};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::billing::domain::{LeaseLedger, PostOutcome};
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_core::shared::{Currency, FixedClock, LeaseId, Money, RentPeriod};
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const MALFORMED_EMAIL: &str = "invented-at-example";

fn new_session(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
}

fn unlocked(dir: &Path) -> Session {
    set_up(new_session(dir))
}

fn unlocked_on(dir: &Path, today: Date) -> Session {
    set_up(new_session(dir).with_date_clock(FixedClock::new(today)))
}

fn set_up(session: Session) -> Session {
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    session
}

fn refusal(kind: ErrorKind, message: &str) -> CommandError {
    CommandError {
        kind,
        message: message.into(),
    }
}

fn unit(session: &Session) -> u64 {
    let property = add_property_in(
        session,
        AddressInput {
            street: "12 Invented St".into(),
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
    add_unit_in(session, property, "Flat A", no_specs).unwrap()
}

fn tenant(email: Option<&str>) -> TenantDetails {
    TenantDetails {
        display_name: "Invented Tenant".into(),
        email: email.map(Into::into),
        ..TenantDetails::default()
    }
}

#[test]
fn inv_l7_drafting_a_lease_with_no_tenants_is_refused_as_no_tenants() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let terms = LeaseTerms {
        unit_id: unit(&session),
        tenant_ids: vec![],
        start: "2026-06-01".into(),
        end: "2027-05-31".into(),
        rent: 450_000,
        due_day: 1,
        deposit: 900_000,
    };

    assert_eq!(
        draft_lease_in(&session, terms),
        Err(refusal(
            ErrorKind::NoTenants,
            "a lease needs at least one tenant"
        ))
    );
}

#[test]
fn inv_l8_adding_a_tenant_with_a_malformed_email_is_refused_as_invalid_email() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());

    assert_eq!(
        add_tenant_in(&session, tenant(Some(MALFORMED_EMAIL))),
        Err(refusal(
            ErrorKind::InvalidEmail,
            "that email address does not look right"
        ))
    );
}

#[test]
fn inv_l8_editing_a_tenant_to_a_malformed_email_is_refused_as_invalid_email() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let tenant_id = add_tenant_in(&session, tenant(Some("name@example.test"))).unwrap();

    assert_eq!(
        edit_tenant_in(&session, tenant_id, tenant(Some(MALFORMED_EMAIL))),
        Err(refusal(
            ErrorKind::InvalidEmail,
            "that email address does not look right"
        ))
    );
}

fn lease_terms(session: &Session, start: &str, end: &str) -> LeaseTerms {
    LeaseTerms {
        unit_id: unit(session),
        tenant_ids: vec![add_tenant_in(session, tenant(None)).unwrap()],
        start: start.into(),
        end: end.into(),
        rent: 450_000,
        due_day: 1,
        deposit: 900_000,
    }
}

#[test]
fn ending_a_lease_before_its_term_starts_is_refused_as_actual_end_before_term_start() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease =
        draft_lease_in(&session, lease_terms(&session, "2020-01-01", "2099-12-31")).unwrap();
    sign_lease_in(&session, lease).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    assert_eq!(
        list_leases_in(&session).unwrap()[0].display_status,
        LeaseDisplayStatus::Active
    );

    assert_eq!(
        end_lease_in(&session, lease, "2019-12-31"),
        Err(refusal(
            ErrorKind::ActualEndBeforeTermStart,
            "a lease cannot end before it starts"
        ))
    );
}

#[test]
fn ending_a_draft_lease_is_refused_as_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease =
        draft_lease_in(&session, lease_terms(&session, "2020-01-01", "2099-12-31")).unwrap();

    assert_eq!(
        end_lease_in(&session, lease, "2021-06-30"),
        Err(refusal(
            ErrorKind::InvalidTransition,
            "only an active lease can be ended"
        ))
    );
}

#[test]
fn ending_a_lease_on_an_impossible_date_is_refused_as_validation() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease =
        draft_lease_in(&session, lease_terms(&session, "2020-01-01", "2099-12-31")).unwrap();

    assert_eq!(
        end_lease_in(&session, lease, "2026-02-30"),
        Err(refusal(
            ErrorKind::Validation,
            "enter each date as YYYY-MM-DD"
        ))
    );
}

fn active_lease(session: &Session) -> u64 {
    let lease = draft_lease_in(session, lease_terms(session, "2020-01-01", "2099-12-31")).unwrap();
    sign_lease_in(session, lease).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    lease
}

fn post_rent_for(session: &Session, lease: u64, period: &str) {
    session
        .with_store(|store, _| {
            store
                .run(
                    |tx| {
                        let ils = Currency::new("ILS").unwrap();
                        let rent = Money::new(450_000, ils, ils).unwrap();
                        let period = RentPeriod::parse(period).unwrap();
                        let mut ledger = LeaseLedger::new(LeaseId::from_raw(lease), ils);
                        let outcome = ledger
                            .post_rent_charge(
                                period,
                                Date::from_calendar_date(2026, Month::February, 1).unwrap(),
                                rent,
                            )
                            .unwrap();
                        assert!(matches!(outcome, PostOutcome::Posted(_)));
                        tx.parts().1.save(ledger)?;
                        Ok(((), Vec::<()>::new()))
                    },
                    &[],
                )
                .map_err(|_| CommandError::internal())
        })
        .unwrap();
}

#[test]
fn changing_the_rent_from_a_month_already_charged_is_refused_as_retroactive() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);
    post_rent_for(&session, lease, "2026-02");

    assert_eq!(
        change_rent_in(&session, lease, "2026-02", 480_000),
        Err(refusal(
            ErrorKind::RetroactiveRentChange,
            "rent for that month has already been charged; choose a later month"
        ))
    );
    assert_eq!(change_rent_in(&session, lease, "2026-03", 480_000), Ok(()));
}

#[test]
fn a_rent_change_not_after_the_latest_change_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);
    change_rent_in(&session, lease, "2030-06", 480_000).unwrap();

    assert_eq!(
        change_rent_in(&session, lease, "2030-06", 490_000),
        Err(refusal(
            ErrorKind::RentChangeNotAfterLatest,
            "the new rent must start after the month of the latest rent change"
        ))
    );
}

#[test]
fn changing_the_rent_of_an_ended_lease_is_refused_as_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);
    end_lease_in(&session, lease, "2021-06-30").unwrap();

    assert_eq!(
        change_rent_in(&session, lease, "2030-01", 480_000),
        Err(refusal(
            ErrorKind::InvalidTransition,
            "the rent of an ended lease cannot be changed"
        ))
    );
}

#[test]
fn a_rent_change_to_zero_is_refused_as_validation() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);

    assert_eq!(
        change_rent_in(&session, lease, "2030-01", 0),
        Err(refusal(
            ErrorKind::Validation,
            "rent must be more than zero"
        ))
    );
}

#[test]
fn a_rent_change_with_a_malformed_month_is_refused_as_validation() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);

    assert_eq!(
        change_rent_in(&session, lease, "2030-13", 480_000),
        Err(refusal(ErrorKind::Validation, "enter the month as YYYY-MM"))
    );
}

fn renewal_session(dir: &Path) -> Session {
    unlocked_on(dir, Date::from_calendar_date(2026, Month::May, 10).unwrap())
}

/// An Active lease and the terms of a renewal for it that the core accepts.
fn active_lease_with_renewal_terms(session: &Session) -> (u64, LeaseTerms) {
    let terms = lease_terms(session, "2026-01-01", "2026-12-31");
    let prior = draft_lease_in(session, terms.clone()).unwrap();
    sign_lease_in(session, prior).unwrap();
    session.lock().unwrap();
    session.unlock_with_password(PASSWORD).unwrap();
    let renewal = LeaseTerms {
        start: "2027-01-01".into(),
        end: "2027-12-31".into(),
        ..terms
    };
    (prior, renewal)
}

#[test]
fn inv_l16_renewing_a_lease_that_is_not_active_is_refused_as_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let terms = lease_terms(&session, "2026-06-01", "2026-12-31");
    let draft = draft_lease_in(&session, terms.clone()).unwrap();
    let renewal = LeaseTerms {
        start: "2027-01-01".into(),
        end: "2027-12-31".into(),
        ..terms
    };

    assert_eq!(
        draft_renewal_in(&session, draft, renewal),
        Err(refusal(
            ErrorKind::InvalidTransition,
            "only an active lease can be renewed"
        ))
    );
}

#[test]
fn inv_l16_renewing_onto_a_different_unit_is_refused_as_renewal_on_different_unit() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let (prior, renewal) = active_lease_with_renewal_terms(&session);
    let elsewhere = LeaseTerms {
        unit_id: unit(&session),
        ..renewal
    };

    assert_eq!(
        draft_renewal_in(&session, prior, elsewhere),
        Err(refusal(
            ErrorKind::RenewalOnDifferentUnit,
            "a renewal must be for the same unit as the lease it renews"
        ))
    );
}

#[test]
fn renewing_onto_a_unit_not_on_record_is_refused_as_unknown_unit() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let (prior, renewal) = active_lease_with_renewal_terms(&session);
    let unknown = LeaseTerms {
        unit_id: 9_999,
        ..renewal
    };

    assert_eq!(
        draft_renewal_in(&session, prior, unknown),
        Err(refusal(
            ErrorKind::UnknownUnit,
            "that unit is not on record"
        ))
    );
}

#[test]
fn renewing_with_a_tenant_not_on_record_is_refused_as_unknown_tenant() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let (prior, renewal) = active_lease_with_renewal_terms(&session);
    let unknown = LeaseTerms {
        tenant_ids: vec![9_999],
        ..renewal
    };

    assert_eq!(
        draft_renewal_in(&session, prior, unknown),
        Err(refusal(
            ErrorKind::UnknownTenant,
            "one of the chosen tenants is not on record"
        ))
    );
}

#[test]
fn inv_l17_a_second_pending_renewal_is_refused_as_renewal_already_pending() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let (prior, renewal) = active_lease_with_renewal_terms(&session);
    draft_renewal_in(&session, prior, renewal.clone()).unwrap();

    assert_eq!(
        draft_renewal_in(&session, prior, renewal),
        Err(refusal(
            ErrorKind::RenewalAlreadyPending,
            "this lease already has a renewal waiting to start"
        ))
    );
}

#[test]
fn inv_l18_a_renewal_starting_before_today_is_refused_as_renewal_starts_in_past() {
    let dir = TempDir::new().unwrap();
    let session = renewal_session(dir.path());
    let (prior, renewal) = active_lease_with_renewal_terms(&session);
    let backdated = LeaseTerms {
        start: "2026-05-09".into(),
        ..renewal
    };

    assert_eq!(
        draft_renewal_in(&session, prior, backdated),
        Err(refusal(
            ErrorKind::RenewalStartsInPast,
            "a renewal cannot start before today"
        ))
    );
}

fn row(session: &Session, lease: u64) -> LeaseRowDto {
    list_leases_in(session)
        .unwrap()
        .into_iter()
        .find(|row| row.id == lease)
        .unwrap()
}

fn assert_discard_refused_and_unchanged(session: &Session, lease: u64) {
    let before = row(session, lease);

    assert_eq!(
        discard_lease_in(session, lease),
        Err(refusal(
            ErrorKind::InvalidTransition,
            "only a draft lease can be discarded"
        ))
    );
    assert_eq!(row(session, lease), before);
}

#[test]
fn discarding_a_signed_lease_is_refused_as_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease =
        draft_lease_in(&session, lease_terms(&session, "2090-01-01", "2090-12-31")).unwrap();
    sign_lease_in(&session, lease).unwrap();
    assert_eq!(
        row(&session, lease).display_status,
        LeaseDisplayStatus::Signed
    );

    assert_discard_refused_and_unchanged(&session, lease);
}

#[test]
fn discarding_an_active_lease_is_refused_as_an_invalid_transition() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());
    let lease = active_lease(&session);
    assert_eq!(
        row(&session, lease).display_status,
        LeaseDisplayStatus::Active
    );

    assert_discard_refused_and_unchanged(&session, lease);
}

#[test]
fn discarding_a_lease_not_on_record_is_refused() {
    let dir = TempDir::new().unwrap();
    let session = unlocked(dir.path());

    assert_eq!(
        discard_lease_in(&session, 4242),
        Err(refusal(ErrorKind::Domain, "that lease is not on record"))
    );
}
