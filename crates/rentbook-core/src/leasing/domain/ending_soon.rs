use time::{Date, Duration};

use super::{Lease, LeaseStatus};

pub const NOTICE_WARNING_DAYS: i64 = 14;
pub const END_WARNING_DAYS: i64 = 60;

/// Why an Active lease is flagged Ending soon, counted from today. Display only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndingSoon {
    pub days_to_term_end: i64,
    pub notice_deadline: Option<Date>,
    /// Negative once the Notice Deadline has passed.
    pub days_to_notice_deadline: Option<i64>,
}

/// A Signed lease renewing this one; a Draft renewal is not yet a promise to stay.
pub fn has_signed_renewal(lease: &Lease, leases: &[Lease]) -> bool {
    leases.iter().any(|other| {
        other.status() == LeaseStatus::Signed && other.renewed_from_id() == Some(lease.id())
    })
}

/// An Active lease, holdover included, with no Signed renewal is Ending soon from 14 days
/// before its Notice Deadline, or from 60 days before term end when it has no notice
/// period, and stays so every day after. It never changes the lease (ADR 0002).
pub fn ending_soon(lease: &Lease, leases: &[Lease], today: Date) -> Option<EndingSoon> {
    if lease.status() != LeaseStatus::Active || has_signed_renewal(lease, leases) {
        return None;
    }
    let notice_deadline = lease.notice_deadline();
    let window_start = match notice_deadline {
        Some(deadline) => deadline.checked_sub(Duration::days(NOTICE_WARNING_DAYS)),
        None => lease
            .term()
            .end()
            .checked_sub(Duration::days(END_WARNING_DAYS)),
    }
    .unwrap_or(Date::MIN);
    if today < window_start {
        return None;
    }
    Some(EndingSoon {
        days_to_term_end: (lease.term().end() - today).whole_days(),
        notice_deadline,
        days_to_notice_deadline: notice_deadline.map(|deadline| (deadline - today).whole_days()),
    })
}
