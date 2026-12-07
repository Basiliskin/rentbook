//! Application plumbing shared by Leasing and Billing: the error type and the unit of work.

#[cfg(test)]
pub(crate) mod broken_storage;
#[cfg(any(test, feature = "test-support"))]
pub mod contract;
mod error;
mod unit_of_work;

pub use error::AppError;
pub use unit_of_work::{EventHandler, InMemoryUnitOfWork, Transaction, UnitOfWorkTransaction};
