use rentbook_core::application::contract::{InMemoryTenants, KnownUnits};
use rentbook_core::application::{AppError, InMemoryUnitOfWork};
use rentbook_core::billing::application::LedgerLastPostedRentPeriod;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::leasing::application::LeaseRepository;
use rentbook_core::leasing::application::{
    change_rent, draft_lease, end_lease, set_notice_period, sign_lease,
};
use rentbook_core::leasing::domain::{LeaseStatus, LeasingError, LeasingEvent, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use time::macros::date;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn period(text: &str) -> RentPeriod {
    RentPeriod::parse(text).unwrap()
}

#[test]
fn change_rent_reads_the_last_posted_period_from_the_ledger_in_the_same_transaction() {
    let lease_id = LeaseId::from_raw(1);
    let mut uow = InMemoryUnitOfWork::new();
    uow.run(
        |tx| {
            let (leases, ledgers) = tx.parts();
            let unit_id = UnitId::from_raw(10);
            let tenant_id = TenantId::from_raw(100);
            draft_lease(
                leases,
                &KnownUnits::new([unit_id]),
                &InMemoryTenants::with_ids([tenant_id]),
                NewLease {
                    id: lease_id,
                    unit_id,
                    tenant_ids: vec![tenant_id],
                    term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
                    rent: shekels(450_000),
                    due_day: 1,
                    deposit: shekels(900_000),
                    notice_days: None,
                },
            )?;
            let events = sign_lease(leases, lease_id, date!(2026 - 03 - 01))?;
            let mut ledger = LeaseLedger::new(lease_id, ils());
            ledger
                .post_rent_charge(period("2026-04"), date!(2026 - 04 - 01), shekels(450_000))
                .unwrap();
            ledgers.save(ledger)?;
            Ok(((), events))
        },
        &[],
    )
    .unwrap();

    let mut change_from = |from: &str| {
        uow.run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                let events = change_rent(
                    leases,
                    &LedgerLastPostedRentPeriod(&*ledgers),
                    lease_id,
                    period(from),
                    shekels(500_000),
                )?;
                Ok((events.clone(), events))
            },
            &[],
        )
    };

    assert!(matches!(
        change_from("2026-04"),
        Err(AppError::Leasing(
            LeasingError::RetroactiveRentChange { .. }
        ))
    ));
    assert!(matches!(
        change_from("2026-05").as_deref(),
        Ok([LeasingEvent::RentChanged(_)])
    ));
}

type LeaseStep<'a> = dyn Fn(&mut dyn LeaseRepository) -> Result<Vec<LeasingEvent>, AppError> + 'a;

#[test]
fn set_notice_period_sets_and_clears_on_draft_signed_and_active_leases_and_refuses_an_ended_one() {
    let lease_id = LeaseId::from_raw(1);
    let unit_id = UnitId::from_raw(10);
    let tenant_id = TenantId::from_raw(100);
    let mut uow = InMemoryUnitOfWork::new();
    let mut step = |work: &LeaseStep<'_>| {
        uow.run(
            |tx| {
                let leases = tx.parts().0;
                let events = work(leases)?;
                let lease = leases.get(lease_id)?.unwrap();
                Ok(((lease.status(), lease.notice_days(), events.len()), events))
            },
            &[],
        )
    };

    step(&|leases| {
        draft_lease(
            leases,
            &KnownUnits::new([unit_id]),
            &InMemoryTenants::with_ids([tenant_id]),
            NewLease {
                id: lease_id,
                unit_id,
                tenant_ids: vec![tenant_id],
                term: DateRange::new(date!(2026 - 03 - 15), date!(2027 - 03 - 14)).unwrap(),
                rent: shekels(450_000),
                due_day: 1,
                deposit: shekels(900_000),
                notice_days: None,
            },
        )
    })
    .unwrap();
    assert_eq!(
        step(&|leases| set_notice_period(leases, lease_id, Some(60))),
        Ok((LeaseStatus::Draft, Some(60), 0))
    );

    step(&|leases| sign_lease(leases, lease_id, date!(2026 - 03 - 01))).unwrap();
    assert_eq!(
        step(&|leases| set_notice_period(leases, lease_id, None)),
        Ok((LeaseStatus::Signed, None, 0))
    );

    step(&|leases| {
        let mut lease = leases.get(lease_id)?.unwrap();
        lease.activate(date!(2026 - 03 - 15))?;
        leases.save(lease)?;
        Ok(Vec::new())
    })
    .unwrap();
    assert_eq!(
        step(&|leases| set_notice_period(leases, lease_id, Some(30))),
        Ok((LeaseStatus::Active, Some(30), 0))
    );

    step(&|leases| end_lease(leases, lease_id, date!(2026 - 09 - 30))).unwrap();
    assert!(matches!(
        step(&|leases| set_notice_period(leases, lease_id, Some(45))),
        Err(AppError::Leasing(LeasingError::InvalidTransition {
            status: LeaseStatus::Ended,
            ..
        }))
    ));
}
