use thiserror::Error;

use crate::billing::application::{
    DepositAccountRepositoryError, LeaseTrackingRepositoryError, LedgerRepositoryError,
};
use crate::billing::domain::{BillingError, DepositError};
use crate::documents::application::DocumentRepositoryError;
use crate::documents::domain::{DocumentLink, DocumentsError};
use crate::expenses::application::{
    ExpenseCategoryRepositoryError, ExpenseRepositoryError, VendorRepositoryError,
};
use crate::expenses::domain::ExpensesError;
use crate::leasing::application::{LeaseRepositoryError, TenantRepositoryError};
use crate::leasing::domain::LeasingError;
use crate::properties::application::{PropertyRepositoryError, UnitLookupError};
use crate::properties::domain::PropertiesError;
use crate::shared::{
    DocumentId, ExpenseId, LeaseId, PropertyId, RentPeriodError, TenantId, UnitId, VendorId,
};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppError {
    #[error(transparent)]
    Leasing(#[from] LeasingError),
    #[error(transparent)]
    Billing(#[from] BillingError),
    #[error(transparent)]
    Deposit(#[from] DepositError),
    #[error(transparent)]
    Properties(#[from] PropertiesError),
    #[error(transparent)]
    Period(#[from] RentPeriodError),
    #[error(transparent)]
    Documents(#[from] DocumentsError),
    #[error(transparent)]
    Expenses(#[from] ExpensesError),
    #[error("lease {0:?} was not found")]
    LeaseNotFound(LeaseId),
    #[error("lease {0:?} already exists")]
    LeaseAlreadyExists(LeaseId),
    #[error("property {0:?} was not found")]
    PropertyNotFound(PropertyId),
    #[error("property {0:?} already exists")]
    PropertyAlreadyExists(PropertyId),
    #[error("unit {0:?} was not found")]
    UnitNotFound(UnitId),
    #[error("tenant {0:?} was not found")]
    TenantNotFound(TenantId),
    #[error("tenant {0:?} already exists")]
    TenantAlreadyExists(TenantId),
    #[error("document {0:?} was not found")]
    DocumentNotFound(DocumentId),
    #[error("expense {0:?} was not found")]
    ExpenseNotFound(ExpenseId),
    #[error("vendor {0:?} was not found")]
    VendorNotFound(VendorId),
    #[error("linked {0:?} was not found")]
    UnknownLinkedEntity(DocumentLink),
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

impl From<TenantRepositoryError> for AppError {
    fn from(error: TenantRepositoryError) -> Self {
        match error {
            TenantRepositoryError::NotFound(id) => AppError::TenantNotFound(id),
            TenantRepositoryError::AlreadyExists(id) => AppError::TenantAlreadyExists(id),
            TenantRepositoryError::Storage(message) => AppError::Storage(message),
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

impl From<LeaseTrackingRepositoryError> for AppError {
    fn from(error: LeaseTrackingRepositoryError) -> Self {
        match error {
            LeaseTrackingRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<DepositAccountRepositoryError> for AppError {
    fn from(error: DepositAccountRepositoryError) -> Self {
        match error {
            DepositAccountRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<PropertyRepositoryError> for AppError {
    fn from(error: PropertyRepositoryError) -> Self {
        match error {
            PropertyRepositoryError::NotFound(id) => AppError::PropertyNotFound(id),
            PropertyRepositoryError::AlreadyExists(id) => AppError::PropertyAlreadyExists(id),
            PropertyRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<DocumentRepositoryError> for AppError {
    fn from(error: DocumentRepositoryError) -> Self {
        match error {
            DocumentRepositoryError::NotFound(id) => AppError::DocumentNotFound(id),
            DocumentRepositoryError::AlreadyExists(_) => AppError::Storage(error.to_string()),
            DocumentRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<ExpenseRepositoryError> for AppError {
    fn from(error: ExpenseRepositoryError) -> Self {
        match error {
            ExpenseRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<ExpenseCategoryRepositoryError> for AppError {
    fn from(error: ExpenseCategoryRepositoryError) -> Self {
        match error {
            ExpenseCategoryRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<VendorRepositoryError> for AppError {
    fn from(error: VendorRepositoryError) -> Self {
        match error {
            VendorRepositoryError::Storage(message) => AppError::Storage(message),
        }
    }
}

impl From<UnitLookupError> for AppError {
    fn from(error: UnitLookupError) -> Self {
        match error {
            UnitLookupError::Storage(message) => AppError::Storage(message),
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
        assert_eq!(
            AppError::from(LeaseTrackingRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
        assert_eq!(
            AppError::from(DepositAccountRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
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

    #[test]
    fn every_property_repository_error_maps_to_its_app_error() {
        let id = PropertyId::from_raw(3);
        assert_eq!(
            AppError::from(PropertyRepositoryError::NotFound(id)),
            AppError::PropertyNotFound(id)
        );
        assert_eq!(
            AppError::from(PropertyRepositoryError::AlreadyExists(id)),
            AppError::PropertyAlreadyExists(id)
        );
        assert_eq!(
            AppError::from(PropertyRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn every_tenant_repository_error_maps_to_its_app_error() {
        let id = TenantId::from_raw(4);
        assert_eq!(
            AppError::from(TenantRepositoryError::NotFound(id)),
            AppError::TenantNotFound(id)
        );
        assert_eq!(
            AppError::from(TenantRepositoryError::AlreadyExists(id)),
            AppError::TenantAlreadyExists(id)
        );
        assert_eq!(
            AppError::from(TenantRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn every_document_repository_error_maps_to_an_app_error() {
        let id = DocumentId::from_raw(5);
        assert_eq!(
            AppError::from(DocumentRepositoryError::NotFound(id)),
            AppError::DocumentNotFound(id)
        );
        assert!(matches!(
            AppError::from(DocumentRepositoryError::AlreadyExists(id)),
            AppError::Storage(_)
        ));
        assert_eq!(
            AppError::from(DocumentRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn expense_storage_fault_keeps_its_message() {
        assert_eq!(
            AppError::from(ExpenseRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn expense_category_storage_fault_keeps_its_message() {
        assert_eq!(
            AppError::from(ExpenseCategoryRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn vendor_storage_fault_keeps_its_message() {
        assert_eq!(
            AppError::from(VendorRepositoryError::Storage("locked".into())),
            AppError::Storage("locked".into())
        );
    }

    #[test]
    fn unit_lookup_storage_fault_keeps_its_message() {
        assert_eq!(
            AppError::from(UnitLookupError::Storage("corrupt page".into())),
            AppError::Storage("corrupt page".into())
        );
    }

    #[test]
    fn unit_lookup_keeps_the_repository_storage_message() {
        assert_eq!(
            UnitLookupError::from(PropertyRepositoryError::Storage("locked".into())),
            UnitLookupError::Storage("locked".into())
        );
    }
}
