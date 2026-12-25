//! Each id is its own type, so one kind cannot be passed where another is expected:
//!
//! ```compile_fail
//! use rentbook_core::shared::{LeaseId, UnitId};
//!
//! fn lease_ledger(_: LeaseId) {}
//! lease_ledger(UnitId::from_raw(7));
//! ```

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeaseId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TenantId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LedgerEntryId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PropertyId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DocumentId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpenseId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VendorId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExpenseCategoryId(u64);

macro_rules! raw_conversions {
    ($($id:ident),*) => {$(
        impl $id {
            pub const fn from_raw(raw: u64) -> Self {
                Self(raw)
            }

            pub const fn raw(&self) -> u64 {
                self.0
            }
        }
    )*};
}

raw_conversions!(
    LeaseId,
    UnitId,
    TenantId,
    LedgerEntryId,
    PropertyId,
    DocumentId,
    ExpenseId,
    VendorId,
    ExpenseCategoryId
);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_round_trip_their_raw_value_and_order_by_it() {
        assert_eq!(LeaseId::from_raw(42).raw(), 42);
        assert!(UnitId::from_raw(1) < UnitId::from_raw(2));
        let tenants: HashSet<_> = [TenantId::from_raw(3), TenantId::from_raw(3)].into();
        assert_eq!(tenants.len(), 1);
        assert_ne!(LedgerEntryId::from_raw(1), LedgerEntryId::from_raw(2));
        assert_eq!(PropertyId::from_raw(5).raw(), 5);
        assert_eq!(DocumentId::from_raw(6).raw(), 6);
        assert_eq!(ExpenseId::from_raw(7).raw(), 7);
        assert_eq!(VendorId::from_raw(8).raw(), 8);
        assert_eq!(ExpenseCategoryId::from_raw(9).raw(), 9);
    }
}
