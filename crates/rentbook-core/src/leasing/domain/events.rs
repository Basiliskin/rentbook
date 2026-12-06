use time::Date;

use crate::shared::LeaseId;

use super::lease_status::EndReason;

pub use super::rent_schedule::RentChanged;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseSigned {
    pub lease_id: LeaseId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseActivated {
    pub lease_id: LeaseId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseEnded {
    pub lease_id: LeaseId,
    pub reason: EndReason,
    pub actual_end: Option<Date>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseRenewed {
    pub predecessor_id: LeaseId,
    pub renewal_id: LeaseId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeasingEvent {
    LeaseSigned(LeaseSigned),
    LeaseActivated(LeaseActivated),
    LeaseEnded(LeaseEnded),
    LeaseRenewed(LeaseRenewed),
    RentChanged(RentChanged),
}
