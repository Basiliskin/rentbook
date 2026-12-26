use time::Date;

use crate::application::AppError;
use crate::leasing::domain::{EndReason, Lease, LeaseStatus};
use crate::shared::{Currency, LeaseId, Money, RentPeriod};

use super::ports::LeaseRepository;

/// What rent posting needs to know about one lease: which periods are billable as of a
/// day and the rent in effect for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseToPost {
    pub lease_id: LeaseId,
    pub currency: Currency,
    pub due_day: u8,
    pub rents: Vec<(RentPeriod, Money)>,
}

/// Whether a lease is over and the day of the month its rent falls due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseStanding {
    pub lease_id: LeaseId,
    pub due_day: u8,
    pub ended: bool,
}

/// From when a lease's deposit may be settled with Deductions and Refunds (INV-B26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettlementStart {
    /// Not ended, or renewed: the deposit is still needed.
    Never,
    /// Ended without anyone moving in, so there is no move-out date to wait for.
    AtOnce,
    /// From the day the tenant moved out, which can still be ahead.
    MoveOut(Date),
}

/// What deposit records need to know about one lease: the deposit agreed in its terms, whether
/// it is still a Draft and from when the deposit may be settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepositTerms {
    pub lease_id: LeaseId,
    pub agreed: Money,
    pub draft: bool,
    pub settlement: SettlementStart,
}

/// Read-only view of lease terms for other modules; no Lease crosses it.
pub trait LeaseTermsQuery {
    /// Active leases (holdover included) and leases that actually ended; Draft, Signed and
    /// Cancelled leases are never listed.
    fn leases_to_post(&self, today: Date) -> Result<Vec<LeaseToPost>, AppError>;

    /// None for an unknown lease. A lease counts as ended for every end reason, Cancelled
    /// and Renewed included.
    fn lease_standing(&self, lease_id: LeaseId) -> Result<Option<LeaseStanding>, AppError>;

    /// None for an unknown lease. Only a Draft counts as draft; Signed, Active and Ended
    /// leases, whatever the end reason, do not.
    fn deposit_terms(&self, lease_id: LeaseId) -> Result<Option<DepositTerms>, AppError>;
}

pub struct RepositoryLeaseTerms<'a>(pub &'a dyn LeaseRepository);

impl LeaseTermsQuery for RepositoryLeaseTerms<'_> {
    fn leases_to_post(&self, today: Date) -> Result<Vec<LeaseToPost>, AppError> {
        Ok(self
            .0
            .all()?
            .iter()
            .filter(|lease| is_postable(lease))
            .map(|lease| to_post(lease, today))
            .collect())
    }

    fn lease_standing(&self, lease_id: LeaseId) -> Result<Option<LeaseStanding>, AppError> {
        Ok(self.0.get(lease_id)?.map(|lease| LeaseStanding {
            lease_id,
            due_day: lease.due_day(),
            ended: lease.status() == LeaseStatus::Ended,
        }))
    }

    fn deposit_terms(&self, lease_id: LeaseId) -> Result<Option<DepositTerms>, AppError> {
        Ok(self.0.get(lease_id)?.map(|lease| DepositTerms {
            lease_id,
            agreed: lease.deposit(),
            draft: lease.status() == LeaseStatus::Draft,
            settlement: settlement_start(&lease),
        }))
    }
}

fn settlement_start(lease: &Lease) -> SettlementStart {
    match (lease.end_reason(), lease.actual_end()) {
        (Some(EndReason::Cancelled), _) => SettlementStart::AtOnce,
        (Some(EndReason::MovedOut | EndReason::Terminated), Some(move_out)) => {
            SettlementStart::MoveOut(move_out)
        }
        (Some(EndReason::MovedOut | EndReason::Terminated), None)
        | (Some(EndReason::Renewed), _)
        | (None, _) => SettlementStart::Never,
    }
}

fn is_postable(lease: &Lease) -> bool {
    match lease.status() {
        LeaseStatus::Active => true,
        LeaseStatus::Ended => lease.actual_end().is_some(),
        LeaseStatus::Draft | LeaseStatus::Signed => false,
    }
}

fn to_post(lease: &Lease, today: Date) -> LeaseToPost {
    let schedule = lease.rent_schedule();
    LeaseToPost {
        lease_id: lease.id(),
        currency: schedule.currency(),
        due_day: lease.due_day(),
        rents: lease
            .billable_periods(today)
            .into_iter()
            .filter_map(|period| schedule.rent_for(period).map(|rent| (period, rent)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenLeases};
    use crate::leasing::application::LeaseRepositoryError;
    use crate::leasing::domain::NewLease;
    use crate::shared::{DateRange, TenantId, UnitId};
    use time::macros::date;

    const TODAY: Date = date!(2026 - 12 - 10);

    struct Leases(Vec<Lease>);

    impl LeaseRepository for Leases {
        fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError> {
            Ok(self.0.iter().find(|lease| lease.id() == id).cloned())
        }
        fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
            self.0.push(lease);
            Ok(())
        }
        fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError> {
            self.0.retain(|stored| stored.id() != lease.id());
            self.0.push(lease);
            Ok(())
        }
        fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError> {
            self.0.retain(|lease| lease.id() != id);
            Ok(())
        }
        fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError> {
            Ok(self
                .0
                .iter()
                .filter(|lease| lease.unit_id() == unit_id)
                .cloned()
                .collect())
        }
        fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError> {
            Ok(self.0.clone())
        }
        fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError> {
            let highest = self.0.iter().map(|lease| lease.id().raw()).max();
            Ok(LeaseId::from_raw(highest.unwrap_or(0) + 1))
        }
    }

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn period(year: i32, month: u8) -> RentPeriod {
        RentPeriod::new(year, month).unwrap()
    }

    fn new_lease(raw: u64, start: Date, end: Date) -> NewLease {
        NewLease {
            id: LeaseId::from_raw(raw),
            unit_id: UnitId::from_raw(raw),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(start, end).unwrap(),
            rent: shekels(450_000),
            due_day: 5,
            deposit: shekels(900_000),
            notice_days: None,
        }
    }

    fn draft(raw: u64, start: Date, end: Date) -> Lease {
        Lease::draft(new_lease(raw, start, end)).unwrap()
    }

    fn signed(raw: u64, start: Date, end: Date) -> Lease {
        let mut lease = draft(raw, start, end);
        lease.sign().unwrap();
        lease
    }

    fn active(raw: u64, start: Date, end: Date) -> Lease {
        let mut lease = signed(raw, start, end);
        lease.activate(start).unwrap();
        lease
    }

    fn ended(raw: u64, start: Date, end: Date, actual_end: Date) -> Lease {
        let mut lease = active(raw, start, end);
        lease.end(actual_end).unwrap();
        lease
    }

    fn cancelled(raw: u64, start: Date, end: Date) -> Lease {
        let mut lease = signed(raw, start, end);
        lease.cancel(TODAY).unwrap();
        lease
    }

    fn listed(leases: Vec<Lease>) -> Vec<LeaseToPost> {
        RepositoryLeaseTerms(&Leases(leases))
            .leases_to_post(TODAY)
            .unwrap()
    }

    fn only(leases: Vec<Lease>) -> LeaseToPost {
        let mut listed = listed(leases);
        assert_eq!(listed.len(), 1);
        listed.remove(0)
    }

    fn periods(lease: &LeaseToPost) -> Vec<RentPeriod> {
        lease.rents.iter().map(|(period, _)| *period).collect()
    }

    fn rent_in(lease: &LeaseToPost, wanted: RentPeriod) -> Money {
        lease
            .rents
            .iter()
            .find(|(period, _)| *period == wanted)
            .map(|(_, rent)| *rent)
            .unwrap()
    }

    #[test]
    fn holdover_lease_is_billed_through_todays_period() {
        let lease = only(vec![active(
            1,
            date!(2026 - 03 - 15),
            date!(2026 - 09 - 30),
        )]);

        let periods = periods(&lease);
        assert_eq!(periods.first(), Some(&period(2026, 3)));
        assert_eq!(periods.last(), Some(&RentPeriod::of(TODAY).unwrap()));
        assert_eq!(periods.len(), 10);
    }

    #[test]
    fn early_ended_lease_stops_at_the_actual_end_period() {
        let lease = only(vec![ended(
            1,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14),
            date!(2026 - 06 - 17),
        )]);

        assert_eq!(
            periods(&lease),
            vec![
                period(2026, 3),
                period(2026, 4),
                period(2026, 5),
                period(2026, 6)
            ]
        );
    }

    #[test]
    fn lease_ending_after_today_is_billed_only_through_today() {
        let lease = only(vec![ended(
            1,
            date!(2026 - 10 - 01),
            date!(2027 - 09 - 30),
            date!(2027 - 02 - 28),
        )]);

        assert_eq!(
            periods(&lease),
            vec![period(2026, 10), period(2026, 11), period(2026, 12)]
        );
    }

    #[test]
    fn each_period_carries_the_rent_in_effect_for_it() {
        let mut lease = active(1, date!(2026 - 03 - 15), date!(2027 - 03 - 14));
        let first_unposted = period(2026, 3);
        lease
            .change_rent(period(2026, 6), shekels(470_000), first_unposted)
            .unwrap();
        lease
            .change_rent(period(2026, 10), shekels(500_000), first_unposted)
            .unwrap();

        let lease = only(vec![lease]);

        assert_eq!(rent_in(&lease, period(2026, 3)), shekels(450_000));
        assert_eq!(rent_in(&lease, period(2026, 5)), shekels(450_000));
        assert_eq!(rent_in(&lease, period(2026, 6)), shekels(470_000));
        assert_eq!(rent_in(&lease, period(2026, 7)), shekels(470_000));
        assert_eq!(rent_in(&lease, period(2026, 9)), shekels(470_000));
        assert_eq!(rent_in(&lease, period(2026, 10)), shekels(500_000));
        assert_eq!(rent_in(&lease, period(2026, 12)), shekels(500_000));
        assert_eq!(lease.rents.len(), 10);
    }

    #[test]
    fn listing_carries_the_lease_currency_and_due_day() {
        let lease = only(vec![active(
            7,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14),
        )]);

        assert_eq!(lease.lease_id, LeaseId::from_raw(7));
        assert_eq!(lease.currency, ils());
        assert_eq!(lease.due_day, 5);
    }

    #[test]
    fn draft_lease_is_not_listed() {
        assert!(listed(vec![draft(1, date!(2026 - 03 - 15), date!(2027 - 03 - 14))]).is_empty());
    }

    #[test]
    fn signed_lease_is_not_listed() {
        assert!(listed(vec![signed(
            1,
            date!(2027 - 01 - 01),
            date!(2027 - 12 - 31)
        )])
        .is_empty());
    }

    #[test]
    fn cancelled_lease_is_not_listed() {
        assert!(listed(vec![cancelled(
            1,
            date!(2027 - 01 - 01),
            date!(2027 - 12 - 31)
        )])
        .is_empty());
    }

    #[test]
    fn mixed_repository_lists_exactly_the_active_and_actually_ended_leases() {
        let leases = vec![
            draft(1, date!(2026 - 03 - 15), date!(2027 - 03 - 14)),
            signed(2, date!(2027 - 01 - 01), date!(2027 - 12 - 31)),
            cancelled(3, date!(2027 - 01 - 01), date!(2027 - 12 - 31)),
            active(4, date!(2026 - 03 - 15), date!(2027 - 03 - 14)),
            ended(
                5,
                date!(2026 - 03 - 15),
                date!(2027 - 03 - 14),
                date!(2026 - 06 - 17),
            ),
        ];

        let ids: Vec<LeaseId> = listed(leases).iter().map(|lease| lease.lease_id).collect();

        assert_eq!(ids, vec![LeaseId::from_raw(4), LeaseId::from_raw(5)]);
    }

    fn standing(leases: Vec<Lease>, raw: u64) -> Option<LeaseStanding> {
        RepositoryLeaseTerms(&Leases(leases))
            .lease_standing(LeaseId::from_raw(raw))
            .unwrap()
    }

    fn is_ended(lease: Lease) -> bool {
        let raw = lease.id().raw();
        standing(vec![lease], raw).unwrap().ended
    }

    #[test]
    fn active_lease_is_not_ended() {
        assert!(!is_ended(active(
            1,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14)
        )));
    }

    #[test]
    fn holdover_lease_past_its_term_is_not_ended() {
        assert!(!is_ended(active(
            1,
            date!(2026 - 03 - 15),
            date!(2026 - 09 - 30)
        )));
    }

    #[test]
    fn draft_and_signed_leases_are_not_ended() {
        assert!(!is_ended(draft(
            1,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14)
        )));
        assert!(!is_ended(signed(
            2,
            date!(2027 - 01 - 01),
            date!(2027 - 12 - 31)
        )));
    }

    #[test]
    fn moved_out_and_terminated_leases_are_ended() {
        let moved_out = ended(
            1,
            date!(2026 - 03 - 15),
            date!(2026 - 09 - 30),
            date!(2026 - 10 - 02),
        );
        let terminated = ended(
            2,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14),
            date!(2026 - 06 - 17),
        );
        assert_eq!(moved_out.end_reason(), Some(EndReason::MovedOut));
        assert_eq!(terminated.end_reason(), Some(EndReason::Terminated));

        assert!(is_ended(moved_out));
        assert!(is_ended(terminated));
    }

    #[test]
    fn cancelled_lease_is_ended_though_it_never_started() {
        let lease = cancelled(1, date!(2027 - 01 - 01), date!(2027 - 12 - 31));
        assert_eq!(lease.actual_end(), None);

        assert!(is_ended(lease));
    }

    #[test]
    fn renewed_lease_is_ended() {
        let mut prior = active(1, date!(2026 - 03 - 15), date!(2026 - 11 - 30));
        let renewal = Lease::draft_renewal(
            &prior,
            NewLease {
                unit_id: prior.unit_id(),
                ..new_lease(2, date!(2026 - 12 - 01), date!(2027 - 11 - 30))
            },
        )
        .unwrap();
        prior.end_for_renewal(&renewal).unwrap();
        assert_eq!(prior.end_reason(), Some(EndReason::Renewed));

        assert!(is_ended(prior));
    }

    #[test]
    fn standing_carries_the_leases_own_due_day() {
        let lease = Lease::draft(NewLease {
            due_day: 17,
            ..new_lease(9, date!(2026 - 03 - 15), date!(2027 - 03 - 14))
        })
        .unwrap();

        assert_eq!(
            standing(vec![lease], 9),
            Some(LeaseStanding {
                lease_id: LeaseId::from_raw(9),
                due_day: 17,
                ended: false,
            })
        );
    }

    #[test]
    fn unknown_lease_has_no_standing() {
        let leases = vec![active(1, date!(2026 - 03 - 15), date!(2027 - 03 - 14))];

        assert_eq!(standing(leases, 42), None);
    }

    #[test]
    fn storage_fault_is_reported_not_read_as_an_unknown_lease_or_an_empty_list() {
        let terms = RepositoryLeaseTerms(&BrokenLeases);

        assert_eq!(
            terms.lease_standing(LeaseId::from_raw(1)),
            Err(storage_fault())
        );
        assert_eq!(terms.leases_to_post(TODAY), Err(storage_fault()));
        assert_eq!(
            terms.deposit_terms(LeaseId::from_raw(1)),
            Err(storage_fault())
        );
    }

    fn deposit_terms_of(lease: Lease) -> DepositTerms {
        let raw = lease.id().raw();
        RepositoryLeaseTerms(&Leases(vec![lease]))
            .deposit_terms(LeaseId::from_raw(raw))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn draft_lease_reports_draft_with_its_agreed_deposit() {
        let terms = deposit_terms_of(draft(3, date!(2026 - 03 - 15), date!(2027 - 03 - 14)));

        assert_eq!(
            terms,
            DepositTerms {
                lease_id: LeaseId::from_raw(3),
                agreed: shekels(900_000),
                draft: true,
                settlement: SettlementStart::Never,
            }
        );
    }

    #[test]
    fn signed_active_and_ended_leases_are_not_draft_whatever_the_end_reason() {
        let mut prior = active(5, date!(2026 - 03 - 15), date!(2026 - 11 - 30));
        let renewal = Lease::draft_renewal(
            &prior,
            NewLease {
                unit_id: prior.unit_id(),
                ..new_lease(6, date!(2026 - 12 - 01), date!(2027 - 11 - 30))
            },
        )
        .unwrap();
        prior.end_for_renewal(&renewal).unwrap();
        let leases = [
            signed(1, date!(2027 - 01 - 01), date!(2027 - 12 - 31)),
            active(2, date!(2026 - 03 - 15), date!(2027 - 03 - 14)),
            ended(
                3,
                date!(2026 - 03 - 15),
                date!(2027 - 03 - 14),
                date!(2026 - 06 - 17),
            ),
            cancelled(4, date!(2027 - 01 - 01), date!(2027 - 12 - 31)),
            prior,
        ];

        for lease in leases {
            let terms = deposit_terms_of(lease);
            assert!(!terms.draft, "{:?}", terms.lease_id);
            assert_eq!(terms.agreed, shekels(900_000));
        }
    }

    #[test]
    fn inv_b26_settlement_starts_at_move_out_or_at_once_when_cancelled_and_never_otherwise() {
        let (start, end) = (date!(2026 - 03 - 15), date!(2026 - 11 - 30));
        let mut renewed = active(5, start, end);
        let renewal = Lease::draft_renewal(
            &renewed,
            NewLease {
                unit_id: renewed.unit_id(),
                ..new_lease(6, date!(2026 - 12 - 01), date!(2027 - 11 - 30))
            },
        )
        .unwrap();
        renewed.end_for_renewal(&renewal).unwrap();
        let (left_early, left_late) = (date!(2026 - 06 - 17), date!(2027 - 01 - 05));
        let cases = [
            (draft(1, start, end), SettlementStart::Never),
            (signed(2, start, end), SettlementStart::Never),
            (active(3, start, end), SettlementStart::Never),
            (renewed, SettlementStart::Never),
            (
                cancelled(4, date!(2027 - 01 - 01), date!(2027 - 12 - 31)),
                SettlementStart::AtOnce,
            ),
            (
                ended(7, start, end, left_early),
                SettlementStart::MoveOut(left_early),
            ),
            (
                ended(8, start, end, left_late),
                SettlementStart::MoveOut(left_late),
            ),
        ];

        for (lease, settlement) in cases {
            let id = lease.id();
            assert_eq!(deposit_terms_of(lease).settlement, settlement, "{id:?}");
        }
    }

    #[test]
    fn unknown_lease_has_no_deposit_terms() {
        let leases = Leases(vec![active(
            1,
            date!(2026 - 03 - 15),
            date!(2027 - 03 - 14),
        )]);

        assert_eq!(
            RepositoryLeaseTerms(&leases).deposit_terms(LeaseId::from_raw(42)),
            Ok(None)
        );
    }

    #[test]
    fn a_cancelled_lease_stays_ended_for_rent_and_not_draft_for_deposits() {
        let lease = cancelled(1, date!(2027 - 01 - 01), date!(2027 - 12 - 31));

        assert!(is_ended(lease.clone()));
        assert!(!deposit_terms_of(lease).draft);
    }
}
