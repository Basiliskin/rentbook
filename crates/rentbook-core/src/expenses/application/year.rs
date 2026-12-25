use std::cmp::Reverse;
use std::collections::BTreeSet;

use time::Date;

use crate::application::AppError;
use crate::expenses::domain::{Expense, ExpensesError};
use crate::shared::{Currency, Money, VendorId};

/// One calendar year of expenses by date paid, as the Expenses page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpenseYear {
    pub year: i32,
    /// The years that have expenses, plus today's year, newest first.
    pub years: Vec<i32>,
    /// That year's expenses, newest paid first; on the same day the later-recorded first.
    pub expenses: Vec<Expense>,
    pub total: Money,
}

/// Without a requested year, today's year is shown.
pub fn expenses_for_year(
    expenses: Vec<Expense>,
    requested_year: Option<i32>,
    today: Date,
    installation: Currency,
) -> Result<ExpenseYear, AppError> {
    let year = requested_year.unwrap_or(today.year());
    let years: BTreeSet<i32> = expenses
        .iter()
        .map(|expense| expense.paid_on().year())
        .chain([today.year()])
        .collect();
    let mut chosen: Vec<Expense> = expenses
        .into_iter()
        .filter(|expense| expense.paid_on().year() == year)
        .collect();
    chosen.sort_by_key(|expense| Reverse((expense.paid_on(), expense.id())));
    let total = chosen
        .iter()
        .try_fold(Money::zero(installation), |total, expense| {
            total.checked_add(expense.amount())
        })
        .map_err(ExpensesError::from)?;
    Ok(ExpenseYear {
        year,
        years: years.into_iter().rev().collect(),
        expenses: chosen,
        total,
    })
}

/// One vendor's expenses by date paid, with the same year rules as the Expenses page; a hidden
/// vendor keeps every expense and total it had.
pub fn vendor_expenses_for_year(
    expenses: Vec<Expense>,
    vendor: VendorId,
    requested_year: Option<i32>,
    today: Date,
    installation: Currency,
) -> Result<ExpenseYear, AppError> {
    let named: Vec<Expense> = expenses
        .into_iter()
        .filter(|expense| expense.vendor_id() == Some(vendor))
        .collect();
    expenses_for_year(named, requested_year, today, installation)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::expenses::domain::{seeded_category_id, ExpenseDetails, SeededCategoryKey};
    use crate::shared::{ExpenseId, MoneyError, PropertyId};

    const TODAY: Date = date!(2026 - 06 - 01);

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn paid(id: u64, on: Date, minor: i64) -> Expense {
        let details = ExpenseDetails {
            property_id: None,
            unit_id: None,
            category: seeded_category_id(SeededCategoryKey::Repair),
            amount: Money::new(minor, ils(), ils()).unwrap(),
            paid_on: on,
            note: None,
            vendor_id: None,
        };
        Expense::new(ExpenseId::from_raw(id), details).unwrap()
    }

    fn ids(year: &ExpenseYear) -> Vec<u64> {
        year.expenses
            .iter()
            .map(|expense| expense.id().raw())
            .collect()
    }

    #[test]
    fn without_a_requested_year_today_s_year_is_shown() {
        let shown = expenses_for_year(
            vec![paid(1, date!(2026 - 02 - 01), 100)],
            None,
            TODAY,
            ils(),
        )
        .unwrap();
        assert_eq!(shown.year, 2026);
        assert_eq!(ids(&shown), vec![1]);
    }

    #[test]
    fn the_year_list_holds_years_with_expenses_and_today_s_year_newest_first() {
        let expenses = vec![
            paid(1, date!(2024 - 05 - 01), 100),
            paid(2, date!(2024 - 09 - 01), 100),
        ];
        let shown = expenses_for_year(expenses, Some(2025), TODAY, ils()).unwrap();
        assert_eq!(shown.years, vec![2026, 2024]);
        assert_eq!(shown.year, 2025);
        assert!(shown.expenses.is_empty());
        assert_eq!(shown.total, Money::zero(ils()));
    }

    #[test]
    fn a_landlord_with_no_expenses_still_gets_today_s_year() {
        let shown = expenses_for_year(vec![], None, TODAY, ils()).unwrap();
        assert_eq!(shown.years, vec![2026]);
        assert_eq!(shown.total, Money::zero(ils()));
    }

    #[test]
    fn rows_are_newest_paid_first_and_the_later_recorded_first_on_the_same_day() {
        let expenses = vec![
            paid(1, date!(2026 - 01 - 05), 100),
            paid(2, date!(2026 - 03 - 07), 100),
            paid(3, date!(2026 - 01 - 05), 100),
        ];
        let shown = expenses_for_year(expenses, None, TODAY, ils()).unwrap();
        assert_eq!(ids(&shown), vec![2, 3, 1]);
    }

    #[test]
    fn the_total_counts_only_the_chosen_year_and_includes_general_expenses() {
        let on_property = Expense::new(
            ExpenseId::from_raw(4),
            ExpenseDetails {
                property_id: Some(PropertyId::from_raw(1)),
                ..paid(4, date!(2026 - 04 - 01), 250).into_parts().details
            },
        )
        .unwrap();
        let expenses = vec![
            paid(1, date!(2025 - 12 - 31), 1_000),
            paid(2, date!(2026 - 01 - 01), 300),
            on_property,
        ];
        let shown = expenses_for_year(expenses, None, TODAY, ils()).unwrap();
        assert_eq!(shown.total.minor(), 550);
        assert!(shown.expenses.iter().any(|e| e.property_id().is_none()));
    }

    fn paid_to(id: u64, vendor: Option<u64>, on: Date, minor: i64) -> Expense {
        let details = ExpenseDetails {
            vendor_id: vendor.map(VendorId::from_raw),
            ..paid(id, on, minor).into_parts().details
        };
        Expense::new(ExpenseId::from_raw(id), details).unwrap()
    }

    const PLUMBING: VendorId = VendorId::from_raw(1);

    #[test]
    fn a_vendor_s_years_are_today_s_plus_every_year_it_was_paid_newest_first() {
        let expenses = vec![
            paid_to(1, Some(1), date!(2023 - 05 - 01), 100),
            paid_to(2, Some(1), date!(2024 - 09 - 01), 200),
            paid_to(3, Some(2), date!(2021 - 01 - 01), 300),
        ];
        let shown = vendor_expenses_for_year(expenses, PLUMBING, None, TODAY, ils()).unwrap();
        assert_eq!(shown.years, vec![2026, 2024, 2023]);
        assert_eq!(shown.year, 2026);
        assert!(shown.expenses.is_empty());
        assert_eq!(shown.total, Money::zero(ils()));
    }

    #[test]
    fn a_vendor_s_total_counts_only_its_own_expenses_paid_that_year() {
        let expenses = vec![
            paid_to(1, Some(1), date!(2024 - 02 - 01), 100),
            paid_to(2, Some(1), date!(2024 - 11 - 30), 250),
            paid_to(3, Some(2), date!(2024 - 03 - 01), 9_000),
            paid_to(4, None, date!(2024 - 04 - 01), 7_000),
            paid_to(5, Some(1), date!(2025 - 01 - 01), 5_000),
        ];
        let shown = vendor_expenses_for_year(expenses, PLUMBING, Some(2024), TODAY, ils()).unwrap();
        assert_eq!(ids(&shown), vec![2, 1]);
        assert_eq!(shown.total.minor(), 350);
    }

    #[test]
    fn an_expense_with_no_vendor_counts_toward_no_vendor() {
        let expenses = vec![paid_to(1, None, date!(2026 - 02 - 01), 100)];
        for vendor in [1, 2] {
            let shown = vendor_expenses_for_year(
                expenses.clone(),
                VendorId::from_raw(vendor),
                None,
                TODAY,
                ils(),
            )
            .unwrap();
            assert!(shown.expenses.is_empty());
            assert_eq!(shown.years, vec![2026]);
        }
    }

    #[test]
    fn a_total_too_large_to_hold_is_an_error_not_a_wrapped_sum() {
        let expenses = vec![
            paid(1, date!(2026 - 01 - 01), i64::MAX),
            paid(2, date!(2026 - 01 - 02), 1),
        ];
        assert_eq!(
            expenses_for_year(expenses, None, TODAY, ils()),
            Err(AppError::Expenses(ExpensesError::Money(
                MoneyError::Overflow
            )))
        );
    }
}
