use crate::application::AppError;
use crate::expenses::domain::{Expense, ExpenseDetails, ExpensesError};
use crate::properties::application::UnitLookup;
use crate::shared::{ExpenseId, VendorId};

use super::ports::{ExpenseCategoryRepository, ExpenseRepository, VendorRepository};

pub fn record_expense(
    expenses: &mut dyn ExpenseRepository,
    categories: &dyn ExpenseCategoryRepository,
    vendors: &dyn VendorRepository,
    units: &dyn UnitLookup,
    details: ExpenseDetails,
) -> Result<ExpenseId, AppError> {
    check_category(categories, &details)?;
    check_ownership(units, &details)?;
    check_vendor(vendors, details.vendor_id, None)?;
    let id = expenses.next_id()?;
    expenses.save(&Expense::new(id, details)?)?;
    Ok(id)
}

pub fn edit_expense(
    expenses: &mut dyn ExpenseRepository,
    categories: &dyn ExpenseCategoryRepository,
    vendors: &dyn VendorRepository,
    units: &dyn UnitLookup,
    id: ExpenseId,
    details: ExpenseDetails,
) -> Result<(), AppError> {
    let mut expense = expenses.get(id)?.ok_or(AppError::ExpenseNotFound(id))?;
    check_category(categories, &details)?;
    check_ownership(units, &details)?;
    check_vendor(vendors, details.vendor_id, expense.vendor_id())?;
    expense.edit(details)?;
    expenses.save(&expense)?;
    Ok(())
}

fn check_category(
    categories: &dyn ExpenseCategoryRepository,
    details: &ExpenseDetails,
) -> Result<(), AppError> {
    match categories.get(details.category)? {
        Some(_) => Ok(()),
        None => Err(ExpensesError::UnknownCategory.into()),
    }
}

/// INV-E4: a hidden vendor cannot be newly picked, but the one an expense already names may stay.
fn check_vendor(
    vendors: &dyn VendorRepository,
    requested: Option<VendorId>,
    current: Option<VendorId>,
) -> Result<(), AppError> {
    let Some(id) = requested else {
        return Ok(());
    };
    let vendor = vendors.get(id)?.ok_or(ExpensesError::UnknownVendor)?;
    if vendor.is_hidden() && current != Some(id) {
        return Err(ExpensesError::VendorHidden.into());
    }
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
    use crate::expenses::application::{
        add_vendor, set_vendor_hidden, ExpenseCategoryRepositoryError, ExpenseRepositoryError,
        VendorRepositoryError,
    };
    use crate::expenses::domain::{
        seeded_category_id, seeded_expense_categories, CategoryName, ExpenseCategory,
        SeededCategoryKey, Vendor, VendorDetails,
    };
    use crate::shared::{Currency, ExpenseCategoryId, Money, PropertyId, UnitId};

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
        fn names_vendor(&self, vendor: VendorId) -> Result<bool, ExpenseRepositoryError> {
            Ok(self.0.values().any(|e| e.vendor_id() == Some(vendor)))
        }
        fn names_category(
            &self,
            category: ExpenseCategoryId,
        ) -> Result<bool, ExpenseRepositoryError> {
            Ok(self.0.values().any(|e| e.category() == category))
        }
    }

    #[derive(Default)]
    struct Vendors(BTreeMap<VendorId, Vendor>);

    impl VendorRepository for Vendors {
        fn next_id(&self) -> Result<VendorId, VendorRepositoryError> {
            let highest = self.0.keys().last().map_or(0, VendorId::raw);
            Ok(VendorId::from_raw(highest + 1))
        }
        fn get(&self, id: VendorId) -> Result<Option<Vendor>, VendorRepositoryError> {
            Ok(self.0.get(&id).cloned())
        }
        fn save(&mut self, vendor: &Vendor) -> Result<(), VendorRepositoryError> {
            self.0.insert(vendor.id(), vendor.clone());
            Ok(())
        }
        fn remove(&mut self, id: VendorId) -> Result<(), VendorRepositoryError> {
            self.0.remove(&id);
            Ok(())
        }
        fn list(&self) -> Result<Vec<Vendor>, VendorRepositoryError> {
            Ok(self.0.values().cloned().collect())
        }
    }

    struct Categories(Vec<ExpenseCategory>);

    impl Default for Categories {
        fn default() -> Self {
            Self(seeded_expense_categories())
        }
    }

    impl ExpenseCategoryRepository for Categories {
        fn list(&self) -> Result<Vec<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Ok(self.0.clone())
        }
        fn get(
            &self,
            id: ExpenseCategoryId,
        ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Ok(self.0.iter().find(|c| c.id() == id).cloned())
        }
        fn find_by_key(
            &self,
            key: SeededCategoryKey,
        ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Ok(self.0.iter().find(|c| c.seed_key() == Some(key)).cloned())
        }
        fn insert(
            &mut self,
            _: &CategoryName,
        ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError> {
            unreachable!("recording an expense adds no category")
        }
        fn rename(
            &mut self,
            _: ExpenseCategoryId,
            _: &CategoryName,
        ) -> Result<(), ExpenseCategoryRepositoryError> {
            unreachable!("recording an expense renames no category")
        }
        fn delete(&mut self, _: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError> {
            unreachable!("recording an expense deletes no category")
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
            category: seeded_category_id(SeededCategoryKey::Repair),
            amount: Money::new(45_000, ils, ils).unwrap(),
            paid_on: date!(2026 - 04 - 02),
            note: None,
            vendor_id: None,
        }
    }

    fn refused(error: ExpensesError) -> Result<ExpenseId, AppError> {
        Err(AppError::Expenses(error))
    }

    /// One stored expense on the north flat, for the edit cases.
    fn one_on_north() -> (Expenses, ExpenseId) {
        let mut expenses = Expenses::default();
        let id = record_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
            &units(),
            on(Some(NORTH), Some(NORTH_FLAT)),
        )
        .unwrap();
        (expenses, id)
    }

    fn assert_edit_refused(details: ExpenseDetails, error: ExpensesError) {
        let (mut expenses, id) = one_on_north();
        let before = expenses.get(id).unwrap();
        assert_eq!(
            edit_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                id,
                details
            ),
            Err(AppError::Expenses(error))
        );
        assert_eq!(expenses.get(id).unwrap(), before);
        assert_eq!(expenses.list().unwrap().len(), 1);
    }

    fn vendor(name: &str) -> VendorDetails {
        VendorDetails {
            name: name.into(),
            ..VendorDetails::default()
        }
    }

    /// A visible and a hidden vendor.
    fn plumbing_and_hidden_roofing() -> (Vendors, VendorId, VendorId) {
        let mut vendors = Vendors::default();
        let plumbing = add_vendor(&mut vendors, vendor("Invented Plumbing")).unwrap();
        let roofing = add_vendor(&mut vendors, vendor("Invented Roofing")).unwrap();
        set_vendor_hidden(&mut vendors, roofing, true).unwrap();
        (vendors, plumbing, roofing)
    }

    fn by(vendor: Option<VendorId>) -> ExpenseDetails {
        ExpenseDetails {
            vendor_id: vendor,
            ..on(None, None)
        }
    }

    #[test]
    fn inv_e4_a_hidden_or_unknown_vendor_is_refused_on_record_and_nothing_saved() {
        let (vendors, _, roofing) = plumbing_and_hidden_roofing();
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &vendors,
                &units(),
                by(Some(roofing))
            ),
            refused(ExpensesError::VendorHidden)
        );
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &vendors,
                &units(),
                by(Some(VendorId::from_raw(404)))
            ),
            refused(ExpensesError::UnknownVendor)
        );
        assert!(expenses.list().unwrap().is_empty());
    }

    #[test]
    fn inv_e4_an_unhidden_vendor_can_be_picked_again() {
        let (mut vendors, _, roofing) = plumbing_and_hidden_roofing();
        let mut expenses = Expenses::default();
        set_vendor_hidden(&mut vendors, roofing, false).unwrap();

        let id = record_expense(
            &mut expenses,
            &Categories::default(),
            &vendors,
            &units(),
            by(Some(roofing)),
        )
        .unwrap();
        assert_eq!(
            expenses.get(id).unwrap().unwrap().vendor_id(),
            Some(roofing)
        );
    }

    #[test]
    fn inv_e4_an_edit_keeps_the_hidden_vendor_already_named_or_clears_it() {
        let (mut vendors, _, roofing) = plumbing_and_hidden_roofing();
        set_vendor_hidden(&mut vendors, roofing, false).unwrap();
        let mut expenses = Expenses::default();
        let id = record_expense(
            &mut expenses,
            &Categories::default(),
            &vendors,
            &units(),
            by(Some(roofing)),
        )
        .unwrap();
        set_vendor_hidden(&mut vendors, roofing, true).unwrap();

        let kept = ExpenseDetails {
            note: Some("new note".into()),
            ..by(Some(roofing))
        };
        edit_expense(
            &mut expenses,
            &Categories::default(),
            &vendors,
            &units(),
            id,
            kept,
        )
        .unwrap();
        let stored = expenses.get(id).unwrap().unwrap();
        assert_eq!(
            (stored.vendor_id(), stored.note()),
            (Some(roofing), Some("new note"))
        );

        edit_expense(
            &mut expenses,
            &Categories::default(),
            &vendors,
            &units(),
            id,
            by(None),
        )
        .unwrap();
        assert_eq!(expenses.get(id).unwrap().unwrap().vendor_id(), None);
    }

    #[test]
    fn inv_e4_an_edit_cannot_switch_to_a_hidden_vendor() {
        let (mut vendors, plumbing, roofing) = plumbing_and_hidden_roofing();
        let mut expenses = Expenses::default();
        let id = record_expense(
            &mut expenses,
            &Categories::default(),
            &vendors,
            &units(),
            by(Some(plumbing)),
        )
        .unwrap();
        let before = expenses.get(id).unwrap();

        assert_eq!(
            edit_expense(
                &mut expenses,
                &Categories::default(),
                &vendors,
                &units(),
                id,
                by(Some(roofing))
            ),
            Err(AppError::Expenses(ExpensesError::VendorHidden))
        );
        set_vendor_hidden(&mut vendors, plumbing, true).unwrap();
        assert_eq!(
            edit_expense(
                &mut expenses,
                &Categories::default(),
                &vendors,
                &units(),
                id,
                by(Some(VendorId::from_raw(404)))
            ),
            Err(AppError::Expenses(ExpensesError::UnknownVendor))
        );
        assert_eq!(expenses.get(id).unwrap(), before);
    }

    #[test]
    fn a_category_not_on_record_is_refused_on_record_and_nothing_saved() {
        let mut expenses = Expenses::default();
        let unknown = ExpenseDetails {
            category: ExpenseCategoryId::from_raw(999),
            ..on(None, None)
        };
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                unknown
            ),
            refused(ExpensesError::UnknownCategory)
        );
        assert!(expenses.list().unwrap().is_empty());
    }

    #[test]
    fn an_edit_to_a_category_not_on_record_keeps_the_old_category() {
        let unknown = ExpenseDetails {
            category: ExpenseCategoryId::from_raw(999),
            ..on(Some(NORTH), Some(NORTH_FLAT))
        };
        assert_edit_refused(unknown, ExpensesError::UnknownCategory);
    }

    #[test]
    fn inv_e1_unit_without_property_is_refused() {
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                on(None, Some(NORTH_FLAT))
            ),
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
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                on(Some(NORTH), Some(SOUTH_FLAT))
            ),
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
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                unknown_unit.clone()
            ),
            refused(ExpensesError::UnknownUnit)
        );
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                unknown_property.clone()
            ),
            refused(ExpensesError::UnknownProperty)
        );
        assert!(expenses.list().unwrap().is_empty());

        assert_edit_refused(unknown_unit, ExpensesError::UnknownUnit);
        assert_edit_refused(unknown_property, ExpensesError::UnknownProperty);
    }

    #[test]
    fn a_property_without_a_unit_and_a_unit_on_its_own_property_are_recorded() {
        let mut expenses = Expenses::default();
        let building = record_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
            &units(),
            on(Some(SOUTH), None),
        )
        .unwrap();
        let flat = record_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
            &units(),
            on(Some(SOUTH), Some(SOUTH_FLAT)),
        )
        .unwrap();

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
            category: seeded_category_id(SeededCategoryKey::Accountant),
            ..on(None, None)
        };
        let id = record_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
            &units(),
            general,
        )
        .unwrap();

        let stored = expenses.get(id).unwrap().unwrap();
        assert_eq!((stored.property_id(), stored.unit_id()), (None, None));
    }

    #[test]
    fn edit_replaces_every_field_and_can_make_an_expense_general() {
        let (mut expenses, id) = one_on_north();
        let general = ExpenseDetails {
            category: seeded_category_id(SeededCategoryKey::BankFees),
            note: Some(" fee ".into()),
            ..on(None, None)
        };
        edit_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
            &units(),
            id,
            general,
        )
        .unwrap();

        let stored = expenses.get(id).unwrap().unwrap();
        assert_eq!((stored.property_id(), stored.unit_id()), (None, None));
        assert_eq!(
            stored.category(),
            seeded_category_id(SeededCategoryKey::BankFees)
        );
        assert_eq!(stored.note(), Some("fee"));
    }

    #[test]
    fn edit_can_move_an_expense_to_a_unit_of_another_property_with_that_property() {
        let (mut expenses, id) = one_on_north();
        edit_expense(
            &mut expenses,
            &Categories::default(),
            &Vendors::default(),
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
            edit_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                missing,
                on(None, None)
            ),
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
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                free
            ),
            refused(ExpensesError::NonPositiveAmount)
        );
        assert!(expenses.list().unwrap().is_empty());
    }

    #[test]
    fn storage_faults_surface_as_storage_errors() {
        let mut expenses = Expenses::default();
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &BrokenUnitLookup,
                on(Some(NORTH), None)
            ),
            Err(storage_fault())
        );
        assert_eq!(
            record_expense(
                &mut expenses,
                &Categories::default(),
                &Vendors::default(),
                &BrokenUnitLookup,
                on(Some(NORTH), Some(NORTH_FLAT))
            ),
            Err(storage_fault())
        );
        assert!(expenses.list().unwrap().is_empty());
        assert_eq!(
            record_expense(
                &mut BrokenExpenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                on(None, None)
            ),
            Err(storage_fault())
        );
        assert_eq!(
            edit_expense(
                &mut BrokenExpenses,
                &Categories::default(),
                &Vendors::default(),
                &units(),
                ExpenseId::from_raw(1),
                on(None, None)
            ),
            Err(storage_fault())
        );
    }
}
