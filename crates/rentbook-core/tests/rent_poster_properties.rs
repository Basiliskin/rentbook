use std::collections::HashMap;

use proptest::prelude::*;
use rentbook_core::application::contract::{InMemoryTenants, KnownUnits};
use rentbook_core::application::{AppError, InMemoryUnitOfWork};
use rentbook_core::billing::application::{
    post_due_rent, LeaseTrackingRepository, LeaseTrackingRepositoryError,
    LedgerLastPostedRentPeriod,
};
use rentbook_core::billing::domain::{EntryKind, LeaseLedger, LeaseTracking};
use rentbook_core::leasing::application::{
    activate_due_leases, change_rent, draft_lease, sign_lease, RepositoryLeaseTerms,
};
use rentbook_core::leasing::domain::NewLease;
use rentbook_core::shared::{
    Currency, DateRange, FixedClock, LeaseId, Money, RentPeriod, TenantId, UnitId,
};
use time::macros::date;
use time::{Date, Duration};

const NEW_LEASE: u64 = 1;
const HOLDOVER_LEASE: u64 = 2;

#[derive(Debug, Clone)]
struct Run {
    days_later: i64,
    rent_change: Option<i64>,
}

/// No lease has a tracking record, so every lease bills from its term start.
struct NoTracking;

impl LeaseTrackingRepository for NoTracking {
    fn get(&self, _: LeaseId) -> Result<Option<LeaseTracking>, LeaseTrackingRepositoryError> {
        Ok(None)
    }

    fn put(&mut self, _: LeaseId, _: LeaseTracking) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(())
    }

    fn remove(&mut self, _: LeaseId) -> Result<(), LeaseTrackingRepositoryError> {
        Ok(())
    }

    fn held_lease_ids(&self) -> Result<Vec<LeaseId>, LeaseTrackingRepositoryError> {
        Ok(Vec::new())
    }

    fn pending_opening_balances(
        &self,
    ) -> Result<Vec<(LeaseId, Date, Money)>, LeaseTrackingRepositoryError> {
        Ok(Vec::new())
    }
}

fn run() -> impl Strategy<Value = Run> {
    (
        prop_oneof![Just(0i64), 0i64..=3, 0i64..=45],
        proptest::option::of(100_000i64..=900_000),
    )
        .prop_map(|(days_later, rent_change)| Run {
            days_later,
            rent_change,
        })
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn sign_lease_in(uow: &mut InMemoryUnitOfWork, id: u64, unit: u64, start: Date, end: Date) {
    uow.run(
        |tx| {
            let (leases, _) = tx.parts();
            let unit_id = UnitId::from_raw(unit);
            let tenant_id = TenantId::from_raw(100 + id);
            draft_lease(
                leases,
                &KnownUnits::new([unit_id]),
                &InMemoryTenants::with_ids([tenant_id]),
                NewLease {
                    id: LeaseId::from_raw(id),
                    unit_id,
                    tenant_ids: vec![tenant_id],
                    term: DateRange::new(start, end).unwrap(),
                    rent: shekels(450_000),
                    due_day: 1,
                    deposit: shekels(900_000),
                    notice_days: None,
                },
            )?;
            Ok(((), sign_lease(leases, LeaseId::from_raw(id), start)?))
        },
        &[],
    )
    .unwrap();
}

fn next_rent_change_period(uow: &InMemoryUnitOfWork, lease_id: LeaseId, today: Date) -> RentPeriod {
    let after_today = RentPeriod::of(today).unwrap().next().unwrap();
    let latest = uow
        .lease(lease_id)
        .unwrap()
        .rent_schedule()
        .entries()
        .last()
        .unwrap()
        .effective_from();
    after_today.max(latest.next().unwrap())
}

fn post_run(
    uow: &mut InMemoryUnitOfWork,
    today: Date,
    rent_change: Option<i64>,
) -> Result<usize, AppError> {
    let changes: Vec<(LeaseId, RentPeriod)> = match rent_change {
        Some(_) => [NEW_LEASE, HOLDOVER_LEASE]
            .map(LeaseId::from_raw)
            .into_iter()
            .map(|id| (id, next_rent_change_period(uow, id, today)))
            .collect(),
        None => Vec::new(),
    };
    uow.run(
        |tx| {
            let clock = FixedClock::new(today);
            let (leases, ledgers) = tx.parts();
            let mut events = activate_due_leases(leases, &clock)?.events;
            for (lease_id, effective_from) in changes {
                let amount = shekels(rent_change.unwrap_or_default());
                let last_posted = LedgerLastPostedRentPeriod(&*ledgers);
                events.extend(change_rent(
                    leases,
                    &last_posted,
                    lease_id,
                    effective_from,
                    amount,
                )?);
            }
            let posted = post_due_rent(
                &RepositoryLeaseTerms(&*leases),
                ledgers,
                &mut NoTracking,
                &clock,
            )?;
            Ok((posted, events))
        },
        &[],
    )
}

fn rent_charges_per_period(ledger: &LeaseLedger) -> HashMap<RentPeriod, usize> {
    let mut counts = HashMap::new();
    for entry in ledger.entries() {
        if entry.kind() == EntryKind::RentCharge {
            *counts.entry(entry.period().unwrap()).or_insert(0) += 1;
        }
    }
    counts
}

proptest! {
    #[test]
    fn inv_b2_repeated_rent_poster_runs_never_double_charge(
        runs in proptest::collection::vec(run(), 1..30),
    ) {
        let mut uow = InMemoryUnitOfWork::new();
        sign_lease_in(&mut uow, NEW_LEASE, 10, date!(2026 - 03 - 15), date!(2027 - 03 - 14));
        sign_lease_in(&mut uow, HOLDOVER_LEASE, 20, date!(2025 - 01 - 01), date!(2025 - 12 - 31));

        let mut today = date!(2026 - 02 - 20);
        let mut posted_total = 0;
        for run in runs {
            today += Duration::days(run.days_later);
            let posted = post_run(&mut uow, today, run.rent_change);
            prop_assert!(posted.is_ok(), "run on {} failed: {:?}", today, posted);
            posted_total += posted.unwrap();

            let mut charge_total = 0;
            for id in [NEW_LEASE, HOLDOVER_LEASE] {
                let Some(ledger) = uow.ledger(LeaseId::from_raw(id)) else {
                    continue;
                };
                for (period, count) in rent_charges_per_period(ledger) {
                    prop_assert!(count <= 1, "lease {} has {} charges for {}", id, count, period);
                    charge_total += count;
                }
            }
            prop_assert_eq!(charge_total, posted_total);
        }
    }
}
