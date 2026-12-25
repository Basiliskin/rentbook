use rentbook_core::leasing::domain::{
    EndReason, Lease, LeaseParts, LeaseStatus, LeasingError, NewLease,
};
use rentbook_core::shared::{Currency, DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};
use time::macros::date;
use time::Date;

const TERM_START: Date = date!(2026 - 07 - 01);
const TERM_END: Date = date!(2027 - 06 - 30);
const TERM_DAYS: u16 = 364;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn new_lease(notice_days: Option<u16>) -> NewLease {
    NewLease {
        id: LeaseId::from_raw(1),
        unit_id: UnitId::from_raw(10),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(TERM_START, TERM_END).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days,
    }
}

fn active(notice_days: Option<u16>) -> Lease {
    let mut lease = Lease::draft(new_lease(notice_days)).unwrap();
    lease.sign().unwrap();
    lease.activate(TERM_START).unwrap();
    lease
}

fn renewal_terms(notice_days: Option<u16>) -> NewLease {
    NewLease {
        id: LeaseId::from_raw(2),
        term: DateRange::new(date!(2027 - 07 - 01), date!(2028 - 06 - 30)).unwrap(),
        ..new_lease(notice_days)
    }
}

/// Every value of the lease except its notice period.
fn everything_but_notice(lease: &Lease) -> impl PartialEq + std::fmt::Debug {
    (
        lease.id(),
        lease.unit_id(),
        lease.tenant_ids().to_vec(),
        lease.term(),
        lease.rent_schedule().clone(),
        lease.due_day(),
        lease.deposit(),
        lease.status(),
        lease.end_reason(),
        lease.actual_end(),
        lease.renewed_from_id(),
    )
}

#[test]
fn inv_l19_notice_deadline_is_term_end_minus_notice_days() {
    let lease = Lease::draft(new_lease(Some(60))).unwrap();
    assert_eq!(lease.notice_days(), Some(60));
    assert_eq!(lease.notice_deadline(), Some(date!(2027 - 05 - 01)));
}

#[test]
fn inv_l19_lease_without_notice_period_has_no_notice_deadline() {
    let lease = Lease::draft(new_lease(None)).unwrap();
    assert_eq!(lease.notice_days(), None);
    assert_eq!(lease.notice_deadline(), None);
}

#[test]
fn inv_l19_notice_period_out_of_range_is_refused() {
    assert_eq!(
        Lease::draft(new_lease(Some(0))),
        Err(LeasingError::NoticePeriodOutOfRange(0))
    );
    assert_eq!(
        Lease::draft(new_lease(Some(TERM_DAYS + 1))),
        Err(LeasingError::NoticePeriodOutOfRange(TERM_DAYS + 1))
    );

    let boundary = Lease::draft(new_lease(Some(TERM_DAYS))).unwrap();
    assert_eq!(boundary.notice_deadline(), Some(TERM_START));
}

#[test]
fn inv_l19_draft_renewal_refuses_an_out_of_range_notice_period() {
    let prior = active(None);
    assert_eq!(
        Lease::draft_renewal(&prior, renewal_terms(Some(0))),
        Err(LeasingError::NoticePeriodOutOfRange(0))
    );
    let renewal = Lease::draft_renewal(&prior, renewal_terms(Some(30))).unwrap();
    assert_eq!(renewal.notice_deadline(), Some(date!(2028 - 05 - 31)));
}

#[test]
fn inv_l19_restore_does_not_recheck_notice_period() {
    for stored in [0, TERM_DAYS + 500] {
        let restored = Lease::restore(LeaseParts {
            id: LeaseId::from_raw(1),
            unit_id: UnitId::from_raw(10),
            tenant_ids: vec![TenantId::from_raw(100)],
            term: DateRange::new(TERM_START, TERM_END).unwrap(),
            rent_schedule: vec![(RentPeriod::of(TERM_START).unwrap(), shekels(450_000))],
            due_day: 1,
            deposit: shekels(900_000),
            status: LeaseStatus::Active,
            end_reason: None,
            actual_end: None,
            renewed_from_id: None,
            notice_days: Some(stored),
        })
        .unwrap();
        assert_eq!(restored.notice_days(), Some(stored));
    }
}

#[test]
fn inv_l20_setting_notice_period_changes_nothing_else() {
    let draft = Lease::draft(new_lease(None)).unwrap();
    let mut signed = draft.clone();
    signed.sign().unwrap();
    let mut holdover = active(None);
    assert!(holdover.is_holdover(date!(2027 - 08 - 01)));

    for mut lease in [draft, signed, active(None), holdover.clone()] {
        let before = everything_but_notice(&lease);
        lease.set_notice_days(Some(60)).unwrap();
        assert_eq!(lease.notice_days(), Some(60));
        assert_eq!(lease.notice_deadline(), Some(date!(2027 - 05 - 01)));
        assert_eq!(everything_but_notice(&lease), before);
    }

    holdover.set_notice_days(Some(30)).unwrap();
    assert_eq!(holdover.notice_days(), Some(30));
}

#[test]
fn inv_l20_clearing_the_notice_period_removes_the_deadline() {
    let mut lease = active(Some(60));
    lease.set_notice_days(None).unwrap();
    assert_eq!(lease.notice_days(), None);
    assert_eq!(lease.notice_deadline(), None);
}

#[test]
fn inv_l20_a_refused_notice_period_keeps_the_previous_one() {
    let mut lease = active(Some(60));
    assert_eq!(
        lease.set_notice_days(Some(0)),
        Err(LeasingError::NoticePeriodOutOfRange(0))
    );
    assert_eq!(lease.notice_days(), Some(60));
}

#[test]
fn inv_l20_an_ended_or_cancelled_lease_refuses_a_notice_period() {
    let mut ended = active(None);
    ended.end(date!(2027 - 01 - 31)).unwrap();

    let mut cancelled = Lease::draft(new_lease(None)).unwrap();
    cancelled.sign().unwrap();
    cancelled.cancel(date!(2026 - 06 - 01)).unwrap();
    assert_eq!(cancelled.end_reason(), Some(EndReason::Cancelled));

    for mut lease in [ended, cancelled] {
        assert_eq!(
            lease.set_notice_days(Some(30)),
            Err(LeasingError::InvalidTransition {
                status: LeaseStatus::Ended,
                operation: "set the notice period of",
            })
        );
        assert_eq!(lease.notice_days(), None);
    }
}
