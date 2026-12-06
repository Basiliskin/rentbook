use thiserror::Error;

use crate::leasing::domain::Lease;
use crate::shared::{LeaseId, UnitId};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LeaseRepositoryError {
    #[error("lease {0:?} already exists")]
    AlreadyExists(LeaseId),
    #[error("lease storage failed: {0}")]
    Storage(String),
}

pub trait LeaseRepository {
    fn get(&self, id: LeaseId) -> Result<Option<Lease>, LeaseRepositoryError>;
    fn insert(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError>;
    fn save(&mut self, lease: Lease) -> Result<(), LeaseRepositoryError>;
    fn remove(&mut self, id: LeaseId) -> Result<(), LeaseRepositoryError>;
    fn leases_on_unit(&self, unit_id: UnitId) -> Result<Vec<Lease>, LeaseRepositoryError>;
    fn all(&self) -> Result<Vec<Lease>, LeaseRepositoryError>;
}
