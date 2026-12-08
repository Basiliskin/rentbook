use rentbook_core::application::contract::{InMemoryTenants, KnownUnits};
use rentbook_core::application::{AppError, InMemoryUnitOfWork};
use rentbook_core::billing::application::LedgerLastPostedRentPeriod;
use rentbook_core::billing::domain::LeaseLedger;
use rentbook_core::leasing::application::{change_rent, draft_lease, sign_lease};
use rentbook_core::leasing::domain::{LeasingError, LeasingEvent, NewLease};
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
