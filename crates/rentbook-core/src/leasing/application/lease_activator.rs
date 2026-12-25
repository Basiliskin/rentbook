use crate::application::AppError;
use crate::leasing::domain::{Lease, LeaseRenewed, LeaseStatus, LeasingEvent};
use crate::shared::{Clock, LeaseId};

use super::ports::LeaseRepository;

/// What one activation run did: the events it raised and the due leases it left Signed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivationOutcome {
    pub events: Vec<LeasingEvent>,
    pub skipped: Vec<LeaseId>,
}

/// Activates every Signed lease whose term has started. Activating a renewal also ends its
/// still-Active predecessor as Renewed; no lease is ever ended for any other reason, so
/// holdover leases stay Active (ADR 0002). A due lease whose unit still has another Active
/// lease is left Signed and reported as skipped (INV-L15). Running it again on the same day
/// changes nothing.
pub fn activate_due_leases(
    leases: &mut dyn LeaseRepository,
    clock: &dyn Clock,
) -> Result<ActivationOutcome, AppError> {
    let today = clock.today();
    let mut signed: Vec<Lease> = leases
        .all()?
        .into_iter()
        .filter(|lease| lease.status() == LeaseStatus::Signed)
        .collect();
    signed.sort_by_key(|lease| lease.term().start());

    let mut outcome = ActivationOutcome::default();
    for mut lease in signed {
        let Some(activated) = lease.activate(today)? else {
            continue;
        };
        if unit_is_occupied_by_another_lease(leases, &lease)? {
            outcome.skipped.push(lease.id());
            continue;
        }
        match active_predecessor(leases, &lease)? {
            Some(mut predecessor) => {
                let ended = predecessor.end_for_renewal(&lease)?;
                outcome
                    .events
                    .push(LeasingEvent::LeaseRenewed(LeaseRenewed {
                        predecessor_id: predecessor.id(),
                        renewal_id: lease.id(),
                    }));
                outcome.events.push(LeasingEvent::LeaseActivated(activated));
                outcome.events.push(LeasingEvent::LeaseEnded(ended));
                leases.save(predecessor)?;
            }
            None => outcome.events.push(LeasingEvent::LeaseActivated(activated)),
        }
        leases.save(lease)?;
    }
    Ok(outcome)
}

/// Reads the unit's leases as staged in this run, so a lease activated earlier in the run
/// blocks a later one on the same unit. The renewal's own predecessor never blocks it.
fn unit_is_occupied_by_another_lease(
    leases: &dyn LeaseRepository,
    lease: &Lease,
) -> Result<bool, AppError> {
    Ok(leases.leases_on_unit(lease.unit_id())?.iter().any(|other| {
        other.status() == LeaseStatus::Active
            && other.id() != lease.id()
            && Some(other.id()) != lease.renewed_from_id()
    }))
}

/// A predecessor ended early (or already gone) is left alone, so one stale renewal link never
/// stops the other activations in the run.
fn active_predecessor(
    leases: &dyn LeaseRepository,
    renewal: &Lease,
) -> Result<Option<Lease>, AppError> {
    let Some(predecessor_id) = renewal.renewed_from_id() else {
        return Ok(None);
    };
    Ok(leases
        .get(predecessor_id)?
        .filter(|predecessor| predecessor.status() == LeaseStatus::Active))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLeases};
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::leasing::application::end_lease;
    use crate::leasing::domain::{EndReason, LeaseActivated, LeaseEnded, NewLease};
    use crate::shared::{Currency, DateRange, FixedClock, LeaseId, Money, TenantId, UnitId};
    use time::macros::date;
    use time::Date;

    const UNIT: u64 = 10;
    const OTHER_UNIT: u64 = 20;
    const RENEWAL_START: Date = date!(2027 - 03 - 15);

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn id(raw: u64) -> LeaseId {
        LeaseId::from_raw(raw)
    }

    fn terms(raw: u64, unit: u64, start: Date, end: Date) -> NewLease {
        let shekels = |minor| Money::new(minor, ils(), ils()).unwrap();
        NewLease {
            id: id(raw),
            unit_id: UnitId::from_raw(unit),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(start, end).unwrap(),
            rent: shekels(450_000),
            due_day: 1,
            deposit: shekels(900_000),
            notice_days: None,
        }
    }

    fn signed(mut lease: Lease) -> Lease {
        lease.sign().unwrap();
        lease
    }

    fn active(lease: Lease) -> Lease {
        let mut lease = signed(lease);
        lease.activate(lease.term().start()).unwrap();
        lease
    }

    fn first_year() -> Lease {
        active(Lease::draft(terms(1, UNIT, date!(2026 - 03 - 15), date!(2027 - 03 - 14))).unwrap())
    }

    fn renewal_of_first_year(start: Date) -> Lease {
        signed(
            Lease::draft_renewal(&first_year(), terms(2, UNIT, start, date!(2028 - 03 - 14)))
                .unwrap(),
        )
    }

    fn signed_elsewhere(raw: u64, start: Date) -> Lease {
        signed(Lease::draft(terms(raw, OTHER_UNIT + raw, start, date!(2028 - 06 - 30))).unwrap())
    }

    fn run(
        uow: &mut InMemoryUnitOfWork,
        command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<Vec<LeasingEvent>, AppError>,
    ) -> Result<Vec<LeasingEvent>, AppError> {
        uow.run(
            |tx| {
                let events = command(tx)?;
                Ok((events.clone(), events))
            },
            &[],
        )
    }

    fn outcome_on(uow: &mut InMemoryUnitOfWork, today: Date) -> ActivationOutcome {
        uow.run(
            |tx| {
                let outcome = activate_due_leases(tx, &FixedClock::new(today))?;
                Ok((outcome.clone(), outcome.events))
            },
            &[],
        )
        .unwrap()
    }

    fn activate_on(uow: &mut InMemoryUnitOfWork, today: Date) -> Vec<LeasingEvent> {
        let outcome = outcome_on(uow, today);
        assert_eq!(outcome.skipped, Vec::new());
        outcome.events
    }

    fn seeded(leases: Vec<Lease>) -> InMemoryUnitOfWork {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            for lease in leases {
                LeaseRepository::insert(tx, lease)?;
            }
            Ok(Vec::new())
        })
        .unwrap();
        uow
    }

    fn snapshot(uow: &InMemoryUnitOfWork) -> Vec<Option<Lease>> {
        (1..=5).map(|raw| uow.lease(id(raw)).cloned()).collect()
    }

    fn renewed_events(predecessor_end: Date) -> Vec<LeasingEvent> {
        vec![
            LeasingEvent::LeaseRenewed(LeaseRenewed {
                predecessor_id: id(1),
                renewal_id: id(2),
            }),
            LeasingEvent::LeaseActivated(LeaseActivated { lease_id: id(2) }),
            LeasingEvent::LeaseEnded(LeaseEnded {
                lease_id: id(1),
                reason: EndReason::Renewed,
                actual_end: Some(predecessor_end),
            }),
        ]
    }

    #[test]
    fn slice1_activating_a_renewal_ends_the_predecessor_as_renewed_in_the_same_run() {
        let mut uow = seeded(vec![first_year(), renewal_of_first_year(RENEWAL_START)]);

        let events = activate_on(&mut uow, RENEWAL_START);

        let predecessor = uow.lease(id(1)).unwrap();
        let renewal = uow.lease(id(2)).unwrap();
        assert_eq!(events, renewed_events(date!(2027 - 03 - 14)));
        assert_eq!(predecessor.status(), LeaseStatus::Ended);
        assert_eq!(predecessor.end_reason(), Some(EndReason::Renewed));
        assert_eq!(
            predecessor.actual_end(),
            renewal.term().start().previous_day()
        );
        assert_eq!(renewal.status(), LeaseStatus::Active);
    }

    #[test]
    fn renewal_starting_on_the_first_ends_the_predecessor_on_the_last_day_of_the_previous_month() {
        let mut uow = seeded(vec![
            first_year(),
            renewal_of_first_year(date!(2027 - 03 - 01)),
        ]);

        let events = activate_on(&mut uow, date!(2027 - 03 - 05));

        assert_eq!(events, renewed_events(date!(2027 - 02 - 28)));
        assert_eq!(
            uow.lease(id(1)).unwrap().actual_end(),
            Some(date!(2027 - 02 - 28))
        );
    }

    #[test]
    fn renewal_activation_failure_rolls_back_both_leases() {
        let mut uow = seeded(vec![first_year(), renewal_of_first_year(RENEWAL_START)]);
        let before = snapshot(&uow);
        let fail_on_end = |event: &LeasingEvent, tx: &mut dyn UnitOfWorkTransaction| match event {
            LeasingEvent::LeaseEnded(_) => {
                assert_eq!(
                    LeaseRepository::get(tx, id(2))?.unwrap().status(),
                    LeaseStatus::Active
                );
                assert_eq!(
                    LeaseRepository::get(tx, id(1))?.unwrap().status(),
                    LeaseStatus::Ended
                );
                Err(AppError::HandlerFailed("ledger unavailable".into()))
            }
            _ => Ok(()),
        };

        let result = uow.run(
            |tx| {
                let outcome = activate_due_leases(tx, &FixedClock::new(RENEWAL_START))?;
                Ok(((), outcome.events))
            },
            &[&fail_on_end],
        );

        assert_eq!(
            result,
            Err(AppError::HandlerFailed("ledger unavailable".into()))
        );
        assert_eq!(snapshot(&uow), before);
        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Active);
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
    }

    #[test]
    fn running_the_activator_twice_changes_nothing_the_second_time() {
        let mut uow = seeded(vec![
            first_year(),
            renewal_of_first_year(RENEWAL_START),
            signed_elsewhere(3, date!(2027 - 01 - 01)),
            signed_elsewhere(4, RENEWAL_START.next_day().unwrap()),
        ]);

        let first = activate_on(&mut uow, RENEWAL_START);
        let after_first = snapshot(&uow);
        let second = activate_on(&mut uow, RENEWAL_START);

        assert_eq!(first.len(), 4);
        assert_eq!(second, Vec::new());
        assert_eq!(snapshot(&uow), after_first);
        assert_eq!(uow.lease(id(4)).unwrap().status(), LeaseStatus::Signed);
    }

    #[test]
    fn holdover_lease_past_its_end_stays_active() {
        let mut uow = seeded(vec![first_year()]);

        let events = activate_on(&mut uow, date!(2027 - 09 - 01));

        let lease = uow.lease(id(1)).unwrap();
        assert_eq!(events, Vec::new());
        assert_eq!(lease.status(), LeaseStatus::Active);
        assert_eq!(lease.end_reason(), None);
    }

    #[test]
    fn draft_and_ended_leases_are_skipped_without_error() {
        let mut ended = first_year();
        ended.end(date!(2026 - 12 - 31)).unwrap();
        let draft = Lease::draft(terms(
            3,
            OTHER_UNIT,
            date!(2026 - 06 - 01),
            date!(2027 - 05 - 31),
        ))
        .unwrap();
        let mut uow = seeded(vec![ended, draft]);
        let before = snapshot(&uow);

        let events = activate_on(&mut uow, RENEWAL_START);

        assert_eq!(events, Vec::new());
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn renewal_of_an_already_ended_predecessor_activates_alone() {
        let mut uow = seeded(vec![
            first_year(),
            renewal_of_first_year(RENEWAL_START),
            signed_elsewhere(3, date!(2027 - 02 - 01)),
        ]);
        run(&mut uow, |tx| end_lease(tx, id(1), date!(2027 - 01 - 31))).unwrap();

        let events = activate_on(&mut uow, RENEWAL_START);

        assert_eq!(
            events,
            vec![
                LeasingEvent::LeaseActivated(LeaseActivated { lease_id: id(3) }),
                LeasingEvent::LeaseActivated(LeaseActivated { lease_id: id(2) }),
            ]
        );
        let predecessor = uow.lease(id(1)).unwrap();
        assert_eq!(predecessor.end_reason(), Some(EndReason::Terminated));
        assert_eq!(predecessor.actual_end(), Some(date!(2027 - 01 - 31)));
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Active);
        assert_eq!(uow.lease(id(3)).unwrap().status(), LeaseStatus::Active);
    }

    fn signed_on_unit(raw: u64, start: Date, end: Date) -> Lease {
        signed(Lease::draft(terms(raw, UNIT, start, end)).unwrap())
    }

    #[test]
    fn inv_l15_back_to_back_leases_activate_the_first_and_skip_the_second_in_one_run() {
        let mut uow = seeded(vec![
            signed_on_unit(1, date!(2027 - 01 - 01), date!(2027 - 01 - 31)),
            signed_on_unit(2, date!(2027 - 02 - 01), date!(2027 - 02 - 28)),
            signed_elsewhere(3, date!(2027 - 02 - 01)),
        ]);

        let outcome = outcome_on(&mut uow, date!(2027 - 02 - 10));

        assert_eq!(outcome.skipped, vec![id(2)]);
        assert_eq!(
            outcome.events,
            vec![
                LeasingEvent::LeaseActivated(LeaseActivated { lease_id: id(1) }),
                LeasingEvent::LeaseActivated(LeaseActivated { lease_id: id(3) }),
            ]
        );
        let blocking = uow.lease(id(1)).unwrap();
        assert_eq!(blocking.status(), LeaseStatus::Active);
        assert_eq!(blocking.end_reason(), None);
        assert_eq!(blocking.actual_end(), None);
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
        assert_eq!(uow.lease(id(3)).unwrap().status(), LeaseStatus::Active);
    }

    #[test]
    fn inv_l15_a_lease_already_active_on_the_unit_blocks_a_due_lease_and_stays_untouched() {
        let mut uow = seeded(vec![
            first_year(),
            signed_on_unit(2, RENEWAL_START, date!(2028 - 03 - 14)),
            signed_elsewhere(3, RENEWAL_START),
        ]);

        let outcome = outcome_on(&mut uow, RENEWAL_START);

        assert_eq!(outcome.skipped, vec![id(2)]);
        assert_eq!(
            outcome.events,
            vec![LeasingEvent::LeaseActivated(LeaseActivated {
                lease_id: id(3)
            })]
        );
        let blocking = uow.lease(id(1)).unwrap();
        assert_eq!(blocking.status(), LeaseStatus::Active);
        assert_eq!(blocking.end_reason(), None);
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
    }

    #[test]
    fn inv_l15_a_renewal_is_not_blocked_by_its_own_active_predecessor() {
        let mut uow = seeded(vec![
            first_year(),
            renewal_of_first_year(RENEWAL_START),
            signed_elsewhere(3, RENEWAL_START),
        ]);

        let outcome = outcome_on(&mut uow, RENEWAL_START);

        assert_eq!(outcome.skipped, Vec::new());
        let mut expected = renewed_events(date!(2027 - 03 - 14));
        expected.push(LeasingEvent::LeaseActivated(LeaseActivated {
            lease_id: id(3),
        }));
        assert_eq!(outcome.events, expected);
        let predecessor = uow.lease(id(1)).unwrap();
        assert_eq!(predecessor.status(), LeaseStatus::Ended);
        assert_eq!(predecessor.end_reason(), Some(EndReason::Renewed));
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Active);
        assert_eq!(uow.lease(id(3)).unwrap().status(), LeaseStatus::Active);
    }

    #[test]
    fn inv_l15_a_skipped_lease_activates_once_the_blocking_lease_is_ended() {
        let mut uow = seeded(vec![
            first_year(),
            signed_on_unit(2, RENEWAL_START, date!(2028 - 03 - 14)),
        ]);
        assert_eq!(outcome_on(&mut uow, RENEWAL_START).skipped, vec![id(2)]);
        run(&mut uow, |tx| {
            end_lease(tx, id(1), RENEWAL_START.previous_day().unwrap())
        })
        .unwrap();

        let outcome = outcome_on(&mut uow, RENEWAL_START);

        assert_eq!(outcome.skipped, Vec::new());
        assert_eq!(
            outcome.events,
            vec![LeasingEvent::LeaseActivated(LeaseActivated {
                lease_id: id(2)
            })]
        );
    }

    #[test]
    fn activation_reports_a_storage_fault_instead_of_activating_nothing() {
        let result = activate_due_leases(&mut BrokenLeases, &FixedClock::new(RENEWAL_START));

        assert_eq!(result, Err(storage_fault()));
    }
}
