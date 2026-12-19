use time::Date;

use crate::shared::{ExpenseId, Money, PropertyId, UnitId, VendorId};

use super::errors::ExpensesError;

pub const MAX_NOTE_CHARS: usize = 2000;

/// The seeded categories, until a Settings screen lets the landlord add and rename them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExpenseCategory {
    Repair,
    Insurance,
    PropertyTax,
    BuildingFees,
    AgentFees,
    Accountant,
    BankFees,
    MortgageInterest,
    Other,
}

impl ExpenseCategory {
    pub const ALL: [ExpenseCategory; 9] = [
        ExpenseCategory::Repair,
        ExpenseCategory::Insurance,
        ExpenseCategory::PropertyTax,
        ExpenseCategory::BuildingFees,
        ExpenseCategory::AgentFees,
        ExpenseCategory::Accountant,
        ExpenseCategory::BankFees,
        ExpenseCategory::MortgageInterest,
        ExpenseCategory::Other,
    ];
}

/// What the landlord records about one payment. With no property it is a General Expense.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpenseDetails {
    pub property_id: Option<PropertyId>,
    pub unit_id: Option<UnitId>,
    pub category: ExpenseCategory,
    pub amount: Money,
    pub paid_on: Date,
    pub note: Option<String>,
    pub vendor_id: Option<VendorId>,
}

/// Every value of a stored expense, as `Expense::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpenseParts {
    pub id: ExpenseId,
    pub details: ExpenseDetails,
}

/// Which property, unit and vendor an expense names is checked by the use cases (INV-E1, INV-E4),
/// which can ask the other stores; the aggregate checks only what it can see on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expense {
    id: ExpenseId,
    details: ExpenseDetails,
}

impl Expense {
    pub fn new(id: ExpenseId, details: ExpenseDetails) -> Result<Self, ExpensesError> {
        Ok(Self {
            id,
            details: checked(details)?,
        })
    }

    pub fn restore(parts: ExpenseParts) -> Result<Self, ExpensesError> {
        Self::new(parts.id, parts.details)
    }

    /// Replaces every field; a field left empty is cleared, so an expense can become general.
    pub fn edit(&mut self, details: ExpenseDetails) -> Result<(), ExpensesError> {
        self.details = checked(details)?;
        Ok(())
    }

    pub fn id(&self) -> ExpenseId {
        self.id
    }

    pub fn property_id(&self) -> Option<PropertyId> {
        self.details.property_id
    }

    pub fn unit_id(&self) -> Option<UnitId> {
        self.details.unit_id
    }

    pub fn category(&self) -> ExpenseCategory {
        self.details.category
    }

    pub fn amount(&self) -> Money {
        self.details.amount
    }

    pub fn paid_on(&self) -> Date {
        self.details.paid_on
    }

    pub fn note(&self) -> Option<&str> {
        self.details.note.as_deref()
    }

    pub fn vendor_id(&self) -> Option<VendorId> {
        self.details.vendor_id
    }

    pub fn into_parts(self) -> ExpenseParts {
        ExpenseParts {
            id: self.id,
            details: self.details,
        }
    }
}

fn checked(details: ExpenseDetails) -> Result<ExpenseDetails, ExpensesError> {
    if !details.amount.is_positive() {
        return Err(ExpensesError::NonPositiveAmount);
    }
    let note = details
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    if note.is_some_and(|note| note.chars().count() > MAX_NOTE_CHARS) {
        return Err(ExpensesError::NoteTooLong);
    }
    let note = note.map(str::to_owned);
    Ok(ExpenseDetails { note, ..details })
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::shared::Currency;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn details(minor: i64, note: Option<&str>) -> ExpenseDetails {
        ExpenseDetails {
            property_id: None,
            unit_id: None,
            category: ExpenseCategory::Repair,
            amount: Money::new(minor, ils(), ils()).unwrap(),
            paid_on: date!(2026 - 03 - 10),
            note: note.map(str::to_owned),
            vendor_id: None,
        }
    }

    fn expense(details: ExpenseDetails) -> Result<Expense, ExpensesError> {
        Expense::new(ExpenseId::from_raw(1), details)
    }

    #[test]
    fn an_amount_must_be_above_zero() {
        assert_eq!(
            expense(details(0, None)),
            Err(ExpensesError::NonPositiveAmount)
        );
        assert_eq!(
            expense(details(-1, None)),
            Err(ExpensesError::NonPositiveAmount)
        );
        assert_eq!(expense(details(1, None)).unwrap().amount().minor(), 1);
    }

    #[test]
    fn a_note_holds_at_most_2000_characters_not_bytes() {
        let longest = "é".repeat(MAX_NOTE_CHARS);
        let kept = expense(details(100, Some(&longest))).unwrap();
        assert_eq!(kept.note().map(|n| n.chars().count()), Some(MAX_NOTE_CHARS));

        let too_long = "é".repeat(MAX_NOTE_CHARS + 1);
        assert_eq!(
            expense(details(100, Some(&too_long))),
            Err(ExpensesError::NoteTooLong)
        );
    }

    #[test]
    fn a_note_is_trimmed_before_it_is_measured_and_a_blank_note_is_none() {
        let padded = format!("{}   ", "a".repeat(MAX_NOTE_CHARS));
        assert!(expense(details(100, Some(&padded))).is_ok());
        assert_eq!(expense(details(100, Some("   "))).unwrap().note(), None);
        assert_eq!(
            expense(details(100, Some("  fix boiler  ")))
                .unwrap()
                .note(),
            Some("fix boiler")
        );
    }

    #[test]
    fn any_date_paid_is_accepted_including_a_future_one() {
        let future = ExpenseDetails {
            paid_on: date!(2099 - 12 - 31),
            ..details(100, None)
        };
        assert_eq!(expense(future).unwrap().paid_on(), date!(2099 - 12 - 31));
    }

    #[test]
    fn restore_applies_the_same_amount_and_note_rules() {
        let parts = |details| ExpenseParts {
            id: ExpenseId::from_raw(4),
            details,
        };
        assert_eq!(
            Expense::restore(parts(details(0, None))),
            Err(ExpensesError::NonPositiveAmount)
        );
        assert_eq!(
            Expense::restore(parts(details(5, Some(" n "))))
                .unwrap()
                .note(),
            Some("n")
        );
    }

    #[test]
    fn a_unit_without_a_property_is_left_to_the_use_cases() {
        let unit_only = ExpenseDetails {
            unit_id: Some(UnitId::from_raw(3)),
            ..details(100, None)
        };
        assert!(Expense::restore(ExpenseParts {
            id: ExpenseId::from_raw(2),
            details: unit_only,
        })
        .is_ok());
    }

    #[test]
    fn edit_can_turn_an_expense_into_a_general_one() {
        let mut on_property = expense(ExpenseDetails {
            property_id: Some(PropertyId::from_raw(1)),
            ..details(100, None)
        })
        .unwrap();
        on_property.edit(details(200, None)).unwrap();
        assert_eq!(on_property.property_id(), None);
        assert_eq!(on_property.amount().minor(), 200);
    }

    #[test]
    fn all_lists_the_nine_seeded_categories_once() {
        let mut sorted = ExpenseCategory::ALL.to_vec();
        sorted.dedup();
        assert_eq!(sorted.len(), 9);
    }
}
