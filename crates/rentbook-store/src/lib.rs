#![forbid(unsafe_code)]
//! SQLite persistence for Rentbook's aggregates, inside the encrypted vault.
//!
//! All SQL and row mapping live here: `rentbook-core` stays free of SQLite and
//! `rentbook-vault` stays free of domain code.

mod deposit_repository;
mod document_repository;
mod expense_category_repository;
mod expense_repository;
mod lease_repository;
mod lease_tracking_repository;
mod ledger_repository;
mod mapping;
mod migrations;
mod property_repository;
mod tenant_repository;
mod unit_of_work;
mod vendor_repository;

pub use deposit_repository::SqliteDepositAccountRepository;
pub use document_repository::SqliteDocumentRepository;
pub use expense_category_repository::SqliteExpenseCategoryRepository;
pub use expense_repository::SqliteExpenseRepository;
pub use lease_repository::SqliteLeaseRepository;
pub use lease_tracking_repository::SqliteLeaseTrackingRepository;
pub use ledger_repository::SqliteLeaseLedgerRepository;
pub use migrations::migrations;
pub use property_repository::SqlitePropertyRepository;
pub use tenant_repository::SqliteTenantRepository;
pub use unit_of_work::SqliteUnitOfWork;
pub use vendor_repository::SqliteVendorRepository;
