use std::collections::BTreeMap;
use std::sync::Arc;

use rentbook_core::application::{self as app, address_label, AppError};
use rentbook_core::expenses::application::{self as use_cases, ExpenseYear};
use rentbook_core::expenses::domain::{Expense, ExpenseCategory, ExpenseDetails, Vendor};
use rentbook_core::properties::application::RepositoryUnitLookup;
use rentbook_core::properties::domain::Property;
use rentbook_core::shared::{ExpenseId, Money, PropertyId, UnitId, VendorId};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use super::leases::{installation_money, iso_date, parse_date};
use crate::error::CommandError;
use crate::session::Session;

/// The category names the expense form offers and the commands accept, in `ExpenseCategory::ALL`
/// order.
pub const EXPENSE_CATEGORIES: [&str; 9] = [
    "Repair",
    "Insurance",
    "Property tax",
    "Building fees",
    "Agent fees",
    "Accountant",
    "Bank fees",
    "Mortgage interest",
    "Other",
];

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
    pub category: String,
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
            let (expenses, vendors, properties) = tx.expenses_and_vendors();
            let all = expenses.list()?;
            let shown = use_cases::expenses_for_year(all, year, today, installation)?;
            Ok(year_dto(shown, &properties.all()?, &vendors.list()?))
        })
    })
}

pub fn record_expense_in(session: &Session, input: ExpenseInput) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        let details = expense_details(&input, store)?;
        let id = in_run(store, |tx| {
            let (expenses, vendors, properties) = tx.expenses_and_vendors();
            use_cases::record_expense(
                expenses,
                vendors,
                &RepositoryUnitLookup(properties),
                details,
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
        let details = expense_details(&input, store)?;
        in_run(store, |tx| {
            let (expenses, vendors, properties) = tx.expenses_and_vendors();
            use_cases::edit_expense(
                expenses,
                vendors,
                &RepositoryUnitLookup(properties),
                ExpenseId::from_raw(expense_id),
                details,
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

fn expense_details(
    input: &ExpenseInput,
    store: &SqliteUnitOfWork<'_>,
) -> Result<ExpenseDetails, CommandError> {
    Ok(ExpenseDetails {
        property_id: input.property_id.map(PropertyId::from_raw),
        unit_id: input.unit_id.map(UnitId::from_raw),
        category: parse_category(&input.category)?,
        amount: installation_money(input.amount_minor, store.installation())?,
        paid_on: parse_date(&input.paid_on)?,
        note: input.note.clone(),
        vendor_id: input.vendor_id.map(VendorId::from_raw),
    })
}

fn parse_category(text: &str) -> Result<ExpenseCategory, CommandError> {
    EXPENSE_CATEGORIES
        .iter()
        .position(|&name| name == text)
        .map(|index| ExpenseCategory::ALL[index])
        .ok_or_else(|| CommandError::validation("choose one of the listed categories"))
}

pub(super) fn year_dto(
    shown: ExpenseYear,
    properties: &[Property],
    vendors: &[Vendor],
) -> ExpensesYearDto {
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
            .map(|expense| row_dto(expense, &by_id, &vendors))
            .collect(),
        total_minor: shown.total.minor(),
        currency: shown.total.currency().as_str().to_owned(),
    }
}

fn row_dto(
    expense: &Expense,
    properties: &BTreeMap<PropertyId, &Property>,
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
        category: category_label(expense.category()).to_owned(),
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

pub(super) fn category_label(category: ExpenseCategory) -> &'static str {
    match category {
        ExpenseCategory::Repair => "Repair",
        ExpenseCategory::Insurance => "Insurance",
        ExpenseCategory::PropertyTax => "Property tax",
        ExpenseCategory::BuildingFees => "Building fees",
        ExpenseCategory::AgentFees => "Agent fees",
        ExpenseCategory::Accountant => "Accountant",
        ExpenseCategory::BankFees => "Bank fees",
        ExpenseCategory::MortgageInterest => "Mortgage interest",
        ExpenseCategory::Other => "Other",
    }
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
pub(super) fn expense_label(expense: &Expense) -> String {
    format!(
        "{} — {} — {}",
        category_label(expense.category()),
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

    #[test]
    fn every_category_has_its_own_label() {
        let labels: std::collections::BTreeSet<_> = ExpenseCategory::ALL
            .into_iter()
            .map(category_label)
            .collect();
        assert_eq!(labels.len(), ExpenseCategory::ALL.len());
    }

    #[test]
    fn the_offered_categories_are_the_labels_in_core_order_and_parse_back() {
        assert_eq!(EXPENSE_CATEGORIES, ExpenseCategory::ALL.map(category_label));
        for category in ExpenseCategory::ALL {
            assert_eq!(parse_category(category_label(category)), Ok(category));
        }
        assert!(parse_category("Plumbing").is_err());
        assert!(parse_category("repair").is_err());
    }
}
