use thiserror::Error;

use crate::leasing::domain::{Lease, Tenant};
use crate::shared::{LeaseId, TenantId, UnitId};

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

    /// The highest lease id committed or staged in this transaction, plus one.
    fn next_id(&self) -> Result<LeaseId, LeaseRepositoryError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TenantRepositoryError {
    #[error("tenant {0:?} was not found")]
    NotFound(TenantId),
    #[error("tenant {0:?} already exists")]
    AlreadyExists(TenantId),
    #[error("tenant storage failed: {0}")]
    Storage(String),
}

pub trait TenantRepository {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError>;
    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError>;
    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError>;
    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError>;

    /// The highest tenant id committed or staged in this transaction, plus one.
    fn next_id(&self) -> Result<TenantId, TenantRepositoryError>;
}
