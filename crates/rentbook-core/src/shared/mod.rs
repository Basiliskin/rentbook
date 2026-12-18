//! Shared kernel: money, dates, rent periods, identifiers and the clock port.

mod clock;
mod date_range;
mod ids;
mod money;
mod rent_period;

pub use clock::{Clock, FixedClock};
pub use date_range::{DateRange, DateRangeError};
pub use ids::{DocumentId, ExpenseId, LeaseId, LedgerEntryId, PropertyId, TenantId, UnitId};
pub use money::{Currency, Money, MoneyError};
pub use rent_period::{RentPeriod, RentPeriodError};
