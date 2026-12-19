use thiserror::Error;

use crate::expenses::domain::{Expense, Vendor};
use crate::shared::{ExpenseId, VendorId};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExpenseRepositoryError {
    #[error("expense storage failed: {0}")]
    Storage(String),
}

pub trait ExpenseRepository {
    /// The highest expense id committed, staged or removed in this transaction, plus one.
    fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError>;
    fn get(&self, id: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError>;
    /// Inserts a new expense or replaces the stored one.
    fn save(&mut self, expense: &Expense) -> Result<(), ExpenseRepositoryError>;
    fn remove(&mut self, id: ExpenseId) -> Result<(), ExpenseRepositoryError>;
    /// Every expense, in id order.
    fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError>;
    /// Whether any expense names the vendor (INV-E3).
    fn names_vendor(&self, vendor: VendorId) -> Result<bool, ExpenseRepositoryError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VendorRepositoryError {
    #[error("vendor storage failed: {0}")]
    Storage(String),
}

pub trait VendorRepository {
    /// The highest vendor id committed, staged or removed in this transaction, plus one.
    fn next_id(&self) -> Result<VendorId, VendorRepositoryError>;
    fn get(&self, id: VendorId) -> Result<Option<Vendor>, VendorRepositoryError>;
    /// Inserts a new vendor or replaces the stored one.
    fn save(&mut self, vendor: &Vendor) -> Result<(), VendorRepositoryError>;
    fn remove(&mut self, id: VendorId) -> Result<(), VendorRepositoryError>;
    /// Every vendor, hidden ones included, in id order.
    fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError>;
}
