//! Deleting a Vendor touches Expenses and Documents, so it lives here beside expense removal.

use crate::documents::application::remove_record_documents;
use crate::documents::domain::EntityKind;
use crate::expenses::domain::ExpensesError;
use crate::shared::VendorId;

use super::{AppError, UnitOfWorkTransaction};

/// INV-E3: a vendor an Expense names is never deleted, only hidden. Otherwise removes the vendor
/// and only its document links, in the caller's run: every Document stays stored, and a later
/// vendor reusing the id inherits none of them.
pub fn delete_vendor(tx: &mut dyn UnitOfWorkTransaction, id: VendorId) -> Result<(), AppError> {
    let (expenses, vendors, _) = tx.expenses_and_vendors();
    if vendors.get(id)?.is_none() {
        return Err(AppError::VendorNotFound(id));
    }
    if expenses.names_vendor(id)? {
        return Err(ExpensesError::VendorInUse.into());
    }
    vendors.remove(id)?;
    remove_record_documents(tx.documents().0, EntityKind::Vendor, id.raw())
}
