use rentbook_core::application::contract::{InMemoryTenants, KnownUnits};
use rentbook_core::application::{AppError, InMemoryUnitOfWork};
use rentbook_core::leasing::application::draft_lease;
use rentbook_core::leasing::domain::{Lease, LeaseParts, LeaseStatus, LeasingError, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use time::macros::date;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn unit_id() -> UnitId {
    UnitId::from_raw(10)
}

fn new_lease(tenant_ids: Vec<TenantId>) -> NewLease {
    NewLease {
        id: LeaseId::from_raw(2),
        unit_id: unit_id(),
        tenant_ids,
        term: DateRange::new(date!(2027 - 03 - 15), date!(2028 - 03 - 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    }
}

#[test]
fn inv_l7_draft_refuses_a_lease_with_no_tenants() {
    assert_eq!(
        Lease::draft(new_lease(vec![])),
        Err(LeasingError::NoTenants)
    );
}

fn active_predecessor() -> Lease {
    let mut prior = Lease::draft(NewLease {
        id: LeaseId::from_raw(1),
        term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
        ..new_lease(vec![TenantId::from_raw(100)])
    })
    .unwrap();
    prior.sign().unwrap();
    prior.activate(date!(2026 - 03 - 15)).unwrap();
    prior
}

#[test]
fn inv_l7_draft_renewal_refuses_a_lease_with_no_tenants() {
    assert_eq!(
        Lease::draft_renewal(&active_predecessor(), new_lease(vec![])),
        Err(LeasingError::NoTenants)
    );
}

#[test]
fn inv_l7_no_tenants_is_reported_before_the_lease_terms_are_checked() {
    let mut new = new_lease(vec![]);
    new.due_day = 31;

    assert_eq!(Lease::draft(new), Err(LeasingError::NoTenants));
}

#[test]
fn inv_l7_restore_loads_a_stored_lease_with_no_tenants() {
    let restored = Lease::restore(LeaseParts {
        id: LeaseId::from_raw(3),
        unit_id: unit_id(),
        tenant_ids: vec![],
        term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
        rent_schedule: vec![(RentPeriod::parse("2026-03").unwrap(), shekels(450_000))],
        due_day: 1,
        deposit: shekels(900_000),
        status: LeaseStatus::Draft,
        end_reason: None,
        actual_end: None,
        renewed_from_id: None,
        notice_days: None,
    })
    .unwrap();

    assert!(restored.tenant_ids().is_empty());
}

#[test]
fn inv_l7_the_draft_lease_use_case_refuses_a_lease_with_no_tenants() {
    let mut uow = InMemoryUnitOfWork::new();

    let outcome = uow.run(
        |tx| {
            let (leases, _) = tx.parts();
            let events = draft_lease(
                leases,
                &KnownUnits::new([unit_id()]),
                &InMemoryTenants::with_ids([TenantId::from_raw(100)]),
                new_lease(vec![]),
            )?;
            Ok(((), events))
        },
        &[],
    );

    assert!(matches!(
        outcome,
        Err(AppError::Leasing(LeasingError::NoTenants))
    ));
}
