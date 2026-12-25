use time::{Date, Duration};

use crate::shared::{DateRange, LeaseId, Money, RentPeriod, TenantId, UnitId};

use super::errors::{InconsistentParts, LeasingError};
use super::events::{LeaseActivated, LeaseEnded, LeaseSigned, RentChanged};
use super::lease_status::{EndReason, LeaseStatus};
use super::rent_schedule::RentSchedule;

/// The terms a new Draft lease is written with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLease {
    pub id: LeaseId,
    pub unit_id: UnitId,
    pub tenant_ids: Vec<TenantId>,
    pub term: DateRange,
    pub rent: Money,
    pub due_day: u8,
    pub deposit: Money,
    pub notice_days: Option<u16>,
}

/// Every value of a stored lease, as `Lease::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseParts {
    pub id: LeaseId,
    pub unit_id: UnitId,
    pub tenant_ids: Vec<TenantId>,
    pub term: DateRange,
    pub rent_schedule: Vec<(RentPeriod, Money)>,
    pub due_day: u8,
    pub deposit: Money,
    pub status: LeaseStatus,
    pub end_reason: Option<EndReason>,
    pub actual_end: Option<Date>,
    pub renewed_from_id: Option<LeaseId>,
    pub notice_days: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lease {
    id: LeaseId,
    unit_id: UnitId,
    tenant_ids: Vec<TenantId>,
    term: DateRange,
    rent_schedule: RentSchedule,
    due_day: u8,
    deposit: Money,
    status: LeaseStatus,
    end_reason: Option<EndReason>,
    actual_end: Option<Date>,
    renewed_from_id: Option<LeaseId>,
    notice_days: Option<u16>,
}

impl Lease {
    pub fn draft(new: NewLease) -> Result<Self, LeasingError> {
        Self::build(new, None)
    }

    /// A renewal is a separate lease; the prior lease's terms are never changed. Only an
    /// Active lease (holdover included) can be renewed, and only on its own unit.
    pub fn draft_renewal(prior: &Lease, new: NewLease) -> Result<Self, LeasingError> {
        prior.require(LeaseStatus::Active, "renew")?;
        if new.unit_id != prior.unit_id {
            return Err(LeasingError::RenewalOnDifferentUnit {
                prior_unit_id: prior.unit_id,
                renewal_unit_id: new.unit_id,
            });
        }
        Self::build(new, Some(prior.id))
    }

    fn build(new: NewLease, renewed_from_id: Option<LeaseId>) -> Result<Self, LeasingError> {
        if new.tenant_ids.is_empty() {
            return Err(LeasingError::NoTenants);
        }
        check_terms(new.term, new.due_day, new.deposit)?;
        check_notice_days(new.term, new.notice_days)?;
        let rent_schedule = RentSchedule::new(RentPeriod::of(new.term.start())?, new.rent)?;
        Ok(Self {
            id: new.id,
            unit_id: new.unit_id,
            tenant_ids: new.tenant_ids,
            term: new.term,
            rent_schedule,
            due_day: new.due_day,
            deposit: new.deposit,
            status: LeaseStatus::Draft,
            end_reason: None,
            actual_end: None,
            renewed_from_id,
            notice_days: new.notice_days,
        })
    }

    /// Rebuilds a stored lease exactly as given, re-checking every invariant. It emits no
    /// event and never moves the lease on: an Active lease past its term stays Active.
    pub fn restore(parts: LeaseParts) -> Result<Self, LeasingError> {
        check_terms(parts.term, parts.due_day, parts.deposit)?;
        let rent_schedule = RentSchedule::restore(parts.rent_schedule)?;
        let schedule_start = rent_schedule.entries()[0].effective_from();
        let term_start = RentPeriod::of(parts.term.start())?;
        if schedule_start != term_start {
            return Err(LeasingError::InconsistentParts(
                InconsistentParts::ScheduleNotAtTermStart {
                    schedule_start,
                    term_start,
                },
            ));
        }
        check_ending(parts.status, parts.end_reason, parts.actual_end)?;
        if let Some(actual_end) = parts.actual_end {
            if actual_end < parts.term.start() {
                return Err(LeasingError::ActualEndBeforeTermStart {
                    actual_end,
                    term_start: parts.term.start(),
                });
            }
        }
        if parts.renewed_from_id == Some(parts.id) {
            return Err(LeasingError::InconsistentParts(
                InconsistentParts::RenewedFromItself(parts.id),
            ));
        }
        Ok(Self {
            id: parts.id,
            unit_id: parts.unit_id,
            tenant_ids: parts.tenant_ids,
            term: parts.term,
            rent_schedule,
            due_day: parts.due_day,
            deposit: parts.deposit,
            status: parts.status,
            end_reason: parts.end_reason,
            actual_end: parts.actual_end,
            renewed_from_id: parts.renewed_from_id,
            notice_days: parts.notice_days,
        })
    }

    pub fn id(&self) -> LeaseId {
        self.id
    }

    pub fn unit_id(&self) -> UnitId {
        self.unit_id
    }

    pub fn tenant_ids(&self) -> &[TenantId] {
        &self.tenant_ids
    }

    pub fn term(&self) -> DateRange {
        self.term
    }

    pub fn rent_schedule(&self) -> &RentSchedule {
        &self.rent_schedule
    }

    /// The rent in effect on `day`. Before the lease starts no period covers the day, so it is
    /// the first rent.
    pub fn rent_on(&self, day: Date) -> Money {
        RentPeriod::of(day)
            .ok()
            .and_then(|period| self.rent_schedule.rent_for(period))
            .unwrap_or_else(|| self.rent_schedule.entries()[0].amount())
    }

    pub fn due_day(&self) -> u8 {
        self.due_day
    }

    pub fn deposit(&self) -> Money {
        self.deposit
    }

    pub fn status(&self) -> LeaseStatus {
        self.status
    }

    pub fn end_reason(&self) -> Option<EndReason> {
        self.end_reason
    }

    pub fn actual_end(&self) -> Option<Date> {
        self.actual_end
    }

    pub fn renewed_from_id(&self) -> Option<LeaseId> {
        self.renewed_from_id
    }

    pub fn notice_days(&self) -> Option<u16> {
        self.notice_days
    }

    /// The last day either side can give notice: `term.end` minus the notice period.
    pub fn notice_deadline(&self) -> Option<Date> {
        self.notice_days
            .map(|days| self.term.end() - Duration::days(i64::from(days)))
    }

    /// Sets or clears the notice period on a Draft, Signed or Active lease (holdover
    /// included). Nothing else about the lease changes.
    pub fn set_notice_days(&mut self, notice_days: Option<u16>) -> Result<(), LeasingError> {
        if self.status == LeaseStatus::Ended {
            return Err(self.invalid("set the notice period of"));
        }
        check_notice_days(self.term, notice_days)?;
        self.notice_days = notice_days;
        Ok(())
    }

    pub fn can_discard(&self) -> bool {
        self.status == LeaseStatus::Draft
    }

    pub fn sign(&mut self) -> Result<LeaseSigned, LeasingError> {
        self.require(LeaseStatus::Draft, "sign")?;
        self.status = LeaseStatus::Signed;
        Ok(LeaseSigned { lease_id: self.id })
    }

    /// Only a Signed lease the tenant backs out of before `term.start` can be cancelled.
    pub fn cancel(&mut self, today: Date) -> Result<LeaseEnded, LeasingError> {
        self.require(LeaseStatus::Signed, "cancel")?;
        if today >= self.term.start() {
            return Err(self.invalid("cancel"));
        }
        self.status = LeaseStatus::Ended;
        self.end_reason = Some(EndReason::Cancelled);
        Ok(LeaseEnded {
            lease_id: self.id,
            reason: EndReason::Cancelled,
            actual_end: None,
        })
    }

    /// Idempotent: returns `Ok(None)` when there is nothing to do yet or the lease is already Active.
    pub fn activate(&mut self, today: Date) -> Result<Option<LeaseActivated>, LeasingError> {
        match self.status {
            LeaseStatus::Signed if today >= self.term.start() => {
                self.status = LeaseStatus::Active;
                Ok(Some(LeaseActivated { lease_id: self.id }))
            }
            LeaseStatus::Signed | LeaseStatus::Active => Ok(None),
            LeaseStatus::Draft | LeaseStatus::Ended => Err(self.invalid("activate")),
        }
    }

    /// Ends the lease as Terminated before `term.end` or MovedOut on or after it. Renewed is
    /// reserved for `end_for_renewal`.
    pub fn end(&mut self, actual_end: Date) -> Result<LeaseEnded, LeasingError> {
        self.require(LeaseStatus::Active, "end")?;
        let reason = if actual_end < self.term.end() {
            EndReason::Terminated
        } else {
            EndReason::MovedOut
        };
        self.finish(actual_end, reason)
    }

    /// Ends this lease as Renewed on the day before `renewal` starts, so the two never share a day.
    pub fn end_for_renewal(&mut self, renewal: &Lease) -> Result<LeaseEnded, LeasingError> {
        self.require(LeaseStatus::Active, "end for renewal")?;
        if renewal.renewed_from_id != Some(self.id) {
            return Err(LeasingError::NotARenewalOf {
                lease_id: self.id,
                renewal_id: renewal.id,
            });
        }
        let renewal_start = renewal.term.start();
        let actual_end = renewal_start.previous_day().unwrap_or(renewal_start);
        self.finish(actual_end, EndReason::Renewed)
    }

    fn finish(&mut self, actual_end: Date, reason: EndReason) -> Result<LeaseEnded, LeasingError> {
        let term_start = self.term.start();
        if actual_end < term_start {
            return Err(LeasingError::ActualEndBeforeTermStart {
                actual_end,
                term_start,
            });
        }
        self.status = LeaseStatus::Ended;
        self.end_reason = Some(reason);
        self.actual_end = Some(actual_end);
        Ok(LeaseEnded {
            lease_id: self.id,
            reason,
            actual_end: Some(actual_end),
        })
    }

    /// A holdover is an Active lease past `term.end`; it stays Active and keeps billing
    /// until the landlord ends or renews it.
    pub fn is_holdover(&self, today: Date) -> bool {
        self.status == LeaseStatus::Active && today > self.term.end()
    }

    /// The days this lease occupies its unit. An Active lease keeps the unit through
    /// `today` while in holdover; Draft and Cancelled leases occupy nothing.
    pub fn effective_range(&self, today: Date) -> Option<DateRange> {
        let start = self.term.start();
        match (self.status, self.actual_end) {
            (LeaseStatus::Signed, _) => Some(self.term),
            (LeaseStatus::Active, _) => DateRange::new(start, self.term.end().max(today)).ok(),
            (LeaseStatus::Ended, Some(actual_end)) => DateRange::new(start, actual_end).ok(),
            (LeaseStatus::Draft, _) | (LeaseStatus::Ended, None) => None,
        }
    }

    /// The raw rent periods this lease covers, from the period of `term.start` through
    /// the period of `actual_end` (Ended) or of `up_to` (Active, holdover included),
    /// never past the period of `up_to`. Draft, Signed and Cancelled leases have none.
    ///
    /// The opening-balance cutoff (the first period starting on or after trackingStart)
    /// is not applied here: rent posting in Billing applies it to this list.
    pub fn billable_periods(&self, up_to: Date) -> Vec<RentPeriod> {
        let last_day = match (self.status, self.actual_end) {
            (LeaseStatus::Active, _) => up_to,
            (LeaseStatus::Ended, Some(actual_end)) => actual_end.min(up_to),
            _ => return Vec::new(),
        };
        let Ok(last) = RentPeriod::of(last_day) else {
            return Vec::new();
        };
        let mut periods = Vec::new();
        let mut period = Some(self.rent_schedule.entries()[0].effective_from());
        while let Some(current) = period.filter(|p| *p <= last) {
            periods.push(current);
            period = current.next();
        }
        periods
    }

    /// `first_unposted_period` is supplied by the caller so Leasing never reads Billing.
    pub fn change_rent(
        &mut self,
        effective_from: RentPeriod,
        amount: Money,
        first_unposted_period: RentPeriod,
    ) -> Result<RentChanged, LeasingError> {
        if self.status == LeaseStatus::Ended {
            return Err(self.invalid("change the rent of"));
        }
        self.rent_schedule
            .change_rent(effective_from, amount, first_unposted_period)
    }

    fn require(&self, expected: LeaseStatus, operation: &'static str) -> Result<(), LeasingError> {
        if self.status == expected {
            Ok(())
        } else {
            Err(self.invalid(operation))
        }
    }

    fn invalid(&self, operation: &'static str) -> LeasingError {
        LeasingError::InvalidTransition {
            status: self.status,
            operation,
        }
    }
}

fn check_terms(term: DateRange, due_day: u8, deposit: Money) -> Result<(), LeasingError> {
    let (start, end) = (term.start(), term.end());
    if start >= end {
        return Err(LeasingError::TermStartNotBeforeEnd { start, end });
    }
    if !(1..=28).contains(&due_day) {
        return Err(LeasingError::InvalidDueDay(due_day));
    }
    if deposit.is_negative() {
        return Err(LeasingError::NegativeDeposit(deposit));
    }
    Ok(())
}

/// The Notice Deadline must fall on or after the term start, and a notice period is at
/// least one day.
fn check_notice_days(term: DateRange, notice_days: Option<u16>) -> Result<(), LeasingError> {
    let Some(days) = notice_days else {
        return Ok(());
    };
    let term_days = (term.end() - term.start()).whole_days();
    if days == 0 || i64::from(days) > term_days {
        return Err(LeasingError::NoticePeriodOutOfRange(days));
    }
    Ok(())
}

/// Only an Ended lease has an end reason, and every Ended lease except a Cancelled one
/// has an actual end.
fn check_ending(
    status: LeaseStatus,
    end_reason: Option<EndReason>,
    actual_end: Option<Date>,
) -> Result<(), LeasingError> {
    let consistent = match (status, end_reason) {
        (LeaseStatus::Ended, Some(EndReason::Cancelled)) => actual_end.is_none(),
        (LeaseStatus::Ended, Some(_)) => actual_end.is_some(),
        (LeaseStatus::Ended, None) => false,
        (LeaseStatus::Draft | LeaseStatus::Signed | LeaseStatus::Active, reason) => {
            reason.is_none() && actual_end.is_none()
        }
    };
    if consistent {
        Ok(())
    } else {
        Err(LeasingError::InconsistentParts(
            InconsistentParts::StatusMismatch {
                status,
                end_reason,
                actual_end,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{Clock, Currency, FixedClock};
    use proptest::prelude::*;
    use time::macros::date;
    use time::Duration;

    const TERM_START: Date = date!(2026 - 03 - 15);
    const TERM_END: Date = date!(2027 - 03 - 14);

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    fn days(n: i64) -> Duration {
        Duration::days(n)
    }

    fn terms(start: Date, end: Date) -> NewLease {
        NewLease {
            id: LeaseId::from_raw(1),
            unit_id: UnitId::from_raw(10),
            tenant_ids: vec![TenantId::from_raw(100), TenantId::from_raw(101)],
            term: DateRange::new(start, end).unwrap(),
            rent: shekels(450_000),
            due_day: 1,
            deposit: shekels(900_000),
            notice_days: None,
        }
    }

    fn standard_terms() -> NewLease {
        terms(TERM_START, TERM_END)
    }

    fn draft() -> Lease {
        Lease::draft(standard_terms()).unwrap()
    }

    fn signed() -> Lease {
        let mut lease = draft();
        lease.sign().unwrap();
        lease
    }

    fn active() -> Lease {
        let mut lease = signed();
        let clock = FixedClock::new(TERM_START);
        lease.activate(clock.today()).unwrap();
        lease
    }

    fn active_with_id(raw: u64) -> Lease {
        let mut lease = Lease::draft(NewLease {
            id: LeaseId::from_raw(raw),
            ..standard_terms()
        })
        .unwrap();
        lease.sign().unwrap();
        lease.activate(TERM_START).unwrap();
        lease
    }

    fn ended() -> Lease {
        let mut lease = active();
        lease.end(TERM_END).unwrap();
        lease
    }

    fn cancelled() -> Lease {
        let mut lease = signed();
        lease.cancel(TERM_START - days(1)).unwrap();
        lease
    }

    fn both_constructors(new: NewLease) -> [Result<Lease, LeasingError>; 2] {
        [
            Lease::draft(new.clone()),
            Lease::draft_renewal(&active(), new),
        ]
    }

    fn periods(from: &str, to: &str) -> Vec<RentPeriod> {
        let last = period(to);
        let mut out = vec![period(from)];
        while *out.last().unwrap() < last {
            out.push(out.last().unwrap().next().unwrap());
        }
        out
    }

    fn assert_invalid_transition<T: std::fmt::Debug>(
        lease: &mut Lease,
        attempt: impl FnOnce(&mut Lease) -> Result<T, LeasingError>,
    ) {
        let before = lease.clone();
        let result = attempt(lease);
        assert!(
            matches!(
                result,
                Err(LeasingError::InvalidTransition { status, .. }) if status == before.status()
            ),
            "expected InvalidTransition from {:?}, got {result:?}",
            before.status()
        );
        assert_eq!(*lease, before);
    }

    #[test]
    fn inv_l1_term_start_before_end() {
        for result in both_constructors(terms(TERM_START, TERM_START)) {
            assert_eq!(
                result,
                Err(LeasingError::TermStartNotBeforeEnd {
                    start: TERM_START,
                    end: TERM_START,
                })
            );
        }
        for result in both_constructors(terms(TERM_START, TERM_START + days(1))) {
            assert!(result.is_ok());
        }
    }

    #[test]
    fn inv_l1_actual_end_not_before_start() {
        let mut lease = active();
        let before = lease.clone();
        assert_eq!(
            lease.end(TERM_START - days(1)),
            Err(LeasingError::ActualEndBeforeTermStart {
                actual_end: TERM_START - days(1),
                term_start: TERM_START,
            })
        );
        assert_eq!(lease, before);

        let event = lease.end(TERM_START).unwrap();
        assert_eq!(event.actual_end, Some(TERM_START));
        assert_eq!(lease.actual_end(), Some(TERM_START));
        assert_eq!(lease.status(), LeaseStatus::Ended);
    }

    #[test]
    fn inv_l1_terminated_iff_before_term_end() {
        let mut lease = active();
        let event = lease.end(TERM_END - days(1)).unwrap();
        assert_eq!(event.reason, EndReason::Terminated);
        assert_eq!(lease.end_reason(), Some(EndReason::Terminated));
    }

    #[test]
    fn end_on_or_after_term_end_derives_moved_out() {
        for actual_end in [TERM_END, TERM_END + days(30)] {
            let mut lease = active();
            let event = lease.end(actual_end).unwrap();
            assert_eq!(event.reason, EndReason::MovedOut, "{actual_end}");
            assert_eq!(lease.end_reason(), Some(EndReason::MovedOut));
            assert_eq!(lease.actual_end(), Some(actual_end));
        }
    }

    fn renewal_of(predecessor: &Lease, start: Date) -> Lease {
        let new = NewLease {
            id: LeaseId::from_raw(2),
            ..terms(start, start + days(365))
        };
        Lease::draft_renewal(predecessor, new).unwrap()
    }

    fn renewal_starting(start: Date) -> Lease {
        renewal_of(&active(), start)
    }

    #[test]
    fn end_for_renewal_ends_the_day_before_the_renewal_starts() {
        for actual_end in [TERM_END - days(20), TERM_END, TERM_END + days(5)] {
            let mut lease = active();
            let event = lease
                .end_for_renewal(&renewal_starting(actual_end + days(1)))
                .unwrap();
            assert_eq!(event.reason, EndReason::Renewed, "{actual_end}");
            assert_eq!(event.actual_end, Some(actual_end));
            assert_eq!(lease.end_reason(), Some(EndReason::Renewed));
            assert_eq!(lease.actual_end(), Some(actual_end));
            assert_eq!(lease.status(), LeaseStatus::Ended);
        }
    }

    #[test]
    fn end_for_renewal_starting_on_the_first_ends_on_the_last_day_of_the_previous_month() {
        let mut lease = active();
        lease
            .end_for_renewal(&renewal_starting(date!(2027 - 03 - 01)))
            .unwrap();
        assert_eq!(lease.actual_end(), Some(date!(2027 - 02 - 28)));
    }

    #[test]
    fn end_for_renewal_rejects_a_renewal_of_another_lease() {
        for renewal in [
            renewal_of(&active_with_id(9), TERM_END + days(1)),
            Lease::draft(NewLease {
                id: LeaseId::from_raw(2),
                ..terms(TERM_END + days(1), TERM_END + days(366))
            })
            .unwrap(),
        ] {
            let mut lease = active();
            let before = lease.clone();
            assert_eq!(
                lease.end_for_renewal(&renewal),
                Err(LeasingError::NotARenewalOf {
                    lease_id: LeaseId::from_raw(1),
                    renewal_id: LeaseId::from_raw(2),
                })
            );
            assert_eq!(lease, before);
        }
    }

    #[test]
    fn end_for_renewal_rejects_a_lease_that_is_not_active() {
        let renewal = renewal_starting(TERM_END + days(1));
        for mut lease in [draft(), signed(), ended(), cancelled()] {
            assert_invalid_transition(&mut lease, |l| l.end_for_renewal(&renewal));
        }
    }

    #[test]
    fn end_for_renewal_rejects_a_renewal_starting_on_or_before_the_term_start() {
        for start in [TERM_START, TERM_START - days(3)] {
            let mut lease = active();
            let before = lease.clone();
            assert_eq!(
                lease.end_for_renewal(&renewal_starting(start)),
                Err(LeasingError::ActualEndBeforeTermStart {
                    actual_end: start - days(1),
                    term_start: TERM_START,
                })
            );
            assert_eq!(lease, before);
        }
    }

    #[test]
    fn inv_l3_due_day_range() {
        for due_day in [0, 29] {
            let new = NewLease {
                due_day,
                ..standard_terms()
            };
            for result in both_constructors(new) {
                assert_eq!(result, Err(LeasingError::InvalidDueDay(due_day)));
            }
        }
        for due_day in [1, 28] {
            let new = NewLease {
                due_day,
                ..standard_terms()
            };
            for result in both_constructors(new) {
                assert_eq!(result.unwrap().due_day(), due_day);
            }
        }
    }

    #[test]
    fn inv_l4_deposit_non_negative() {
        let new = NewLease {
            deposit: shekels(-1),
            ..standard_terms()
        };
        for result in both_constructors(new) {
            assert_eq!(result, Err(LeasingError::NegativeDeposit(shekels(-1))));
        }
        let new = NewLease {
            deposit: shekels(0),
            ..standard_terms()
        };
        for result in both_constructors(new) {
            assert_eq!(result.unwrap().deposit(), shekels(0));
        }
    }

    #[test]
    fn inv_l4_rent_must_be_positive() {
        for minor in [0, -1] {
            let new = NewLease {
                rent: shekels(minor),
                ..standard_terms()
            };
            for result in both_constructors(new) {
                assert_eq!(result, Err(LeasingError::NonPositiveRent(shekels(minor))));
            }
        }
    }

    #[test]
    fn draft_starts_its_rent_schedule_at_the_term_start_period() {
        let lease = draft();
        let first = lease.rent_schedule().entries()[0];
        assert_eq!(first.effective_from(), RentPeriod::of(TERM_START).unwrap());
        assert_eq!(first.amount(), shekels(450_000));
        assert_eq!(lease.status(), LeaseStatus::Draft);
        assert_eq!(lease.renewed_from_id(), None);
        assert_eq!(lease.unit_id(), UnitId::from_raw(10));
        assert_eq!(
            lease.tenant_ids(),
            &[TenantId::from_raw(100), TenantId::from_raw(101)]
        );
    }

    #[test]
    fn renewal_is_a_new_draft_carrying_renewed_from_id() {
        let prior = active_with_id(7);
        let renewal = Lease::draft_renewal(&prior, standard_terms()).unwrap();
        assert_eq!(renewal.status(), LeaseStatus::Draft);
        assert_eq!(renewal.renewed_from_id(), Some(prior.id()));
        assert_eq!(
            renewal.rent_schedule().entries()[0].effective_from(),
            RentPeriod::of(TERM_START).unwrap()
        );
    }

    fn renewal_terms() -> NewLease {
        NewLease {
            id: LeaseId::from_raw(2),
            ..terms(TERM_END + days(1), TERM_END + days(365))
        }
    }

    fn assert_renew_refused(prior: Lease) {
        let status = prior.status();
        assert_eq!(
            Lease::draft_renewal(&prior, renewal_terms()),
            Err(LeasingError::InvalidTransition {
                status,
                operation: "renew",
            })
        );
    }

    #[test]
    fn inv_l16_renewing_an_active_predecessor_on_its_unit_succeeds() {
        let prior = active();
        let renewal = Lease::draft_renewal(&prior, renewal_terms()).unwrap();
        assert_eq!(renewal.renewed_from_id(), Some(prior.id()));
        assert_eq!(renewal.unit_id(), prior.unit_id());
        assert_eq!(renewal.status(), LeaseStatus::Draft);
    }

    #[test]
    fn inv_l16_a_holdover_predecessor_can_be_renewed() {
        let prior = active();
        let today = TERM_END + days(40);
        assert!(prior.is_holdover(today));
        let renewal = Lease::draft_renewal(
            &prior,
            NewLease {
                id: LeaseId::from_raw(2),
                ..terms(today, today + days(364))
            },
        )
        .unwrap();
        assert_eq!(renewal.renewed_from_id(), Some(prior.id()));
    }

    #[test]
    fn inv_l16_a_draft_predecessor_cannot_be_renewed() {
        assert_renew_refused(draft());
    }

    #[test]
    fn inv_l16_a_signed_predecessor_cannot_be_renewed() {
        assert_renew_refused(signed());
    }

    #[test]
    fn inv_l16_an_ended_predecessor_cannot_be_renewed() {
        assert_renew_refused(ended());
    }

    #[test]
    fn inv_l16_a_cancelled_predecessor_cannot_be_renewed() {
        let prior = cancelled();
        assert_eq!(prior.end_reason(), Some(EndReason::Cancelled));
        assert_renew_refused(prior);
    }

    #[test]
    fn inv_l16_a_renewal_on_another_unit_is_refused() {
        let new = NewLease {
            unit_id: UnitId::from_raw(11),
            ..renewal_terms()
        };
        assert_eq!(
            Lease::draft_renewal(&active(), new),
            Err(LeasingError::RenewalOnDifferentUnit {
                prior_unit_id: UnitId::from_raw(10),
                renewal_unit_id: UnitId::from_raw(11),
            })
        );
    }

    #[test]
    fn inv_l16_the_status_check_comes_before_the_unit_check() {
        let new = NewLease {
            unit_id: UnitId::from_raw(11),
            ..renewal_terms()
        };
        assert_eq!(
            Lease::draft_renewal(&draft(), new),
            Err(LeasingError::InvalidTransition {
                status: LeaseStatus::Draft,
                operation: "renew",
            })
        );
    }

    #[test]
    fn inv_l16_an_accepted_predecessor_still_needs_tenants() {
        let new = NewLease {
            tenant_ids: Vec::new(),
            ..renewal_terms()
        };
        assert_eq!(
            Lease::draft_renewal(&active(), new),
            Err(LeasingError::NoTenants)
        );
    }

    #[test]
    fn sign_moves_draft_to_signed() {
        let mut lease = draft();
        assert_eq!(
            lease.sign(),
            Ok(LeaseSigned {
                lease_id: LeaseId::from_raw(1)
            })
        );
        assert_eq!(lease.status(), LeaseStatus::Signed);
    }

    #[test]
    fn cancel_signed_before_term_start_succeeds() {
        let mut lease = signed();
        let event = lease.cancel(TERM_START - days(1)).unwrap();
        assert_eq!(
            event,
            LeaseEnded {
                lease_id: LeaseId::from_raw(1),
                reason: EndReason::Cancelled,
                actual_end: None,
            }
        );
        assert_eq!(lease.status(), LeaseStatus::Ended);
        assert_eq!(lease.end_reason(), Some(EndReason::Cancelled));
        assert_eq!(lease.actual_end(), None);
    }

    #[test]
    fn activate_on_term_start_moves_signed_to_active() {
        let mut lease = signed();
        let clock = FixedClock::new(TERM_START);
        assert_eq!(
            lease.activate(clock.today()),
            Ok(Some(LeaseActivated {
                lease_id: LeaseId::from_raw(1)
            }))
        );
        assert_eq!(lease.status(), LeaseStatus::Active);
    }

    #[test]
    fn activate_before_term_start_is_noop() {
        let mut lease = signed();
        let clock = FixedClock::new(TERM_START - days(1));
        assert_eq!(lease.activate(clock.today()), Ok(None));
        assert_eq!(lease.status(), LeaseStatus::Signed);
    }

    #[test]
    fn activate_twice_is_noop() {
        let mut lease = signed();
        let clock = FixedClock::new(TERM_START + days(3));
        assert!(lease.activate(clock.today()).unwrap().is_some());
        assert_eq!(lease.activate(clock.today()), Ok(None));
        assert_eq!(lease.status(), LeaseStatus::Active);
    }

    #[test]
    fn can_discard_only_a_draft() {
        assert!(draft().can_discard());
        assert!(!signed().can_discard());
        assert!(!active().can_discard());
        assert!(!ended().can_discard());
    }

    #[test]
    fn inv_l5_sign_signed_rejected() {
        assert_invalid_transition(&mut signed(), |l| l.sign());
    }

    #[test]
    fn inv_l5_sign_active_rejected() {
        assert_invalid_transition(&mut active(), |l| l.sign());
    }

    #[test]
    fn inv_l5_cancel_draft_rejected() {
        assert_invalid_transition(&mut draft(), |l| l.cancel(TERM_START - days(1)));
    }

    #[test]
    fn inv_l5_cancel_signed_on_term_start_rejected() {
        assert_invalid_transition(&mut signed(), |l| l.cancel(TERM_START));
    }

    #[test]
    fn inv_l5_cancel_signed_after_term_start_rejected() {
        assert_invalid_transition(&mut signed(), |l| l.cancel(TERM_START + days(1)));
    }

    #[test]
    fn inv_l5_cancel_active_rejected() {
        assert_invalid_transition(&mut active(), |l| l.cancel(TERM_START - days(1)));
    }

    #[test]
    fn inv_l5_activate_draft_rejected() {
        assert_invalid_transition(&mut draft(), |l| l.activate(TERM_START));
    }

    #[test]
    fn inv_l5_end_draft_rejected() {
        assert_invalid_transition(&mut draft(), |l| l.end(TERM_END));
    }

    #[test]
    fn inv_l5_end_signed_rejected() {
        assert_invalid_transition(&mut signed(), |l| l.end(TERM_END));
    }

    #[test]
    fn inv_l5_ended_lease_rejects_every_operation() {
        for mut lease in [ended(), cancelled()] {
            assert_invalid_transition(&mut lease, |l| l.sign());
            assert_invalid_transition(&mut lease, |l| l.cancel(TERM_START - days(1)));
            assert_invalid_transition(&mut lease, |l| l.activate(TERM_START));
            assert_invalid_transition(&mut lease, |l| l.end(TERM_END));
            assert_invalid_transition(&mut lease, |l| {
                l.change_rent(period("2027-06"), shekels(470_000), period("2027-06"))
            });
        }
    }

    #[test]
    fn inv_l5_rejected_transition_leaves_lease_unchanged() {
        let mut lease = ended();
        let (status, reason, actual_end) = (lease.status(), lease.end_reason(), lease.actual_end());
        assert!(lease
            .end_for_renewal(&renewal_starting(TERM_END + days(10)))
            .is_err());
        assert!(lease.cancel(TERM_START - days(1)).is_err());
        assert_eq!(lease.status(), status);
        assert_eq!(lease.end_reason(), reason);
        assert_eq!(lease.actual_end(), actual_end);
    }

    #[test]
    fn holdover_flag_after_term_end_without_action() {
        let lease = active();
        assert!(!lease.is_holdover(FixedClock::new(TERM_END).today()));
        assert_eq!(lease.status(), LeaseStatus::Active);
        assert!(lease.is_holdover(FixedClock::new(TERM_END + days(1)).today()));
        assert_eq!(lease.status(), LeaseStatus::Active);
        assert!(lease.is_holdover(TERM_END + days(400)));
        assert_eq!(lease.status(), LeaseStatus::Active);
    }

    #[test]
    fn holdover_only_applies_to_active_leases() {
        let later = TERM_END + days(60);
        for lease in [draft(), signed(), ended(), cancelled()] {
            assert!(!lease.is_holdover(later), "{:?}", lease.status());
        }
    }

    #[test]
    fn holdover_billable_periods_run_through_up_to() {
        let lease = active();
        let up_to = date!(2027 - 06 - 14);
        assert!(lease.is_holdover(up_to));

        let billable = lease.billable_periods(up_to);
        assert_eq!(billable, periods("2026-03", "2027-06"));
        assert!(billable.contains(&RentPeriod::of(TERM_END).unwrap()));
        assert_eq!(billable.last(), Some(&RentPeriod::of(up_to).unwrap()));
    }

    #[test]
    fn active_lease_billable_periods_stop_at_up_to_inside_the_term() {
        let lease = active();
        assert_eq!(
            lease.billable_periods(date!(2026 - 05 - 02)),
            periods("2026-03", "2026-05")
        );
    }

    #[test]
    fn early_termination_billable_periods_stop_at_actual_end_period() {
        let mut lease = active();
        let actual_end = date!(2026 - 09 - 17);
        lease.end(actual_end).unwrap();
        assert_eq!(lease.end_reason(), Some(EndReason::Terminated));

        let billable = lease.billable_periods(date!(2028 - 01 - 01));
        assert!(billable.contains(&period("2026-09")));
        assert_eq!(billable, periods("2026-03", "2026-09"));
    }

    #[test]
    fn ended_lease_billable_periods_never_pass_up_to() {
        let mut lease = active();
        lease.end(date!(2026 - 09 - 17)).unwrap();
        assert_eq!(
            lease.billable_periods(date!(2026 - 06 - 30)),
            periods("2026-03", "2026-06")
        );
    }

    #[test]
    fn cancelled_lease_has_no_billable_periods() {
        let up_to = TERM_END + days(90);
        for lease in [cancelled(), draft(), signed()] {
            assert_eq!(
                lease.billable_periods(up_to),
                Vec::new(),
                "{:?}",
                lease.status()
            );
        }
    }

    fn range(start: Date, end: Date) -> Option<DateRange> {
        Some(DateRange::new(start, end).unwrap())
    }

    #[test]
    fn effective_range_of_signed_is_its_term() {
        assert_eq!(
            signed().effective_range(TERM_END + days(30)),
            range(TERM_START, TERM_END)
        );
    }

    #[test]
    fn effective_range_of_active_inside_its_term_ends_on_term_end() {
        let today = TERM_START + days(10);
        assert_eq!(active().effective_range(today), range(TERM_START, TERM_END));
    }

    #[test]
    fn effective_range_of_active_in_holdover_runs_through_today() {
        let today = TERM_END + days(30);
        assert_eq!(active().effective_range(today), range(TERM_START, today));
    }

    #[test]
    fn effective_range_of_ended_stops_at_actual_end() {
        let actual_end = TERM_START + days(60);
        let mut lease = active();
        lease.end(actual_end).unwrap();
        assert_eq!(
            lease.effective_range(TERM_END),
            range(TERM_START, actual_end)
        );
        assert_eq!(
            ended().effective_range(TERM_END + days(30)),
            range(TERM_START, TERM_END)
        );
    }

    #[test]
    fn effective_range_of_cancelled_is_none() {
        let lease = cancelled();
        assert_eq!(lease.end_reason(), Some(EndReason::Cancelled));
        assert_eq!(lease.actual_end(), None);
        assert_eq!(lease.effective_range(TERM_START), None);
    }

    #[test]
    fn effective_range_of_draft_is_none() {
        assert_eq!(draft().effective_range(TERM_START), None);
    }

    #[test]
    fn change_rent_updates_the_lease_schedule() {
        let mut lease = active();
        let event = lease
            .change_rent(period("2026-08"), shekels(470_000), period("2026-07"))
            .unwrap();
        assert_eq!(event.amount, shekels(470_000));
        assert_eq!(
            lease.rent_schedule().rent_for(period("2026-08")),
            Some(shekels(470_000))
        );
        assert_eq!(
            lease.change_rent(period("2026-06"), shekels(480_000), period("2026-07")),
            Err(LeasingError::RetroactiveRentChange {
                effective_from: period("2026-06"),
                first_unposted: period("2026-07"),
            })
        );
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

    fn assert_round_trips(lease: &Lease) {
        assert_eq!(Lease::restore(parts_of(lease)), Ok(lease.clone()));
    }

    fn mismatch(
        status: LeaseStatus,
        end_reason: Option<EndReason>,
        actual_end: Option<Date>,
    ) -> Result<Lease, LeasingError> {
        Err(LeasingError::InconsistentParts(
            InconsistentParts::StatusMismatch {
                status,
                end_reason,
                actual_end,
            },
        ))
    }

    fn restore_with(edit: impl FnOnce(&mut LeaseParts)) -> Result<Lease, LeasingError> {
        let mut parts = parts_of(&ended());
        edit(&mut parts);
        Lease::restore(parts)
    }

    #[test]
    fn restore_round_trips_every_status_and_end_reason() {
        let mut terminated = active();
        terminated.end(TERM_END - days(30)).unwrap();
        let mut renewed = active();
        renewed
            .end_for_renewal(&renewal_starting(TERM_END + days(1)))
            .unwrap();
        assert_eq!(ended().end_reason(), Some(EndReason::MovedOut));
        assert_eq!(terminated.end_reason(), Some(EndReason::Terminated));
        assert_eq!(renewed.end_reason(), Some(EndReason::Renewed));

        for lease in [
            draft(),
            signed(),
            active(),
            ended(),
            terminated,
            renewed,
            cancelled(),
        ] {
            assert_round_trips(&lease);
        }
    }

    #[test]
    fn restore_round_trips_a_cancelled_lease_without_actual_end() {
        let lease = cancelled();
        assert_eq!(lease.status(), LeaseStatus::Ended);
        assert_eq!(lease.end_reason(), Some(EndReason::Cancelled));
        assert_eq!(lease.actual_end(), None);
        assert_round_trips(&lease);
    }

    #[test]
    fn restore_round_trips_a_renewal_with_unsorted_tenants_and_rent_changes() {
        let mut lease = Lease::draft_renewal(
            &active_with_id(7),
            NewLease {
                tenant_ids: vec![TenantId::from_raw(3), TenantId::from_raw(1)],
                ..standard_terms()
            },
        )
        .unwrap();
        lease.sign().unwrap();
        lease.activate(TERM_START).unwrap();
        lease
            .change_rent(period("2026-06"), shekels(460_000), period("2026-04"))
            .unwrap();
        lease
            .change_rent(period("2026-10"), shekels(470_000), period("2026-07"))
            .unwrap();
        assert_eq!(lease.rent_schedule().entries().len(), 3);

        let restored = Lease::restore(parts_of(&lease)).unwrap();
        assert_eq!(
            restored.tenant_ids(),
            &[TenantId::from_raw(3), TenantId::from_raw(1)]
        );
        assert_eq!(restored.renewed_from_id(), Some(LeaseId::from_raw(7)));
        assert_eq!(restored, lease);
    }

    #[test]
    fn restore_keeps_an_active_lease_past_its_term_active() {
        let lease = active();
        assert!(lease.is_holdover(TERM_END + days(90)));

        let restored = Lease::restore(parts_of(&lease)).unwrap();
        assert_eq!(restored.status(), LeaseStatus::Active);
        assert_eq!(restored.end_reason(), None);
        assert_eq!(restored.actual_end(), None);
    }

    #[test]
    fn inv_l1_restore_rejects_a_term_that_does_not_start_before_it_ends() {
        let result = restore_with(|parts| {
            parts.term = DateRange::new(TERM_START, TERM_START).unwrap();
            parts.actual_end = Some(TERM_START);
        });
        assert_eq!(
            result,
            Err(LeasingError::TermStartNotBeforeEnd {
                start: TERM_START,
                end: TERM_START,
            })
        );
    }

    #[test]
    fn inv_l1_restore_rejects_an_actual_end_before_the_term_start() {
        let result = restore_with(|parts| parts.actual_end = Some(TERM_START - days(1)));
        assert_eq!(
            result,
            Err(LeasingError::ActualEndBeforeTermStart {
                actual_end: TERM_START - days(1),
                term_start: TERM_START,
            })
        );
    }

    #[test]
    fn inv_l3_restore_rejects_a_due_day_out_of_range() {
        for due_day in [0, 29] {
            assert_eq!(
                restore_with(|parts| parts.due_day = due_day),
                Err(LeasingError::InvalidDueDay(due_day))
            );
        }
    }

    #[test]
    fn inv_l4_restore_rejects_a_negative_deposit() {
        assert_eq!(
            restore_with(|parts| parts.deposit = shekels(-1)),
            Err(LeasingError::NegativeDeposit(shekels(-1)))
        );
    }

    #[test]
    fn inv_l4_restore_rejects_a_zero_rent() {
        assert_eq!(
            restore_with(|parts| parts.rent_schedule[0].1 = shekels(0)),
            Err(LeasingError::NonPositiveRent(shekels(0)))
        );
    }

    #[test]
    fn inv_l5_restore_rejects_an_end_reason_on_a_lease_that_has_not_ended() {
        for status in [LeaseStatus::Draft, LeaseStatus::Signed, LeaseStatus::Active] {
            let result = restore_with(|parts| {
                parts.status = status;
                parts.actual_end = None;
            });
            assert_eq!(result, mismatch(status, Some(EndReason::MovedOut), None));
        }
    }

    #[test]
    fn inv_l5_restore_rejects_an_actual_end_on_a_lease_that_has_not_ended() {
        let result = restore_with(|parts| {
            parts.status = LeaseStatus::Signed;
            parts.end_reason = None;
        });
        assert_eq!(result, mismatch(LeaseStatus::Signed, None, Some(TERM_END)));
    }

    #[test]
    fn inv_l5_restore_rejects_an_ended_lease_without_end_reason() {
        let result = restore_with(|parts| parts.end_reason = None);
        assert_eq!(result, mismatch(LeaseStatus::Ended, None, Some(TERM_END)));
    }

    #[test]
    fn inv_l5_restore_rejects_a_moved_out_lease_without_actual_end() {
        let result = restore_with(|parts| parts.actual_end = None);
        assert_eq!(
            result,
            mismatch(LeaseStatus::Ended, Some(EndReason::MovedOut), None)
        );
    }

    #[test]
    fn inv_l5_restore_rejects_a_cancelled_lease_with_actual_end() {
        let result = restore_with(|parts| parts.end_reason = Some(EndReason::Cancelled));
        assert_eq!(
            result,
            mismatch(
                LeaseStatus::Ended,
                Some(EndReason::Cancelled),
                Some(TERM_END)
            )
        );
    }

    #[test]
    fn inv_l6_restore_rejects_a_schedule_starting_before_the_term() {
        let result = restore_with(|parts| parts.rent_schedule[0].0 = period("2026-02"));
        assert_eq!(
            result,
            Err(LeasingError::InconsistentParts(
                InconsistentParts::ScheduleNotAtTermStart {
                    schedule_start: period("2026-02"),
                    term_start: period("2026-03"),
                }
            ))
        );
    }

    #[test]
    fn inv_l6_restore_rejects_a_schedule_starting_after_the_term() {
        let result = restore_with(|parts| parts.rent_schedule[0].0 = period("2026-04"));
        assert_eq!(
            result,
            Err(LeasingError::InconsistentParts(
                InconsistentParts::ScheduleNotAtTermStart {
                    schedule_start: period("2026-04"),
                    term_start: period("2026-03"),
                }
            ))
        );
    }

    #[test]
    fn inv_l6_restore_rejects_an_empty_schedule() {
        assert_eq!(
            restore_with(|parts| parts.rent_schedule.clear()),
            Err(LeasingError::InconsistentParts(
                InconsistentParts::EmptyRentSchedule
            ))
        );
    }

    #[test]
    fn inv_l6_restore_rejects_an_unsorted_schedule() {
        let result = restore_with(|parts| {
            parts.rent_schedule = vec![
                (period("2026-03"), shekels(450_000)),
                (period("2026-05"), shekels(460_000)),
                (period("2026-04"), shekels(470_000)),
            ];
        });
        assert_eq!(
            result,
            Err(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-04"),
                latest: period("2026-05"),
            })
        );
    }

    #[test]
    fn inv_l6_restore_rejects_mixed_currencies() {
        let usd = Currency::new("USD").unwrap();
        let dollars = Money::new(120_000, usd, usd).unwrap();
        let result = restore_with(|parts| {
            parts.rent_schedule.push((period("2026-06"), dollars));
        });
        assert_eq!(
            result,
            Err(LeasingError::RentCurrencyMismatch {
                expected: ils(),
                found: usd,
            })
        );
    }

    #[test]
    fn inv_l5_restore_rejects_a_lease_renewed_from_itself() {
        let result = restore_with(|parts| parts.renewed_from_id = Some(parts.id));
        assert_eq!(
            result,
            Err(LeasingError::InconsistentParts(
                InconsistentParts::RenewedFromItself(LeaseId::from_raw(1))
            ))
        );
    }

    proptest! {
        #[test]
        fn billable_periods_are_contiguous_from_term_start(
            end_offset in 0i64..900,
            up_to_offset in 0i64..1200,
            ends in any::<bool>(),
        ) {
            let mut lease = active();
            let up_to = TERM_START + days(up_to_offset);
            let last_day = if ends {
                let actual_end = TERM_START + days(end_offset);
                lease.end(actual_end).unwrap();
                actual_end.min(up_to)
            } else {
                up_to
            };

            let billable = lease.billable_periods(up_to);
            prop_assert_eq!(billable.first(), Some(&RentPeriod::of(TERM_START).unwrap()));
            prop_assert_eq!(billable.last(), Some(&RentPeriod::of(last_day).unwrap()));
            for pair in billable.windows(2) {
                prop_assert_eq!(pair[0].next(), Some(pair[1]));
            }
        }
    }
}
