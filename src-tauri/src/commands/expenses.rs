use std::collections::BTreeMap;
use std::sync::Arc;

use rentbook_core::application::{self as app, address_label, AppError};
use rentbook_core::expenses::application::{self as use_cases, ExpenseYear};
use rentbook_core::expenses::domain::{Expense, ExpenseCategory, ExpenseDetails, Vendor};
use rentbook_core::properties::application::RepositoryUnitLookup;
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{
    Currency, ExpenseCategoryId, ExpenseId, Money, PropertyId, UnitId, VendorId,
};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use time::Date;

use super::join_failed;
use super::leases::{installation_money, iso_date, parse_date};
use crate::error::CommandError;
use crate::session::Session;

/// `built_in` marks the nine seeded categories, which keep their seed key across renames.
/// `in_use` is true while any Expense, of any year, names the category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseCategoryRowDto {
    pub id: u64,
    pub name: String,
    pub built_in: bool,
    pub in_use: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpensesYearDto {
    pub year: i32,
    pub years: Vec<i32>,
    pub expenses: Vec<ExpenseRowDto>,
    pub total_minor: i64,
    pub currency: String,
}

/// Labels are absent for a General Expense, and the unit label also for a whole-property one.
/// The vendor fields are all absent when the Expense names no Vendor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseRowDto {
    pub id: u64,
    pub category_id: u64,
    pub category: String,
    pub property_id: Option<u64>,
    pub unit_id: Option<u64>,
    pub property_label: Option<String>,
    pub unit_label: Option<String>,
    pub amount_minor: i64,
    pub paid_on: String,
    pub note: Option<String>,
    pub vendor_id: Option<u64>,
    pub vendor_name: Option<String>,
    pub vendor_hidden: Option<bool>,
}

#[tauri::command]
pub async fn list_expenses(
    session: State<'_, Arc<Session>>,
    year: Option<i32>,
) -> Result<ExpensesYearDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_expenses_in(&session, year))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn list_expense_categories(
    session: State<'_, Arc<Session>>,
) -> Result<Vec<ExpenseCategoryRowDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_expense_categories_in(&session))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_expense_category(
    session: State<'_, Arc<Session>>,
    name: String,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || add_expense_category_in(&session, &name))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn rename_expense_category(
    session: State<'_, Arc<Session>>,
    category_id: u64,
    name: String,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || rename_expense_category_in(&session, category_id, &name))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn delete_expense_category(
    session: State<'_, Arc<Session>>,
    category_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || delete_expense_category_in(&session, category_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_expense(
    session: State<'_, Arc<Session>>,
    details: ExpenseInput,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || record_expense_in(&session, details))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_expense(
    session: State<'_, Arc<Session>>,
    expense_id: u64,
    details: ExpenseInput,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || edit_expense_in(&session, expense_id, details))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn delete_expense(
    session: State<'_, Arc<Session>>,
    expense_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || delete_expense_in(&session, expense_id))
        .await
        .map_err(join_failed)?
}

/// What the expense form sends; without a property it is a General Expense.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseInput {
    pub category_id: u64,
    pub property_id: Option<u64>,
    pub unit_id: Option<u64>,
    pub amount_minor: i64,
    pub paid_on: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub vendor_id: Option<u64>,
}

/// The chosen year, today's year without one, as the core picks it from the session's date.
pub fn list_expenses_in(
    session: &Session,
    year: Option<i32>,
) -> Result<ExpensesYearDto, CommandError> {
    session.with_store(|store, today| {
        let installation = store.installation();
        in_run(store, |tx| {
            let (expenses, categories, vendors, properties) = tx.expenses();
            let all = expenses.list()?;
            let shown = use_cases::expenses_for_year(all, year, today, installation)?;
            Ok(year_dto(
                shown,
                &properties.all()?,
                &categories.list()?,
                &vendors.list()?,
            ))
        })
    })
}

/// The built-in categories first, in their seeded order, then the landlord's own.
pub fn list_expense_categories_in(
    session: &Session,
) -> Result<Vec<ExpenseCategoryRowDto>, CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            let (expenses, categories, _, _) = tx.expenses();
            categories
                .list()?
                .iter()
                .map(|category| {
                    let in_use = expenses.names_category(category.id())?;
                    Ok(category_row(category, in_use))
                })
                .collect()
        })
    })
}

pub fn add_expense_category_in(session: &Session, name: &str) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        let id = in_run(store, |tx| {
            use_cases::add_category(tx.expense_categories(), name)
        })?;
        Ok(id.raw())
    })
}

pub fn rename_expense_category_in(
    session: &Session,
    category_id: u64,
    name: &str,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            use_cases::rename_category(
                tx.expense_categories(),
                ExpenseCategoryId::from_raw(category_id),
                name,
            )
        })
    })
}

/// INV-E5: refused for a built-in category and for one any Expense names.
pub fn delete_expense_category_in(session: &Session, category_id: u64) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            let (categories, expenses) = tx.expense_categories_and_expenses();
            use_cases::delete_category(
                categories,
                expenses,
                ExpenseCategoryId::from_raw(category_id),
            )
        })
    })
}

fn category_row(category: &ExpenseCategory, in_use: bool) -> ExpenseCategoryRowDto {
    ExpenseCategoryRowDto {
        id: category.id().raw(),
        name: category.name().to_owned(),
        built_in: category.seed_key().is_some(),
        in_use,
    }
}

pub fn record_expense_in(session: &Session, input: ExpenseInput) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        let parsed = ParsedInput::parse(&input, store.installation())?;
        let id = in_run(store, |tx| {
            let (expenses, categories, vendors, properties) = tx.expenses();
            use_cases::record_expense(
                expenses,
                categories,
                vendors,
                &RepositoryUnitLookup(properties),
                parsed.details(),
            )
        })?;
        Ok(id.raw())
    })
}

pub fn edit_expense_in(
    session: &Session,
    expense_id: u64,
    input: ExpenseInput,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        let parsed = ParsedInput::parse(&input, store.installation())?;
        in_run(store, |tx| {
            let (expenses, categories, vendors, properties) = tx.expenses();
            use_cases::edit_expense(
                expenses,
                categories,
                vendors,
                &RepositoryUnitLookup(properties),
                ExpenseId::from_raw(expense_id),
                parsed.details(),
            )
        })
    })
}

/// D28: the expense goes and its documents stay, unlinked from it, in the same transaction.
pub fn delete_expense_in(session: &Session, expense_id: u64) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            app::delete_expense(tx, ExpenseId::from_raw(expense_id))
        })
    })
}

pub(super) fn in_run<T>(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn app::UnitOfWorkTransaction) -> Result<T, AppError>,
) -> Result<T, CommandError> {
    store
        .run(|tx| Ok((work(tx)?, Vec::<()>::new())), &[])
        .map_err(CommandError::from)
}

/// The form's values checked before the run; the category is checked inside it.
struct ParsedInput<'i> {
    input: &'i ExpenseInput,
    amount: Money,
    paid_on: Date,
}

impl<'i> ParsedInput<'i> {
    fn parse(input: &'i ExpenseInput, installation: Currency) -> Result<Self, CommandError> {
        Ok(Self {
            input,
            amount: installation_money(input.amount_minor, installation)?,
            paid_on: parse_date(&input.paid_on)?,
        })
    }

    fn details(&self) -> ExpenseDetails {
        ExpenseDetails {
            property_id: self.input.property_id.map(PropertyId::from_raw),
            unit_id: self.input.unit_id.map(UnitId::from_raw),
            category: ExpenseCategoryId::from_raw(self.input.category_id),
            amount: self.amount,
            paid_on: self.paid_on,
            note: self.input.note.clone(),
            vendor_id: self.input.vendor_id.map(VendorId::from_raw),
        }
    }
}

pub(super) fn year_dto(
    shown: ExpenseYear,
    properties: &[Property],
    categories: &[ExpenseCategory],
    vendors: &[Vendor],
) -> ExpensesYearDto {
    let category_names = category_names(categories);
    let by_id: BTreeMap<PropertyId, &Property> = properties
        .iter()
        .map(|property| (property.id(), property))
        .collect();
    let vendors: BTreeMap<VendorId, &Vendor> =
        vendors.iter().map(|vendor| (vendor.id(), vendor)).collect();
    ExpensesYearDto {
        year: shown.year,
        years: shown.years,
        expenses: shown
            .expenses
            .iter()
            .map(|expense| row_dto(expense, &by_id, &category_names, &vendors))
            .collect(),
        total_minor: shown.total.minor(),
        currency: shown.total.currency().as_str().to_owned(),
    }
}

fn row_dto(
    expense: &Expense,
    properties: &BTreeMap<PropertyId, &Property>,
    category_names: &BTreeMap<ExpenseCategoryId, String>,
    vendors: &BTreeMap<VendorId, &Vendor>,
) -> ExpenseRowDto {
    let vendor = expense.vendor_id().and_then(|id| vendors.get(&id).copied());
    let property = expense.property_id().map(|id| properties.get(&id).copied());
    let property_label = property.map(|found| {
        found.map_or("A property no longer on file".to_owned(), |property| {
            address_label(property.address())
        })
    });
    let unit_label = expense.unit_id().map(|unit| {
        property
            .flatten()
            .and_then(|property| property.unit(unit))
            .map_or("A unit no longer on file".to_owned(), |unit| {
                unit.label().to_owned()
            })
    });
    ExpenseRowDto {
        id: expense.id().raw(),
        category_id: expense.category().raw(),
        category: category_name(expense, category_names).to_owned(),
        property_id: expense.property_id().map(|id| id.raw()),
        unit_id: expense.unit_id().map(|id| id.raw()),
        property_label,
        unit_label,
        amount_minor: expense.amount().minor(),
        paid_on: iso_date(expense.paid_on()),
        note: expense.note().map(str::to_owned),
        vendor_id: expense.vendor_id().map(|id| id.raw()),
        vendor_name: vendor.map(|vendor| vendor.name().to_owned()),
        vendor_hidden: vendor.map(Vendor::is_hidden),
    }
}

pub(super) fn category_names(
    categories: &[ExpenseCategory],
) -> BTreeMap<ExpenseCategoryId, String> {
    categories
        .iter()
        .map(|category| (category.id(), category.name().to_owned()))
        .collect()
}

fn category_name<'n>(
    expense: &Expense,
    category_names: &'n BTreeMap<ExpenseCategoryId, String>,
) -> &'n str {
    category_names
        .get(&expense.category())
        .map_or("A category no longer on file", String::as_str)
}

/// Two decimal places and the currency code, as the screens show an amount.
pub(super) fn money_label(money: Money) -> String {
    let minor = money.minor().unsigned_abs();
    let sign = if money.is_negative() { "-" } else { "" };
    format!(
        "{sign}{}.{:02} {}",
        minor / 100,
        minor % 100,
        money.currency().as_str()
    )
}

/// Names an expense where a document link points at it.
pub(super) fn expense_label(
    expense: &Expense,
    category_names: &BTreeMap<ExpenseCategoryId, String>,
) -> String {
    format!(
        "{} — {} — {}",
        category_name(expense, category_names),
        iso_date(expense.paid_on()),
        money_label(expense.amount())
    )
}

#[cfg(test)]
mod tests {
    use rentbook_core::shared::Currency;

    use super::*;

    #[test]
    fn money_label_shows_two_decimal_places_and_the_currency() {
        let ils = Currency::new("ILS").unwrap();
        let label = |minor| money_label(Money::new(minor, ils, ils).unwrap());
        assert_eq!(label(12_500), "125.00 ILS");
        assert_eq!(label(7), "0.07 ILS");
        assert_eq!(label(450_050), "4500.50 ILS");
        assert_eq!(label(-1_005), "-10.05 ILS");
    }
}
