use thiserror::Error;

use crate::leasing::domain::Lease;
use crate::shared::{LeaseId, UnitId};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LeaseRepositoryError {
    #[error("lease {0:?} already exists")]
    AlreadyExists(LeaseId),
}

pub trait LeaseRepository {
    fn get(&self, id: LeaseId) -> Option<Lease>;
    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError>;
    fn save(&mut self, lease: Lease);
    fn remove(&mut self, id: LeaseId);
    fn leases_on_unit(&self, unit_id: UnitId) -> Vec<Lease>;
    fn all(&self) -> Vec<Lease>;
}
