//! Application plumbing shared by the contexts: the error type, the unit of work and the use
//! cases that span contexts.

#[cfg(test)]
pub(crate) mod broken_storage;
#[cfg(any(test, feature = "test-support"))]
pub mod contract;
#[cfg(any(test, feature = "test-support"))]
pub mod contract_expenses;
mod error;
mod expense_removal;
mod overview;
mod unit_of_work;

pub use error::AppError;
pub use expense_removal::delete_expense;
pub use overview::{address_label, overview_summary, AttentionItem, OverviewSummary};
pub use unit_of_work::{EventHandler, InMemoryUnitOfWork, Transaction, UnitOfWorkTransaction};
