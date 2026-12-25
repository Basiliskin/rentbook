use crate::application::AppError;
use crate::expenses::domain::{CategoryName, ExpensesError};
use crate::shared::ExpenseCategoryId;

use super::ports::{ExpenseCategoryRepository, ExpenseRepository};

pub fn add_category(
    categories: &mut dyn ExpenseCategoryRepository,
    name: &str,
) -> Result<ExpenseCategoryId, AppError> {
    let name = CategoryName::new(name)?;
    check_name_free(categories, None, &name)?;
    Ok(categories.insert(&name)?)
}

/// A built-in category keeps its seed key, so a report still finds it under its new name.
pub fn rename_category(
    categories: &mut dyn ExpenseCategoryRepository,
    id: ExpenseCategoryId,
    name: &str,
) -> Result<(), AppError> {
    let name = CategoryName::new(name)?;
    if categories.get(id)?.is_none() {
        return Err(ExpensesError::UnknownCategory.into());
    }
    check_name_free(categories, Some(id), &name)?;
    Ok(categories.rename(id, &name)?)
}

/// INV-E5: a built-in category is never deleted, whatever it is now called, and neither is one
/// any Expense names. The check reads the caller's run, so it holds against an Expense recorded
/// earlier in it.
pub fn delete_category(
    categories: &mut dyn ExpenseCategoryRepository,
    expenses: &dyn ExpenseRepository,
    id: ExpenseCategoryId,
) -> Result<(), AppError> {
    let Some(category) = categories.get(id)? else {
        return Err(ExpensesError::UnknownCategory.into());
    };
    if category.seed_key().is_some() {
        return Err(ExpensesError::BuiltInCategory.into());
    }
    if expenses.names_category(id)? {
        return Err(ExpensesError::CategoryInUse.into());
    }
    Ok(categories.delete(id)?)
}

/// INV-E6, skipping the category being renamed so a change of case alone is allowed.
fn check_name_free(
    categories: &dyn ExpenseCategoryRepository,
    renamed: Option<ExpenseCategoryId>,
    name: &CategoryName,
) -> Result<(), AppError> {
    let taken = categories
        .list()?
        .iter()
        .any(|other| Some(other.id()) != renamed && other.has_name(name));
    if taken {
        return Err(ExpensesError::DuplicateCategoryName.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expenses::application::{ExpenseCategoryRepositoryError, ExpenseRepositoryError};
    use crate::expenses::domain::{
        seeded_category_id, seeded_expense_categories, Expense, ExpenseCategory,
        ExpenseCategoryParts, SeededCategoryKey, MAX_CATEGORY_NAME_CHARS,
    };
    use crate::shared::{ExpenseId, VendorId};

    struct Categories(Vec<ExpenseCategory>);

    impl Default for Categories {
        fn default() -> Self {
            Self(seeded_expense_categories())
        }
    }

    impl Categories {
        fn name_of(&self, id: ExpenseCategoryId) -> &str {
            self.0.iter().find(|c| c.id() == id).unwrap().name()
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
            name: &CategoryName,
        ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError> {
            let id = ExpenseCategoryId::from_raw(self.0.len() as u64 + 1);
            self.0.push(ExpenseCategory::restore(ExpenseCategoryParts {
                id,
                name: name.as_str().to_owned(),
                seed_key: None,
            }));
            Ok(id)
        }
        fn rename(
            &mut self,
            id: ExpenseCategoryId,
            name: &CategoryName,
        ) -> Result<(), ExpenseCategoryRepositoryError> {
            for category in &mut self.0 {
                if category.id() == id {
                    *category = ExpenseCategory::restore(ExpenseCategoryParts {
                        id,
                        name: name.as_str().to_owned(),
                        seed_key: category.seed_key(),
                    });
                }
            }
            Ok(())
        }
        fn delete(&mut self, id: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError> {
            self.0.retain(|category| category.id() != id);
            Ok(())
        }
    }

    /// Stands in for the expenses on record by the categories they name.
    #[derive(Default)]
    struct Naming(Vec<ExpenseCategoryId>);

    impl ExpenseRepository for Naming {
        fn next_id(&self) -> Result<ExpenseId, ExpenseRepositoryError> {
            unreachable!("deleting a category records no expense")
        }
        fn get(&self, _: ExpenseId) -> Result<Option<Expense>, ExpenseRepositoryError> {
            unreachable!("deleting a category reads no single expense")
        }
        fn save(&mut self, _: &Expense) -> Result<(), ExpenseRepositoryError> {
            unreachable!("deleting a category saves no expense")
        }
        fn remove(&mut self, _: ExpenseId) -> Result<(), ExpenseRepositoryError> {
            unreachable!("deleting a category removes no expense")
        }
        fn list(&self) -> Result<Vec<Expense>, ExpenseRepositoryError> {
            unreachable!("deleting a category asks only whether one is named")
        }
        fn names_vendor(&self, _: VendorId) -> Result<bool, ExpenseRepositoryError> {
            unreachable!("deleting a category asks about no vendor")
        }
        fn names_category(
            &self,
            category: ExpenseCategoryId,
        ) -> Result<bool, ExpenseRepositoryError> {
            Ok(self.0.contains(&category))
        }
    }

    struct BrokenCategories;

    impl ExpenseCategoryRepository for BrokenCategories {
        fn list(&self) -> Result<Vec<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
        fn get(
            &self,
            _: ExpenseCategoryId,
        ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
        fn find_by_key(
            &self,
            _: SeededCategoryKey,
        ) -> Result<Option<ExpenseCategory>, ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
        fn insert(
            &mut self,
            _: &CategoryName,
        ) -> Result<ExpenseCategoryId, ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
        fn rename(
            &mut self,
            _: ExpenseCategoryId,
            _: &CategoryName,
        ) -> Result<(), ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
        fn delete(&mut self, _: ExpenseCategoryId) -> Result<(), ExpenseCategoryRepositoryError> {
            Err(ExpenseCategoryRepositoryError::Storage("locked".into()))
        }
    }

    fn refused<T>(error: ExpensesError) -> Result<T, AppError> {
        Err(AppError::Expenses(error))
    }

    fn mortgage() -> ExpenseCategoryId {
        seeded_category_id(SeededCategoryKey::MortgageInterest)
    }

    #[test]
    fn inv_e6_category_names_unique_ignoring_case() {
        let mut categories = Categories::default();

        assert_eq!(
            add_category(&mut categories, "  repair "),
            refused(ExpensesError::DuplicateCategoryName)
        );
        let gardening = add_category(&mut categories, "Gardening").unwrap();
        assert_eq!(
            rename_category(&mut categories, gardening, "MORTGAGE INTEREST"),
            refused(ExpensesError::DuplicateCategoryName)
        );
        assert_eq!(
            add_category(&mut categories, "gardening"),
            refused(ExpensesError::DuplicateCategoryName)
        );
        assert_eq!(
            rename_category(&mut categories, mortgage(), " Gardening"),
            refused(ExpensesError::DuplicateCategoryName)
        );
        assert_eq!(categories.0.len(), 10);
        assert_eq!(categories.name_of(gardening), "Gardening");
        assert_eq!(categories.name_of(mortgage()), "Mortgage interest");
    }

    #[test]
    fn inv_e6_non_ascii_names_are_compared_ignoring_case() {
        let mut categories = Categories::default();
        add_category(&mut categories, "ÖLTANK").unwrap();

        assert_eq!(
            add_category(&mut categories, "öltank"),
            refused(ExpensesError::DuplicateCategoryName)
        );
    }

    #[test]
    fn renaming_a_category_to_its_own_name_in_other_case_is_allowed() {
        let mut categories = Categories::default();
        let other = seeded_category_id(SeededCategoryKey::Other);

        rename_category(&mut categories, other, "other").unwrap();

        assert_eq!(categories.name_of(other), "other");
        assert_eq!(categories.0.len(), 9);
    }

    #[test]
    fn a_name_is_trimmed_and_limited_to_255_characters() {
        let mut categories = Categories::default();

        let longest = "ש".repeat(MAX_CATEGORY_NAME_CHARS);
        let id = add_category(&mut categories, &longest).unwrap();
        assert_eq!(categories.name_of(id), longest);
        assert_eq!(
            add_category(&mut categories, &"a".repeat(MAX_CATEGORY_NAME_CHARS + 1)),
            refused(ExpensesError::CategoryNameTooLong)
        );
        assert_eq!(
            add_category(&mut categories, "   "),
            refused(ExpensesError::EmptyCategoryName)
        );
        assert_eq!(
            rename_category(&mut categories, id, " "),
            refused(ExpensesError::EmptyCategoryName)
        );
        let trimmed = add_category(&mut categories, "  Gardening  ").unwrap();
        assert_eq!(categories.name_of(trimmed), "Gardening");
    }

    #[test]
    fn a_rename_keeps_the_seed_key() {
        let mut categories = Categories::default();

        rename_category(&mut categories, mortgage(), "Loan interest").unwrap();

        let found = categories
            .find_by_key(SeededCategoryKey::MortgageInterest)
            .unwrap()
            .expect("still found by its key");
        assert_eq!(found.id(), mortgage());
        assert_eq!(found.name(), "Loan interest");
    }

    #[test]
    fn an_added_category_has_no_seed_key() {
        let mut categories = Categories::default();

        let id = add_category(&mut categories, "Gardening").unwrap();

        assert_eq!(categories.get(id).unwrap().unwrap().seed_key(), None);
    }

    #[test]
    fn renaming_a_category_not_on_record_is_refused() {
        let mut categories = Categories::default();

        assert_eq!(
            rename_category(
                &mut categories,
                ExpenseCategoryId::from_raw(41),
                "Gardening"
            ),
            refused(ExpensesError::UnknownCategory)
        );
    }

    #[test]
    fn inv_e5_category_in_use_is_not_deleted() {
        let mut categories = Categories::default();
        let gardening = add_category(&mut categories, "Gardening").unwrap();

        assert_eq!(
            delete_category(&mut categories, &Naming(vec![gardening]), gardening),
            refused(ExpensesError::CategoryInUse)
        );
        assert_eq!(categories.name_of(gardening), "Gardening");
        assert_eq!(categories.0.len(), 10);
    }

    #[test]
    fn inv_e5_built_in_category_is_not_deleted() {
        let mut categories = Categories::default();

        for built_in in seeded_expense_categories() {
            assert_eq!(
                delete_category(&mut categories, &Naming::default(), built_in.id()),
                refused(ExpensesError::BuiltInCategory),
                "{}",
                built_in.name()
            );
        }
        assert_eq!(categories.0, seeded_expense_categories());
    }

    #[test]
    fn inv_e5_a_renamed_built_in_category_is_still_not_deleted() {
        let mut categories = Categories::default();
        let insurance = seeded_category_id(SeededCategoryKey::Insurance);
        rename_category(&mut categories, insurance, "Gardening").unwrap();

        assert_eq!(
            delete_category(&mut categories, &Naming::default(), insurance),
            refused(ExpensesError::BuiltInCategory)
        );
        assert_eq!(categories.name_of(insurance), "Gardening");
    }

    #[test]
    fn an_unused_added_category_is_deleted() {
        let mut categories = Categories::default();
        let gardening = add_category(&mut categories, "Gardening").unwrap();
        let other = seeded_category_id(SeededCategoryKey::Other);

        delete_category(&mut categories, &Naming(vec![other]), gardening).unwrap();

        assert_eq!(categories.get(gardening).unwrap(), None);
        assert_eq!(categories.0, seeded_expense_categories());
    }

    #[test]
    fn deleting_a_category_not_on_record_is_refused() {
        let mut categories = Categories::default();

        assert_eq!(
            delete_category(
                &mut categories,
                &Naming::default(),
                ExpenseCategoryId::from_raw(41)
            ),
            refused(ExpensesError::UnknownCategory)
        );
    }

    #[test]
    fn a_storage_fault_surfaces_as_a_storage_error() {
        let broken: &mut dyn ExpenseCategoryRepository = &mut BrokenCategories;

        assert_eq!(
            add_category(broken, "Gardening"),
            Err(AppError::Storage("locked".into()))
        );
        assert_eq!(
            rename_category(broken, mortgage(), "Loan interest"),
            Err(AppError::Storage("locked".into()))
        );
        assert_eq!(
            delete_category(broken, &Naming::default(), mortgage()),
            Err(AppError::Storage("locked".into()))
        );
    }
}
