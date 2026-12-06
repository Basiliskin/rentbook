use thiserror::Error;

use crate::billing::application::LedgerRepositoryError;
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
    #[error("storage failed: {0}")]
    Storage(String),
}

impl From<LeaseRepositoryError> for AppError {
    fn from(error: LeaseRepositoryError) -> Self {
        match error {
            LeaseRepositoryError::AlreadyExists(id) => AppError::LeaseAlreadyExists(id),
            LeaseRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<LedgerRepositoryError> for AppError {
    fn from(error: LedgerRepositoryError) -> Self {
        match error {
            LedgerRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_faults_from_either_repository_keep_their_message() {
        assert_eq!(
            AppError::from(LeaseRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
        assert_eq!(
            AppError::from(LedgerRepositoryError::Storage("corrupt page".into())),
            AppError::Storage("corrupt page".into())
        );
    }

    #[test]
    fn duplicate_lease_still_maps_to_lease_already_exists() {
        let id = LeaseId::from_raw(1);
        assert_eq!(
            AppError::from(LeaseRepositoryError::AlreadyExists(id)),
            AppError::LeaseAlreadyExists(id)
        );
    }
}
