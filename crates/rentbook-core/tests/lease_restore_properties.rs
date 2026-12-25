use proptest::prelude::*;
use rentbook_core::leasing::domain::{Lease, LeaseParts, NewLease};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use time::{Date, Duration};

#[derive(Debug, Clone, Copy)]
enum Outcome {
    Draft,
    Signed,
    Cancelled,
    Active,
    Ended { after_start: i64 },
    Renewed,
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn outcome() -> impl Strategy<Value = Outcome> {
    prop_oneof![
        Just(Outcome::Draft),
        Just(Outcome::Signed),
        Just(Outcome::Cancelled),
        Just(Outcome::Active),
        (0i64..800).prop_map(|after_start| Outcome::Ended { after_start }),
        Just(Outcome::Renewed),
    ]
}

fn parts_of(lease: &Lease) -> LeaseParts {
    LeaseParts {
        id: lease.id(),
        unit_id: lease.unit_id(),
        tenant_ids: lease.tenant_ids().to_vec(),
        term: lease.term(),
        rent_schedule: lease
            .rent_schedule()
            .entries()
            .iter()
            .map(|entry| (entry.effective_from(), entry.amount()))
            .collect(),
        due_day: lease.due_day(),
        deposit: lease.deposit(),
        status: lease.status(),
        end_reason: lease.end_reason(),
        actual_end: lease.actual_end(),
        renewed_from_id: lease.renewed_from_id(),
        notice_days: None,
    }
}

fn months_after(start: RentPeriod, months: u8) -> RentPeriod {
    (0..months).fold(start, |period, _| period.next().unwrap())
}

#[derive(Debug, Clone)]
struct Shape {
    start_ordinal: u16,
    length_days: i64,
    tenants: Vec<u64>,
    due_day: u8,
    deposit: i64,
    rent_changes: Vec<(u8, i64)>,
    renewal: bool,
    outcome: Outcome,
}

fn shape() -> impl Strategy<Value = Shape> {
    (
        1u16..=365,
        1i64..900,
        prop::collection::vec(1u64..50, 1..4),
        1u8..=28,
        0i64..2_000_000,
        prop::collection::vec((1u8..6, 1i64..1_000_000), 0..4),
        any::<bool>(),
        outcome(),
    )
        .prop_map(
            |(
                start_ordinal,
                length_days,
                tenants,
                due_day,
                deposit,
                rent_changes,
                renewal,
                outcome,
            )| {
                Shape {
                    start_ordinal,
                    length_days,
                    tenants,
                    due_day,
                    deposit,
                    rent_changes,
                    renewal,
                    outcome,
                }
            },
        )
}

fn active_predecessor(raw: u64, renewal_start: Date) -> Lease {
    let mut prior = Lease::draft(NewLease {
        id: LeaseId::from_raw(raw),
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(
            renewal_start - Duration::days(365),
            renewal_start - Duration::days(1),
        )
        .unwrap(),
        rent: shekels(430_000),
        due_day: 1,
        deposit: shekels(0),
        notice_days: None,
    })
    .unwrap();
    prior.sign().unwrap();
    prior.activate(renewal_start - Duration::days(365)).unwrap();
    prior
}

fn lease_through_commands(shape: Shape) -> Lease {
    let Shape {
        start_ordinal,
        length_days,
        tenants,
        due_day,
        deposit,
        rent_changes,
        renewal,
        outcome,
    } = shape;
    let start = Date::from_ordinal_date(2026, start_ordinal).unwrap();
    let new = NewLease {
        id: LeaseId::from_raw(1),
        unit_id: UnitId::from_raw(10),
        tenant_ids: tenants.into_iter().map(TenantId::from_raw).collect(),
        term: DateRange::new(start, start + Duration::days(length_days)).unwrap(),
        rent: shekels(450_000),
        due_day,
        deposit: shekels(deposit),
        notice_days: None,
    };
    let mut lease = if renewal {
        Lease::draft_renewal(&active_predecessor(7, start), new).unwrap()
    } else {
        Lease::draft(new).unwrap()
    };

    let start_period = RentPeriod::of(start).unwrap();
    let mut latest = 0u8;
    for (gap, minor) in rent_changes {
        latest += gap;
        lease
            .change_rent(
                months_after(start_period, latest),
                shekels(minor),
                start_period,
            )
            .unwrap();
    }

    if matches!(outcome, Outcome::Draft) {
        return lease;
    }
    lease.sign().unwrap();
    match outcome {
        Outcome::Signed => return lease,
        Outcome::Cancelled => {
            lease.cancel(start - Duration::days(1)).unwrap();
            return lease;
        }
        _ => {}
    }
    lease.activate(start).unwrap();
    match outcome {
        Outcome::Ended { after_start } => {
            lease.end(start + Duration::days(after_start)).unwrap();
        }
        Outcome::Renewed => {
            let renewal_start = lease.term().end() + Duration::days(1);
            let renewal = Lease::draft_renewal(
                &lease,
                NewLease {
                    id: LeaseId::from_raw(2),
                    unit_id: lease.unit_id(),
                    tenant_ids: lease.tenant_ids().to_vec(),
                    term: DateRange::new(renewal_start, renewal_start + Duration::days(365))
                        .unwrap(),
                    rent: shekels(470_000),
                    due_day,
                    deposit: shekels(deposit),
                    notice_days: None,
                },
            )
            .unwrap();
            lease.end_for_renewal(&renewal).unwrap();
        }
        _ => {}
    }
    lease
}

proptest! {
    #[test]
    fn restore_round_trips_every_lease_the_commands_produce(shape in shape()) {
        let lease = lease_through_commands(shape);
        prop_assert_eq!(Lease::restore(parts_of(&lease)), Ok(lease));
    }
}
