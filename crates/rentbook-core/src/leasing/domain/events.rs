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
