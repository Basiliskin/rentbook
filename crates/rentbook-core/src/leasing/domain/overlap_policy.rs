use time::Date;

use super::errors::LeasingError;
use super::lease::Lease;
use super::lease_status::LeaseStatus;

/// INV-L2: no two leases occupy the same unit on the same day. A renewal may overlap
/// its own predecessor, and only while that predecessor is Active.
pub struct LeaseOverlapPolicy;

impl LeaseOverlapPolicy {
    /// `candidate` is about to be signed, so its full term is what it would occupy.
    pub fn check(
        candidate: &Lease,
        others_on_unit: &[Lease],
        today: Date,
    ) -> Result<(), LeasingError> {
        let wanted = candidate.term();
        let conflict = others_on_unit
            .iter()
            .filter(|other| other.id() != candidate.id())
            .filter(|other| !Self::is_active_predecessor(candidate, other))
            .find(|other| {
                other
                    .effective_range(today)
                    .is_some_and(|occupied| occupied.overlaps(&wanted))
            });
        match conflict {
            Some(other) => Err(LeasingError::LeaseOverlap {
                lease_id: candidate.id(),
                conflicting_lease_id: other.id(),
            }),
            None => Ok(()),
        }
    }

    fn is_active_predecessor(candidate: &Lease, other: &Lease) -> bool {
        candidate.renewed_from_id() == Some(other.id()) && other.status() == LeaseStatus::Active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leasing::domain::NewLease;
    use crate::shared::{Currency, DateRange, LeaseId, Money, TenantId, UnitId};
    use time::macros::date;
    use time::Duration;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn terms(id: u64, start: Date, end: Date) -> NewLease {
        NewLease {
            id: LeaseId::from_raw(id),
            unit_id: UnitId::from_raw(10),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(start, end).unwrap(),
            rent: Money::new(450_000, ils(), ils()).unwrap(),
            due_day: 1,
            deposit: Money::new(900_000, ils(), ils()).unwrap(),
            notice_days: None,
        }
    }

    fn draft(id: u64, start: Date, end: Date) -> Lease {
        Lease::draft(terms(id, start, end)).unwrap()
    }

    fn renewal(id: u64, prior: u64, start: Date, end: Date) -> Lease {
        let predecessor = active(
            prior,
            start - Duration::days(365),
            start - Duration::days(1),
        );
        Lease::draft_renewal(&predecessor, terms(id, start, end)).unwrap()
    }

    fn signed(id: u64, start: Date, end: Date) -> Lease {
        let mut lease = draft(id, start, end);
        lease.sign().unwrap();
        lease
    }

    fn active(id: u64, start: Date, end: Date) -> Lease {
        let mut lease = signed(id, start, end);
        lease.activate(start).unwrap();
        lease
    }

    fn overlap(lease: u64, conflicting: u64) -> Result<(), LeasingError> {
        Err(LeasingError::LeaseOverlap {
            lease_id: LeaseId::from_raw(lease),
            conflicting_lease_id: LeaseId::from_raw(conflicting),
        })
    }

    const TODAY: Date = date!(2026 - 03 - 01);

    #[test]
    fn inv_l2_signed_overlapping_signed_rejected() {
        let existing = signed(1, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        let candidate = draft(2, date!(2026 - 09 - 01), date!(2027 - 08 - 31));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[existing], TODAY),
            overlap(2, 1)
        );
    }

    #[test]
    fn inv_l2_signed_overlapping_active_rejected() {
        let existing = active(1, date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        let candidate = draft(2, date!(2026 - 06 - 01), date!(2027 - 05 - 31));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[existing], TODAY),
            overlap(2, 1)
        );
    }

    #[test]
    fn inv_l2_active_lease_in_holdover_keeps_blocking() {
        let existing = active(1, date!(2025 - 01 - 01), date!(2025 - 12 - 31));
        let candidate = draft(2, date!(2026 - 02 - 01), date!(2027 - 01 - 31));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[existing], TODAY),
            overlap(2, 1)
        );
    }

    #[test]
    fn inv_l2_renewal_overlapping_its_active_predecessor_accepted() {
        let predecessor = active(1, date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        let candidate = renewal(2, 1, date!(2026 - 12 - 01), date!(2027 - 11 - 30));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[predecessor], TODAY),
            Ok(())
        );
    }

    #[test]
    fn inv_l2_renewal_overlapping_its_signed_predecessor_rejected() {
        let predecessor = signed(1, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        let candidate = renewal(2, 1, date!(2027 - 03 - 01), date!(2028 - 02 - 29));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[predecessor], TODAY),
            overlap(2, 1)
        );
    }

    #[test]
    fn inv_l2_renewal_overlapping_another_lease_rejected() {
        let unrelated = active(3, date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        let candidate = renewal(2, 1, date!(2026 - 12 - 01), date!(2027 - 11 - 30));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[unrelated], TODAY),
            overlap(2, 3)
        );
    }

    #[test]
    fn inv_l2_renewal_overlapping_predecessor_and_a_third_lease_rejected_naming_the_third() {
        let predecessor = active(1, date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        let third = signed(3, date!(2027 - 06 - 01), date!(2028 - 05 - 31));
        let candidate = renewal(2, 1, date!(2026 - 12 - 01), date!(2027 - 11 - 30));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[predecessor, third], TODAY),
            overlap(2, 3)
        );
    }

    #[test]
    fn inv_l2_cancelled_lease_does_not_block() {
        let mut cancelled = signed(1, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        cancelled.cancel(TODAY).unwrap();
        let candidate = draft(2, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[cancelled], TODAY),
            Ok(())
        );
    }

    #[test]
    fn inv_l2_ended_lease_stops_blocking_after_actual_end() {
        let actual_end = date!(2026 - 06 - 15);
        let mut ended = active(1, date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        ended.end(actual_end).unwrap();
        let after = draft(2, actual_end + Duration::days(1), date!(2027 - 06 - 15));
        let on_last_day = draft(3, actual_end, date!(2027 - 06 - 14));
        let others = [ended];
        assert_eq!(LeaseOverlapPolicy::check(&after, &others, TODAY), Ok(()));
        assert_eq!(
            LeaseOverlapPolicy::check(&on_last_day, &others, TODAY),
            overlap(3, 1)
        );
    }

    #[test]
    fn inv_l2_lease_starting_the_day_after_another_ends_accepted() {
        let existing = signed(1, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        let candidate = draft(2, date!(2027 - 04 - 01), date!(2028 - 03 - 31));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[existing], TODAY),
            Ok(())
        );
    }

    #[test]
    fn inv_l2_leases_sharing_one_day_rejected() {
        let existing = signed(1, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        let candidate = draft(2, date!(2027 - 03 - 31), date!(2028 - 03 - 30));
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[existing], TODAY),
            overlap(2, 1)
        );
    }

    #[test]
    fn inv_l2_candidate_listed_among_the_unit_leases_does_not_block_itself() {
        let candidate = draft(2, date!(2026 - 04 - 01), date!(2027 - 03 - 31));
        let neighbour = signed(1, date!(2025 - 04 - 01), date!(2026 - 03 - 31));
        let mut listed = candidate.clone();
        listed.sign().unwrap();
        assert_eq!(
            LeaseOverlapPolicy::check(&candidate, &[neighbour, listed], TODAY),
            Ok(())
        );
    }
}
