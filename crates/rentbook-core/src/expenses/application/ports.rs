use thiserror::Error;

use crate::expenses::domain::Expense;
use crate::shared::ExpenseId;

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
}
