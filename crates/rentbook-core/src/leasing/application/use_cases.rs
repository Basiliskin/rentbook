use time::Date;

use crate::application::AppError;
use crate::billing::application::LastPostedRentPeriodQuery;
use crate::leasing::domain::{Lease, LeaseOverlapPolicy, LeasingError, LeasingEvent, NewLease};
use crate::shared::{LeaseId, Money, RentPeriod, RentPeriodError};

use super::ports::LeaseRepository;

pub fn draft_lease(
    leases: &mut dyn LeaseRepository,
    new: NewLease,
) -> Result<Vec<LeasingEvent>, AppError> {
    leases.insert(Lease::draft(new)?)?;
    Ok(Vec::new())
}

pub fn draft_renewal(
    leases: &mut dyn LeaseRepository,
    prior_id: LeaseId,
    new: NewLease,
) -> Result<Vec<LeasingEvent>, AppError> {
    load(leases, prior_id)?;
    leases.insert(Lease::draft_renewal(prior_id, new)?)?;
    Ok(Vec::new())
}

/// INV-L2 is checked against every lease on the unit as staged in this transaction, before
/// anything is written.
pub fn sign_lease(
    leases: &mut dyn LeaseRepository,
    lease_id: LeaseId,
    today: Date,
) -> Result<Vec<LeasingEvent>, AppError> {
    let mut lease = load(leases, lease_id)?;
    LeaseOverlapPolicy::check(&lease, &leases.leases_on_unit(lease.unit_id())?, today)?;
    let signed = lease.sign()?;
    leases.save(lease)?;
    Ok(vec![LeasingEvent::LeaseSigned(signed)])
}

pub fn cancel_lease(
    leases: &mut dyn LeaseRepository,
    lease_id: LeaseId,
    today: Date,
) -> Result<Vec<LeasingEvent>, AppError> {
    let mut lease = load(leases, lease_id)?;
    let ended = lease.cancel(today)?;
    leases.save(lease)?;
    Ok(vec![LeasingEvent::LeaseEnded(ended)])
}

pub fn end_lease(
    leases: &mut dyn LeaseRepository,
    lease_id: LeaseId,
    actual_end: Date,
) -> Result<Vec<LeasingEvent>, AppError> {
    let mut lease = load(leases, lease_id)?;
    let ended = lease.end(actual_end)?;
    leases.save(lease)?;
    Ok(vec![LeasingEvent::LeaseEnded(ended)])
}

pub fn discard_lease(
    leases: &mut dyn LeaseRepository,
    lease_id: LeaseId,
) -> Result<Vec<LeasingEvent>, AppError> {
    let lease = load(leases, lease_id)?;
    if !lease.can_discard() {
        return Err(LeasingError::InvalidTransition {
            status: lease.status(),
            operation: "discard",
        }
        .into());
    }
    leases.remove(lease_id)?;
    Ok(Vec::new())
}

pub fn change_rent(
    leases: &mut dyn LeaseRepository,
    last_posted: &dyn LastPostedRentPeriodQuery,
    lease_id: LeaseId,
    effective_from: RentPeriod,
    amount: Money,
) -> Result<Vec<LeasingEvent>, AppError> {
    let mut lease = load(leases, lease_id)?;
    let first_unposted = match last_posted.last_posted_period(lease_id)? {
        Some(last) => last
            .next()
            .ok_or(LeasingError::Period(RentPeriodError::OutOfRange {
                year: last.year() + 1,
                month: 1,
            }))?,
        None => lease.rent_schedule().entries()[0].effective_from(),
    };
    let changed = lease.change_rent(effective_from, amount, first_unposted)?;
    leases.save(lease)?;
    Ok(vec![LeasingEvent::RentChanged(changed)])
}

fn load(leases: &dyn LeaseRepository, lease_id: LeaseId) -> Result<Lease, AppError> {
    leases
        .get(lease_id)?
        .ok_or(AppError::LeaseNotFound(lease_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLeases};
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::leasing::domain::{EndReason, LeaseStatus};
    use crate::shared::{Currency, DateRange, TenantId, UnitId};
    use time::macros::date;

    const UNIT: u64 = 10;
    const OTHER_UNIT: u64 = 20;
    const TODAY: Date = date!(2026 - 03 - 01);

    struct LastPosted(Option<RentPeriod>);

    impl LastPostedRentPeriodQuery for LastPosted {
        fn last_posted_period(&self, _: LeaseId) -> Result<Option<RentPeriod>, AppError> {
            Ok(self.0)
        }
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn id(raw: u64) -> LeaseId {
        LeaseId::from_raw(raw)
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    fn terms(raw: u64, unit: u64, start: Date, end: Date) -> NewLease {
        NewLease {
            id: id(raw),
            unit_id: UnitId::from_raw(unit),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(start, end).unwrap(),
            rent: shekels(450_000),
            due_day: 1,
            deposit: shekels(900_000),
        }
    }

    fn first_year(raw: u64, unit: u64) -> NewLease {
        terms(raw, unit, date!(2026 - 03 - 15), date!(2027 - 03 - 14))
    }

    fn active(mut lease: Lease) -> Lease {
        lease.sign().unwrap();
        lease.activate(lease.term().start()).unwrap();
        lease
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

    fn overlap(lease: u64, conflicting: u64) -> AppError {
        AppError::Leasing(LeasingError::LeaseOverlap {
            lease_id: id(lease),
            conflicting_lease_id: id(conflicting),
        })
    }

    #[test]
    fn slice1_signing_a_lease_that_overlaps_a_signed_lease_is_rejected_and_changes_nothing() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            draft_lease(tx, first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)
        })
        .unwrap();
        run(&mut uow, |tx| {
            draft_lease(
                tx,
                terms(2, UNIT, date!(2026 - 09 - 01), date!(2027 - 08 - 31)),
            )
        })
        .unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| sign_lease(tx, id(2), TODAY));

        assert_eq!(result, Err(overlap(2, 1)));
        assert_eq!(snapshot(&uow), before);
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Draft);
    }

    #[test]
    fn slice1_overlap_check_sees_a_lease_signed_earlier_in_the_same_run() {
        let mut uow = InMemoryUnitOfWork::new();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            draft_lease(tx, first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)?;
            draft_lease(
                tx,
                terms(2, UNIT, date!(2026 - 09 - 01), date!(2027 - 08 - 31)),
            )?;
            sign_lease(tx, id(2), TODAY)
        });

        assert_eq!(result, Err(overlap(2, 1)));
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn slice1_signing_a_lease_that_overlaps_an_active_lease_is_rejected() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        run(&mut uow, |tx| {
            draft_lease(
                tx,
                terms(2, UNIT, date!(2026 - 06 - 01), date!(2027 - 05 - 31)),
            )
        })
        .unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| sign_lease(tx, id(2), TODAY));

        assert_eq!(result, Err(overlap(2, 1)));
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn slice1_renewal_overlapping_only_its_active_predecessor_is_accepted() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);

        let result = run(&mut uow, |tx| {
            draft_renewal(
                tx,
                id(1),
                terms(2, UNIT, date!(2027 - 03 - 01), date!(2028 - 02 - 29)),
            )?;
            sign_lease(tx, id(2), TODAY)
        });

        assert_eq!(
            result,
            Ok(vec![LeasingEvent::LeaseSigned(
                crate::leasing::domain::LeaseSigned { lease_id: id(2) }
            )])
        );
        let renewal = uow.lease(id(2)).unwrap();
        assert_eq!(renewal.status(), LeaseStatus::Signed);
        assert_eq!(renewal.renewed_from_id(), Some(id(1)));
        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Active);
    }

    #[test]
    fn leases_on_another_unit_do_not_block_signing() {
        let mut uow = seeded(vec![active(
            Lease::draft(first_year(1, OTHER_UNIT)).unwrap(),
        )]);

        let result = run(&mut uow, |tx| {
            draft_lease(tx, first_year(2, UNIT))?;
            sign_lease(tx, id(2), TODAY)
        });

        assert!(result.is_ok());
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
    }

    #[test]
    fn drafting_the_same_lease_id_twice_keeps_the_first_draft() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| draft_lease(tx, first_year(1, UNIT))).unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| draft_lease(tx, first_year(1, OTHER_UNIT)));

        assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
        assert_eq!(snapshot(&uow), before);
        assert_eq!(uow.lease(id(1)).unwrap().unit_id(), UnitId::from_raw(UNIT));
    }

    #[test]
    fn drafting_a_renewal_twice_or_for_an_unknown_lease_is_rejected() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let renewal = || terms(2, UNIT, date!(2027 - 03 - 01), date!(2028 - 02 - 29));
        run(&mut uow, |tx| draft_renewal(tx, id(1), renewal())).unwrap();
        let before = snapshot(&uow);

        let again = run(&mut uow, |tx| draft_renewal(tx, id(1), renewal()));
        let unknown = run(&mut uow, |tx| draft_renewal(tx, id(9), first_year(3, UNIT)));

        assert_eq!(again, Err(AppError::LeaseAlreadyExists(id(2))));
        assert_eq!(unknown, Err(AppError::LeaseNotFound(id(9))));
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn signing_a_lease_twice_fails_without_a_second_event() {
        let mut uow = InMemoryUnitOfWork::new();
        let first = run(&mut uow, |tx| {
            draft_lease(tx, first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)
        });
        let before = snapshot(&uow);

        let second = run(&mut uow, |tx| sign_lease(tx, id(1), TODAY));

        assert_eq!(first.unwrap().len(), 1);
        assert_eq!(
            second,
            Err(AppError::Leasing(LeasingError::InvalidTransition {
                status: LeaseStatus::Signed,
                operation: "sign",
            }))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn every_command_on_an_unknown_lease_is_not_found() {
        let mut uow = InMemoryUnitOfWork::new();
        let missing = Err(AppError::LeaseNotFound(id(9)));

        assert_eq!(run(&mut uow, |tx| sign_lease(tx, id(9), TODAY)), missing);
        assert_eq!(run(&mut uow, |tx| cancel_lease(tx, id(9), TODAY)), missing);
        assert_eq!(run(&mut uow, |tx| end_lease(tx, id(9), TODAY)), missing);
        assert_eq!(run(&mut uow, |tx| discard_lease(tx, id(9))), missing);
        assert_eq!(
            run(&mut uow, |tx| change_rent(
                tx,
                &LastPosted(None),
                id(9),
                period("2026-06"),
                shekels(500_000)
            )),
            missing
        );
    }

    #[test]
    fn discard_removes_a_draft() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| draft_lease(tx, first_year(1, UNIT))).unwrap();

        let result = run(&mut uow, |tx| discard_lease(tx, id(1)));

        assert_eq!(result, Ok(Vec::new()));
        assert_eq!(uow.lease(id(1)), None);
    }

    #[test]
    fn discard_keeps_a_signed_lease() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            draft_lease(tx, first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)
        })
        .unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| discard_lease(tx, id(1)));

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::InvalidTransition {
                status: LeaseStatus::Signed,
                operation: "discard",
            }))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn cancel_ends_a_signed_lease_before_it_starts() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            draft_lease(tx, first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)
        })
        .unwrap();

        let events = run(&mut uow, |tx| cancel_lease(tx, id(1), TODAY)).unwrap();

        assert!(matches!(
            events.as_slice(),
            [LeasingEvent::LeaseEnded(ended)] if ended.reason == EndReason::Cancelled
        ));
        assert_eq!(uow.lease(id(1)).unwrap().status(), LeaseStatus::Ended);
    }

    #[test]
    fn end_lease_never_ends_a_renewal_as_renewed() {
        let renewal = |raw: u64| {
            active(
                Lease::draft_renewal(
                    id(9),
                    terms(raw, raw * 10, date!(2026 - 03 - 15), date!(2027 - 03 - 14)),
                )
                .unwrap(),
            )
        };
        let mut uow = seeded(vec![renewal(1), renewal(2)]);

        let early = run(&mut uow, |tx| end_lease(tx, id(1), date!(2026 - 09 - 30))).unwrap();
        let on_time = run(&mut uow, |tx| end_lease(tx, id(2), date!(2027 - 03 - 14))).unwrap();

        let reasons: Vec<EndReason> = [early, on_time]
            .iter()
            .flatten()
            .map(|event| match event {
                LeasingEvent::LeaseEnded(ended) => ended.reason,
                other => panic!("unexpected event {other:?}"),
            })
            .collect();
        assert_eq!(reasons, vec![EndReason::Terminated, EndReason::MovedOut]);
        assert_eq!(
            uow.lease(id(1)).unwrap().end_reason(),
            Some(EndReason::Terminated)
        );
    }

    #[test]
    fn change_rent_at_the_last_posted_period_is_retroactive() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            change_rent(
                tx,
                &LastPosted(Some(period("2026-05"))),
                id(1),
                period("2026-05"),
                shekels(500_000),
            )
        });

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::RetroactiveRentChange {
                effective_from: period("2026-05"),
                first_unposted: period("2026-06"),
            }))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn change_rent_from_the_period_after_the_last_posted_one_is_accepted() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);

        let result = run(&mut uow, |tx| {
            change_rent(
                tx,
                &LastPosted(Some(period("2026-05"))),
                id(1),
                period("2026-06"),
                shekels(500_000),
            )
        });

        assert!(matches!(
            result.as_deref(),
            Ok([LeasingEvent::RentChanged(changed)]) if changed.effective_from == period("2026-06")
        ));
        let schedule = uow.lease(id(1)).unwrap().rent_schedule().clone();
        assert_eq!(schedule.rent_for(period("2026-06")), Some(shekels(500_000)));
        assert_eq!(schedule.rent_for(period("2026-05")), Some(shekels(450_000)));
    }

    #[test]
    fn change_rent_with_nothing_posted_starts_from_the_first_schedule_period() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let nothing = LastPosted(None);

        let at_first = run(&mut uow, |tx| {
            change_rent(tx, &nothing, id(1), period("2026-03"), shekels(500_000))
        });
        let after_first = run(&mut uow, |tx| {
            change_rent(tx, &nothing, id(1), period("2026-04"), shekels(500_000))
        });

        assert_eq!(
            at_first,
            Err(AppError::Leasing(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-03"),
                latest: period("2026-03"),
            }))
        );
        assert!(after_first.is_ok());
    }

    #[test]
    fn change_rent_after_the_last_representable_period_is_an_error_not_a_panic() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);

        let result = run(&mut uow, |tx| {
            change_rent(
                tx,
                &LastPosted(Some(period("9999-12"))),
                id(1),
                period("9999-12"),
                shekels(500_000),
            )
        });

        assert!(matches!(
            result,
            Err(AppError::Leasing(LeasingError::Period(
                RentPeriodError::OutOfRange { .. }
            )))
        ));
    }

    #[test]
    fn every_command_reports_a_storage_fault_instead_of_a_missing_lease() {
        let leases = &mut BrokenLeases;
        let fault = Err(storage_fault());

        assert_eq!(draft_lease(leases, first_year(1, UNIT)), fault);
        assert_eq!(draft_renewal(leases, id(1), first_year(2, UNIT)), fault);
        assert_eq!(sign_lease(leases, id(1), TODAY), fault);
        assert_eq!(cancel_lease(leases, id(1), TODAY), fault);
        assert_eq!(end_lease(leases, id(1), TODAY), fault);
        assert_eq!(discard_lease(leases, id(1)), fault);
        assert_eq!(
            change_rent(
                leases,
                &LastPosted(None),
                id(1),
                period("2026-06"),
                shekels(500_000)
            ),
            fault
        );
    }

    struct BrokenLastPosted;

    impl LastPostedRentPeriodQuery for BrokenLastPosted {
        fn last_posted_period(&self, _: LeaseId) -> Result<Option<RentPeriod>, AppError> {
            Err(storage_fault())
        }
    }

    #[test]
    fn change_rent_fails_when_the_last_posted_period_cannot_be_read() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            change_rent(
                tx,
                &BrokenLastPosted,
                id(1),
                period("2026-06"),
                shekels(500_000),
            )
        });

        assert_eq!(result, Err(storage_fault()));
        assert_eq!(snapshot(&uow), before);
    }
}
