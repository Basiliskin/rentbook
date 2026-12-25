use time::Date;

use crate::application::AppError;
use crate::billing::application::LastPostedRentPeriodQuery;
use crate::leasing::domain::{
    Lease, LeaseOverlapPolicy, LeaseStatus, LeasingError, LeasingEvent, NewLease, Tenant,
    TenantDetails,
};
use crate::properties::application::UnitLookup;
use crate::shared::{LeaseId, Money, RentPeriod, RentPeriodError, TenantId};

use super::ports::{LeaseRepository, TenantRepository};

/// Refuses a unit or tenant that is not on record before anything is written.
pub fn draft_lease(
    leases: &mut dyn LeaseRepository,
    units: &dyn UnitLookup,
    tenants: &dyn TenantRepository,
    new: NewLease,
) -> Result<Vec<LeasingEvent>, AppError> {
    require_on_record(units, tenants, &new)?;
    leases.insert(Lease::draft(new)?)?;
    Ok(Vec::new())
}

fn require_on_record(
    units: &dyn UnitLookup,
    tenants: &dyn TenantRepository,
    new: &NewLease,
) -> Result<(), AppError> {
    if !units.unit_exists(new.unit_id)? {
        return Err(LeasingError::UnknownUnit(new.unit_id).into());
    }
    for &tenant_id in &new.tenant_ids {
        if tenants.get(tenant_id)?.is_none() {
            return Err(LeasingError::UnknownTenant(tenant_id).into());
        }
    }
    Ok(())
}

/// INV-L17 is checked against the unit's leases as staged in this transaction, so two renewals
/// drafted in quick succession cannot both be pending.
pub fn draft_renewal(
    leases: &mut dyn LeaseRepository,
    units: &dyn UnitLookup,
    tenants: &dyn TenantRepository,
    prior_id: LeaseId,
    new: NewLease,
    today: Date,
) -> Result<Vec<LeasingEvent>, AppError> {
    let prior = load(leases, prior_id)?;
    require_on_record(units, tenants, &new)?;
    if new.term.start() < today {
        return Err(LeasingError::RenewalStartsInPast.into());
    }
    let renewal = Lease::draft_renewal(&prior, new)?;
    let already_pending = leases.leases_on_unit(prior.unit_id())?.iter().any(|lease| {
        lease.renewed_from_id() == Some(prior_id)
            && matches!(lease.status(), LeaseStatus::Draft | LeaseStatus::Signed)
    });
    if already_pending {
        return Err(LeasingError::RenewalAlreadyPending.into());
    }
    leases.insert(renewal)?;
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

/// Sets or clears the notice period; it changes nothing else about the lease.
pub fn set_notice_period(
    leases: &mut dyn LeaseRepository,
    lease_id: LeaseId,
    notice_days: Option<u16>,
) -> Result<Vec<LeasingEvent>, AppError> {
    let mut lease = load(leases, lease_id)?;
    lease.set_notice_days(notice_days)?;
    leases.save(lease)?;
    Ok(Vec::new())
}

pub fn add_tenant(
    tenants: &mut dyn TenantRepository,
    details: TenantDetails,
) -> Result<TenantId, AppError> {
    let id = tenants.next_id()?;
    tenants.insert(Tenant::new(id, details)?)?;
    Ok(id)
}

pub fn edit_tenant(
    tenants: &mut dyn TenantRepository,
    tenant_id: TenantId,
    details: TenantDetails,
) -> Result<(), AppError> {
    let mut tenant = tenants
        .get(tenant_id)?
        .ok_or(AppError::TenantNotFound(tenant_id))?;
    tenant.edit(details)?;
    tenants.save(tenant)?;
    Ok(())
}

fn load(leases: &dyn LeaseRepository, lease_id: LeaseId) -> Result<Lease, AppError> {
    leases
        .get(lease_id)?
        .ok_or(AppError::LeaseNotFound(lease_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::broken_storage::{
        storage_fault, BrokenLeases, BrokenTenants, BrokenUnitLookup,
    };
    use crate::application::contract::{InMemoryTenants, KnownUnits};
    use crate::application::{InMemoryUnitOfWork, UnitOfWorkTransaction};
    use crate::leasing::domain::EndReason;
    use crate::shared::{Currency, DateRange, UnitId};
    use time::macros::date;

    const UNIT: u64 = 10;
    const OTHER_UNIT: u64 = 20;
    const TENANT: u64 = 100;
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
            tenant_ids: vec![TenantId::from_raw(TENANT)],
            term: DateRange::new(start, end).unwrap(),
            rent: shekels(450_000),
            due_day: 1,
            deposit: shekels(900_000),
            notice_days: None,
        }
    }

    fn units() -> KnownUnits {
        KnownUnits::new([UnitId::from_raw(UNIT), UnitId::from_raw(OTHER_UNIT)])
    }

    fn tenants() -> InMemoryTenants {
        InMemoryTenants::with_ids([TenantId::from_raw(TENANT)])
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
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)
        })
        .unwrap();
        run(&mut uow, |tx| {
            draft_lease(
                tx,
                &units(),
                &tenants(),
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
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))?;
            sign_lease(tx, id(1), TODAY)?;
            draft_lease(
                tx,
                &units(),
                &tenants(),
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
                &units(),
                &tenants(),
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
                &units(),
                &tenants(),
                id(1),
                terms(2, UNIT, date!(2027 - 03 - 01), date!(2028 - 02 - 29)),
                TODAY,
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
            draft_lease(tx, &units(), &tenants(), first_year(2, UNIT))?;
            sign_lease(tx, id(2), TODAY)
        });

        assert!(result.is_ok());
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
    }

    #[test]
    fn drafting_the_same_lease_id_twice_keeps_the_first_draft() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))
        })
        .unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            draft_lease(tx, &units(), &tenants(), first_year(1, OTHER_UNIT))
        });

        assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
        assert_eq!(snapshot(&uow), before);
        assert_eq!(uow.lease(id(1)).unwrap().unit_id(), UnitId::from_raw(UNIT));
    }

    fn renew(
        tx: &mut dyn UnitOfWorkTransaction,
        prior: u64,
        new: NewLease,
    ) -> Result<Vec<LeasingEvent>, AppError> {
        draft_renewal(tx, &units(), &tenants(), id(prior), new, TODAY)
    }

    fn second_year(raw: u64) -> NewLease {
        terms(raw, UNIT, date!(2027 - 03 - 15), date!(2028 - 03 - 14))
    }

    fn renewed_once() -> InMemoryUnitOfWork {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        run(&mut uow, |tx| renew(tx, 1, second_year(2))).unwrap();
        uow
    }

    fn already_pending() -> Result<Vec<LeasingEvent>, AppError> {
        Err(LeasingError::RenewalAlreadyPending.into())
    }

    #[test]
    fn drafting_a_renewal_twice_or_for_an_unknown_lease_is_rejected() {
        let mut uow = renewed_once();
        let before = snapshot(&uow);

        let again = run(&mut uow, |tx| renew(tx, 1, second_year(3)));
        let unknown = run(&mut uow, |tx| renew(tx, 9, first_year(4, UNIT)));
        let unknown_with_unknown_unit = run(&mut uow, |tx| renew(tx, 9, first_year(4, 99)));

        assert_eq!(again, already_pending());
        assert_eq!(unknown, Err(AppError::LeaseNotFound(id(9))));
        assert_eq!(
            unknown_with_unknown_unit,
            Err(AppError::LeaseNotFound(id(9)))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn inv_l17_a_second_renewal_is_refused_while_the_first_is_draft() {
        let mut uow = renewed_once();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| renew(tx, 1, second_year(3)));

        assert_eq!(result, already_pending());
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Draft);
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn inv_l17_a_second_renewal_is_refused_while_the_first_is_signed() {
        let mut uow = renewed_once();
        run(&mut uow, |tx| sign_lease(tx, id(2), TODAY)).unwrap();
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| renew(tx, 1, second_year(3)));

        assert_eq!(result, already_pending());
        assert_eq!(uow.lease(id(2)).unwrap().status(), LeaseStatus::Signed);
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn inv_l17_a_renewal_is_allowed_after_the_first_was_cancelled() {
        let mut uow = renewed_once();
        run(&mut uow, |tx| {
            sign_lease(tx, id(2), TODAY)?;
            cancel_lease(tx, id(2), TODAY)
        })
        .unwrap();

        let result = run(&mut uow, |tx| renew(tx, 1, second_year(3)));

        assert_eq!(result, Ok(Vec::new()));
        assert_eq!(
            uow.lease(id(2)).unwrap().end_reason(),
            Some(EndReason::Cancelled)
        );
        assert_eq!(uow.lease(id(3)).unwrap().renewed_from_id(), Some(id(1)));
    }

    #[test]
    fn inv_l17_a_second_renewal_drafted_in_the_same_run_is_refused() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            renew(tx, 1, second_year(2))?;
            renew(tx, 1, second_year(3))
        });

        assert_eq!(result, already_pending());
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn inv_l18_a_renewal_starting_yesterday_is_refused() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);

        let result = run(&mut uow, |tx| {
            renew(
                tx,
                1,
                terms(2, UNIT, date!(2026 - 02 - 28), date!(2027 - 02 - 27)),
            )
        });

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::RenewalStartsInPast))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn inv_l18_a_renewal_starting_today_is_accepted() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);

        let result = run(&mut uow, |tx| {
            renew(tx, 1, terms(2, UNIT, TODAY, date!(2027 - 02 - 28)))
        });

        assert_eq!(result, Ok(Vec::new()));
        assert_eq!(uow.lease(id(2)).unwrap().term().start(), TODAY);
    }

    #[test]
    fn draft_renewal_refuses_a_unit_that_is_not_on_record_and_writes_nothing() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);
        let no_units = KnownUnits::new([]);

        let result = run(&mut uow, |tx| {
            draft_renewal(tx, &no_units, &tenants(), id(1), second_year(2), TODAY)
        });

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::UnknownUnit(
                UnitId::from_raw(UNIT)
            )))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn draft_renewal_refuses_an_unknown_second_of_two_tenants_and_writes_nothing() {
        let mut uow = seeded(vec![active(Lease::draft(first_year(1, UNIT)).unwrap())]);
        let before = snapshot(&uow);
        let new = NewLease {
            tenant_ids: vec![TenantId::from_raw(TENANT), TenantId::from_raw(101)],
            ..second_year(2)
        };

        let result = run(&mut uow, |tx| renew(tx, 1, new));

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::UnknownTenant(
                TenantId::from_raw(101)
            )))
        );
        assert_eq!(snapshot(&uow), before);
    }

    #[test]
    fn signing_a_lease_twice_fails_without_a_second_event() {
        let mut uow = InMemoryUnitOfWork::new();
        let first = run(&mut uow, |tx| {
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))?;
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
        run(&mut uow, |tx| {
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))
        })
        .unwrap();

        let result = run(&mut uow, |tx| discard_lease(tx, id(1)));

        assert_eq!(result, Ok(Vec::new()));
        assert_eq!(uow.lease(id(1)), None);
    }

    #[test]
    fn discard_keeps_a_signed_lease() {
        let mut uow = InMemoryUnitOfWork::new();
        run(&mut uow, |tx| {
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))?;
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
            draft_lease(tx, &units(), &tenants(), first_year(1, UNIT))?;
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
            let predecessor = active(
                Lease::draft(terms(
                    9,
                    raw * 10,
                    date!(2025 - 03 - 15),
                    date!(2026 - 03 - 14),
                ))
                .unwrap(),
            );
            active(
                Lease::draft_renewal(
                    &predecessor,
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

        assert_eq!(
            draft_lease(leases, &units(), &tenants(), first_year(1, UNIT)),
            fault
        );
        assert_eq!(
            draft_renewal(
                leases,
                &units(),
                &tenants(),
                id(1),
                first_year(2, UNIT),
                TODAY
            ),
            fault
        );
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

    /// Drafts in a fresh unit of work and returns the outcome with the leases staged afterwards.
    fn draft_in_fresh_store(
        units: &dyn UnitLookup,
        tenants: &dyn TenantRepository,
        new: NewLease,
    ) -> (Result<Vec<LeasingEvent>, AppError>, Vec<Lease>) {
        InMemoryUnitOfWork::new()
            .run(
                |tx| {
                    let drafted = draft_lease(tx, units, tenants, new);
                    let staged = LeaseRepository::all(tx)?;
                    Ok(((drafted, staged), Vec::<LeasingEvent>::new()))
                },
                &[],
            )
            .unwrap()
    }

    fn with_tenants(raw: &[u64]) -> NewLease {
        NewLease {
            tenant_ids: raw.iter().copied().map(TenantId::from_raw).collect(),
            ..first_year(1, UNIT)
        }
    }

    #[test]
    fn draft_lease_refuses_a_unit_that_is_not_on_record_and_writes_nothing() {
        let (result, staged) = draft_in_fresh_store(&units(), &tenants(), first_year(1, 99));

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::UnknownUnit(
                UnitId::from_raw(99)
            )))
        );
        assert!(staged.is_empty());
    }

    #[test]
    fn draft_lease_refuses_an_unknown_first_tenant_and_writes_nothing() {
        let (result, staged) =
            draft_in_fresh_store(&units(), &tenants(), with_tenants(&[999, TENANT]));

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::UnknownTenant(
                TenantId::from_raw(999)
            )))
        );
        assert!(staged.is_empty());
    }

    #[test]
    fn draft_lease_refuses_an_unknown_second_of_two_tenants_and_writes_nothing() {
        let (result, staged) =
            draft_in_fresh_store(&units(), &tenants(), with_tenants(&[TENANT, 101]));

        assert_eq!(
            result,
            Err(AppError::Leasing(LeasingError::UnknownTenant(
                TenantId::from_raw(101)
            )))
        );
        assert!(staged.is_empty());
    }

    #[test]
    fn draft_lease_reports_a_lookup_storage_fault_instead_of_an_unknown_unit_or_tenant() {
        let (unit_fault, unit_staged) =
            draft_in_fresh_store(&BrokenUnitLookup, &tenants(), first_year(1, UNIT));
        let (tenant_fault, tenant_staged) =
            draft_in_fresh_store(&units(), &BrokenTenants, first_year(1, UNIT));

        assert_eq!(unit_fault, Err(storage_fault()));
        assert_eq!(tenant_fault, Err(storage_fault()));
        assert!(unit_staged.is_empty() && tenant_staged.is_empty());
    }

    #[test]
    fn draft_lease_with_two_known_tenants_is_stored() {
        let mut tenants = tenants();
        add_tenant(&mut tenants, details("Second tenant")).unwrap();
        let (result, staged) =
            draft_in_fresh_store(&units(), &tenants, with_tenants(&[TENANT, 101]));

        assert_eq!(result, Ok(Vec::new()));
        assert_eq!(staged.len(), 1);
    }

    fn details(display_name: &str) -> TenantDetails {
        TenantDetails {
            display_name: display_name.into(),
            phone: Some("050-0000000".into()),
            ..TenantDetails::default()
        }
    }

    #[test]
    fn add_tenant_assigns_the_next_id_and_stores_the_details() {
        let mut tenants = InMemoryTenants::default();

        let first = add_tenant(&mut tenants, details("Dana Levi")).unwrap();
        let second = add_tenant(&mut tenants, details("Yossi Cohen")).unwrap();

        assert_eq!((first.raw(), second.raw()), (1, 2));
        let stored = tenants.get(first).unwrap().unwrap();
        assert_eq!(stored.display_name(), "Dana Levi");
        assert_eq!(stored.phone(), Some("050-0000000"));
    }

    #[test]
    fn add_and_edit_tenant_refuse_a_blank_or_whitespace_name() {
        let mut tenants = tenants();
        let existing = TenantId::from_raw(TENANT);
        let empty_name = AppError::Leasing(LeasingError::EmptyTenantName);

        for blank in ["", "   "] {
            assert_eq!(
                add_tenant(&mut tenants, details(blank)),
                Err(empty_name.clone())
            );
            assert_eq!(
                edit_tenant(&mut tenants, existing, details(blank)),
                Err(empty_name.clone())
            );
        }
        assert_eq!(tenants.all().unwrap().len(), 1);
        assert_eq!(
            tenants.get(existing).unwrap().unwrap().display_name(),
            "Tenant 100"
        );
    }

    #[test]
    fn edit_tenant_replaces_the_details() {
        let mut tenants = tenants();
        let existing = TenantId::from_raw(TENANT);

        edit_tenant(&mut tenants, existing, details("Dana Levi")).unwrap();

        let stored = tenants.get(existing).unwrap().unwrap();
        assert_eq!(stored.display_name(), "Dana Levi");
        assert_eq!(stored.phone(), Some("050-0000000"));
    }

    #[test]
    fn edit_tenant_on_an_unknown_id_is_not_found() {
        let mut tenants = tenants();
        let missing = TenantId::from_raw(999);

        assert_eq!(
            edit_tenant(&mut tenants, missing, details("Dana Levi")),
            Err(AppError::TenantNotFound(missing))
        );
    }

    #[test]
    fn tenant_commands_report_a_storage_fault() {
        let tenants = &mut BrokenTenants;

        assert_eq!(
            add_tenant(tenants, details("Dana Levi")),
            Err(storage_fault())
        );
        assert_eq!(
            edit_tenant(tenants, TenantId::from_raw(TENANT), details("Dana Levi")),
            Err(storage_fault())
        );
    }
}
