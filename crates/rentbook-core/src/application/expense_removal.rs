//! Deleting an Expense touches two contexts, so it lives here rather than in Expenses, which
//! Documents already reads.

use crate::documents::application::remove_record_documents;
use crate::documents::domain::EntityKind;
use crate::shared::ExpenseId;

use super::{AppError, UnitOfWorkTransaction};

/// Removes the expense and only its document links, in the caller's run: every Document stays
/// stored, and one filed nowhere else becomes Unlinked, so a later expense reusing the id
/// inherits none of them.
pub fn delete_expense(tx: &mut dyn UnitOfWorkTransaction, id: ExpenseId) -> Result<(), AppError> {
    let expenses = tx.expenses().0;
    if expenses.get(id)?.is_none() {
        return Err(AppError::ExpenseNotFound(id));
    }
    expenses.remove(id)?;
    remove_record_documents(tx.documents().0, EntityKind::Expense, id.raw())
}
