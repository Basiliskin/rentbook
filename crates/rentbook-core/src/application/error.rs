use thiserror::Error;

use crate::billing::domain::BillingError;
use crate::leasing::application::LeaseRepositoryError;
use crate::leasing::domain::LeasingError;
use crate::shared::{LeaseId, RentPeriodError};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppError {
    #[error(transparent)]
    Leasing(#[from] LeasingError),
    #[error(transparent)]
    Billing(#[from] BillingError),
    #[error(transparent)]
    Period(#[from] RentPeriodError),
    #[error("lease {0:?} was not found")]
    LeaseNotFound(LeaseId),
    #[error("lease {0:?} already exists")]
    LeaseAlreadyExists(LeaseId),
    #[error("event handler failed: {0}")]
    HandlerFailed(String),
}

impl From<LeaseRepositoryError> for AppError {
    fn from(error: LeaseRepositoryError) -> Self {
        match error {
            LeaseRepositoryError::AlreadyExists(id) => AppError::LeaseAlreadyExists(id),
        }
    }
}
