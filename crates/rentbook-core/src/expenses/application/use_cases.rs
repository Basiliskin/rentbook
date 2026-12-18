use crate::application::AppError;
use crate::expenses::domain::{Expense, ExpenseDetails, ExpensesError};
use crate::properties::application::UnitLookup;
use crate::shared::ExpenseId;

use super::ports::ExpenseRepository;

pub fn record_expense(
    expenses: &mut dyn ExpenseRepository,
    units: &dyn UnitLookup,
    details: ExpenseDetails,
) -> Result<ExpenseId, AppError> {
    check_ownership(units, &details)?;
    let id = expenses.next_id()?;
    expenses.save(&Expense::new(id, details)?)?;
    Ok(id)
}

pub fn edit_expense(
    expenses: &mut dyn ExpenseRepository,
    units: &dyn UnitLookup,
    id: ExpenseId,
    details: ExpenseDetails,
) -> Result<(), AppError> {
    let mut expense = expenses.get(id)?.ok_or(AppError::ExpenseNotFound(id))?;
    check_ownership(units, &details)?;
    expense.edit(details)?;
    expenses.save(&expense)?;
    Ok(())
}

/// INV-E1: a unit needs a property, and must be on that property.
fn check_ownership(units: &dyn UnitLookup, details: &ExpenseDetails) -> Result<(), AppError> {
    let refusal = match (details.property_id, details.unit_id) {
        (None, None) => None,
        (None, Some(_)) => Some(ExpensesError::UnitWithoutProperty),
        (Some(property), None) => {
            (!units.property_exists(property)?).then_some(ExpensesError::UnknownProperty)
        }
        (Some(property), Some(unit)) => match units.unit_property(unit)? {
            None => Some(ExpensesError::UnknownUnit),
            Some(owner) if owner != property => Some(ExpensesError::UnitNotOnProperty),
            Some(_) => None,
        },
    };
    refusal.map_or(Ok(()), |refusal| Err(refusal.into()))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::macros::date;

    use super::*;
    use crate::application::broken_storage::{storage_fault, BrokenExpenses, BrokenUnitLookup};
    use crate::application::contract::KnownUnits;
    use crate::expenses::application::ExpenseRepositoryError;
    use crate::expenses::domain::ExpenseCategory;
    use crate::shared::{Currency, Money, PropertyId, UnitId};

    const NORTH: PropertyId = PropertyId::from_raw(1);
    const SOUTH: PropertyId = PropertyId::from_raw(2);
    const NORTH_FLAT: UnitId = UnitId::from_raw(10);
    const SOUTH_FLAT: UnitId = UnitId::from_raw(20);

    #[derive(Default)]
    struct Expenses(BTreeMap<ExpenseId, Expense>);

    impl ExpenseRepository for Expenses {
        fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError> {
            let highest = self.0.keys().last().map_or(0, ExpenseId::raw);
            Ok(ExpenseId::from_raw(highest + 1))
        }
        fn get(&self, id: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError> {
            Ok(self.0.get(&id).cloned())
        }
        fn save(&mut self, expense: &Expense) -> Result<(), ExpenseRepositoryError> {
            self.0.insert(expense.id(), expense.clone());
            Ok(())
        }
        fn remove(&mut self, id: ExpenseId) -> Result<(), ExpenseRepositoryError> {
            self.0.remove(&id);
            Ok(())
        }
        fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError> {
            Ok(self.0.values().cloned().collect())
        }
    }

    fn units() -> KnownUnits {
        KnownUnits::on_properties([(NORTH_FLAT, NORTH), (SOUTH_FLAT, SOUTH)])
    }

    fn on(property: Option<PropertyId>, unit: Option<UnitId>) -> ExpenseDetails {
        let ils = Currency::new("ILS").unwrap();
        ExpenseDetails {
            property_id: property,
            unit_id: unit,
            category: ExpenseCategory::Repair,
            amount: Money::new(45_000, ils, ils).unwrap(),
            paid_on: date!(2026 - 04 - 02),
            note: None,
        }
    }

    fn refused(error: ExpensesError) -> Result<ExpenseId, AppError> {
        Err(AppError::Expenses(error))
    }

    /// One stored expense on the north flat, for the edit cases.
    fn one_on_north() -> (Expenses, ExpenseId) {
        let mut expenses = Expenses::default();
        let id =
            record_expense(&mut expenses, &units(), on(Some(NORTH), Some(NORTH_FLAT))).unwrap();
        (expenses, id)
    }

    fn assert_edit_refused(details: ExpenseDetails, error: ExpensesError) {
        let (mut expenses, id) = one_on_north();
        let before = expenses.get(id).unwrap();
        assert_eq!(
            edit_expense(&mut expenses, &units(), id, details),
            Err(AppError::Expenses(error))
        );
        assert_eq!(expenses.get(id).unwrap(), before);
        assert_eq!(expenses.list().unwrap().len(), 1);
    }

    #[test]
    fn inv_e1_unit_without_property_is_refused() {
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(&mut expenses, &units(), on(None, Some(NORTH_FLAT))),
            refused(ExpensesError::UnitWithoutProperty)
        );
        assert!(expenses.list().unwrap().is_empty());

        assert_edit_refused(
            on(None, Some(NORTH_FLAT)),
            ExpensesError::UnitWithoutProperty,
        );
    }

    #[test]
    fn inv_e1_unit_on_another_property_is_refused() {
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(&mut expenses, &units(), on(Some(NORTH), Some(SOUTH_FLAT))),
            refused(ExpensesError::UnitNotOnProperty)
        );
        assert!(expenses.list().unwrap().is_empty());

        assert_edit_refused(
            on(Some(NORTH), Some(SOUTH_FLAT)),
            ExpensesError::UnitNotOnProperty,
        );
    }

    #[test]
    fn inv_e1_unknown_unit_or_property_is_refused() {
        let mut expenses = Expenses::default();
        let unknown_unit = on(Some(NORTH), Some(UnitId::from_raw(404)));
        let unknown_property = on(Some(PropertyId::from_raw(404)), None);
        assert_eq!(
            record_expense(&mut expenses, &units(), unknown_unit.clone()),
            refused(ExpensesError::UnknownUnit)
        );
        assert_eq!(
            record_expense(&mut expenses, &units(), unknown_property.clone()),
            refused(ExpensesError::UnknownProperty)
        );
        assert!(expenses.list().unwrap().is_empty());

        assert_edit_refused(unknown_unit, ExpensesError::UnknownUnit);
        assert_edit_refused(unknown_property, ExpensesError::UnknownProperty);
    }

    #[test]
    fn a_property_without_a_unit_and_a_unit_on_its_own_property_are_recorded() {
        let mut expenses = Expenses::default();
        let building = record_expense(&mut expenses, &units(), on(Some(SOUTH), None)).unwrap();
        let flat =
            record_expense(&mut expenses, &units(), on(Some(SOUTH), Some(SOUTH_FLAT))).unwrap();

        let building = expenses.get(building).unwrap().unwrap();
        assert_eq!(
            (building.property_id(), building.unit_id()),
            (Some(SOUTH), None)
        );
        let flat = expenses.get(flat).unwrap().unwrap();
        assert_eq!(flat.unit_id(), Some(SOUTH_FLAT));
    }

    #[test]
    fn a_general_expense_has_no_property_and_no_unit() {
        let mut expenses = Expenses::default();
        let general = ExpenseDetails {
            category: ExpenseCategory::Accountant,
            ..on(None, None)
        };
        let id = record_expense(&mut expenses, &units(), general).unwrap();

        let stored = expenses.get(id).unwrap().unwrap();
        assert_eq!((stored.property_id(), stored.unit_id()), (None, None));
    }

    #[test]
    fn edit_replaces_every_field_and_can_make_an_expense_general() {
        let (mut expenses, id) = one_on_north();
        let general = ExpenseDetails {
            category: ExpenseCategory::BankFees,
            note: Some(" fee ".into()),
            ..on(None, None)
        };
        edit_expense(&mut expenses, &units(), id, general).unwrap();

        let stored = expenses.get(id).unwrap().unwrap();
        assert_eq!((stored.property_id(), stored.unit_id()), (None, None));
        assert_eq!(stored.category(), ExpenseCategory::BankFees);
        assert_eq!(stored.note(), Some("fee"));
    }

    #[test]
    fn edit_can_move_an_expense_to_a_unit_of_another_property_with_that_property() {
        let (mut expenses, id) = one_on_north();
        edit_expense(
            &mut expenses,
            &units(),
            id,
            on(Some(SOUTH), Some(SOUTH_FLAT)),
        )
        .unwrap();
        assert_eq!(
            expenses.get(id).unwrap().unwrap().property_id(),
            Some(SOUTH)
        );
    }

    #[test]
    fn editing_an_expense_not_on_record_is_refused() {
        let mut expenses = Expenses::default();
        let missing = ExpenseId::from_raw(9);
        assert_eq!(
            edit_expense(&mut expenses, &units(), missing, on(None, None)),
            Err(AppError::ExpenseNotFound(missing))
        );
    }

    #[test]
    fn a_rule_break_in_the_aggregate_saves_nothing() {
        let mut expenses = Expenses::default();
        let ils = Currency::new("ILS").unwrap();
        let free = ExpenseDetails {
            amount: Money::new(0, ils, ils).unwrap(),
            ..on(None, None)
        };
        assert_eq!(
            record_expense(&mut expenses, &units(), free),
            refused(ExpensesError::NonPositiveAmount)
        );
        assert!(expenses.list().unwrap().is_empty());
    }

    #[test]
    fn storage_faults_surface_as_storage_errors() {
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(&mut expenses, &BrokenUnitLookup, on(Some(NORTH), None)),
            Err(storage_fault())
        );
        assert_eq!(
            record_expense(
                &mut expenses,
                &BrokenUnitLookup,
                on(Some(NORTH), Some(NORTH_FLAT))
            ),
            Err(storage_fault())
        );
        assert!(expenses.list().unwrap().is_empty());
        assert_eq!(
            record_expense(&mut BrokenExpenses, &units(), on(None, None)),
            Err(storage_fault())
        );
        assert_eq!(
            edit_expense(
                &mut BrokenExpenses,
                &units(),
                ExpenseId::from_raw(1),
                on(None, None)
            ),
            Err(storage_fault())
        );
    }
}
