use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::leases::{draft_lease_in, LeaseTerms};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::commands::tenants::{add_tenant_in, edit_tenant_in};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::leasing::domain::TenantDetails;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;

const PASSWORD: &str = "invented-correct-horse";
const MALFORMED_EMAIL: &str = "invented-at-example";

fn unlocked(dir: &Path) -> Session {
    let session = Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    );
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
