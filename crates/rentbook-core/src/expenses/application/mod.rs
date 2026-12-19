//! Expenses application layer: the store ports, the expense and vendor use cases and the yearly
//! view.

mod ports;
mod use_cases;
mod vendor_use_cases;
mod year;

pub use ports::{
    ExpenseRepository, ExpenseRepositoryError, VendorRepository, VendorRepositoryError,
};
pub use use_cases::{edit_expense, record_expense};
pub use vendor_use_cases::{add_vendor, edit_vendor, set_vendor_hidden};
pub use year::{expenses_for_year, vendor_expenses_for_year, ExpenseYear};
