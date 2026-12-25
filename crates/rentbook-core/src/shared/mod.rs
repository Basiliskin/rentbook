//! Shared kernel: money, dates, rent periods, identifiers, the email rule and the clock port.

mod clock;
mod date_range;
mod email;
mod ids;
mod money;
mod rent_period;

pub use clock::{Clock, FixedClock};
pub use date_range::{DateRange, DateRangeError};
pub use email::is_plausible_email;
pub use ids::{
    DocumentId, ExpenseCategoryId, ExpenseId, LeaseId, LedgerEntryId, PropertyId, TenantId, UnitId,
    VendorId,
};
pub use money::{Currency, Money, MoneyError};
pub use rent_period::{RentPeriod, RentPeriodError};
