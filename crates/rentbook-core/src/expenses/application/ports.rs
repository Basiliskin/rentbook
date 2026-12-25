use thiserror::Error;

use crate::expenses::domain::{CategoryName, Expense, ExpenseCategory, SeededCategoryKey, Vendor};
use crate::shared::{ExpenseCategoryId, ExpenseId, VendorId};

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
    /// Whether any expense, of any year or property, names the category (INV-E5).
    fn names_category(&self, category: ExpenseCategoryId) -> Result<bool, ExpenseRepositoryError>;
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

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExpenseCategoryRepositoryError {
    #[error("expense category storage failed: {0}")]
    Storage(String),
}

pub trait ExpenseCategoryRepository {
    /// Every category, the nine built-in ones first in their seeded order.
    fn list(&self) -> Result<Vec<ExpenseCategory>, ExpenseCategoryRepositoryError>;
    fn get(
        &self,
        id: ExpenseCategoryId,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError>;
    fn find_by_key(
        &self,
        key: SeededCategoryKey,
    ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError>;
    /// Stores a new landlord category with no seed key and returns the id it was given.
    fn insert(
        &mut self,
        name: &CategoryName,
    ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError>;
    /// Changes only the name; the id and any seed key stay.
    fn rename(
        &mut self,
        id: ExpenseCategoryId,
        name: &CategoryName,
    ) -> Result<(), ExpenseCategoryRepositoryError>;
    fn delete(&mut self, id: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError>;
}
