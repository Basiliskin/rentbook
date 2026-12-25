use std::sync::Arc;

use rentbook_core::application::{self as app, AppError};
use rentbook_core::expenses::application as use_cases;
use rentbook_core::expenses::domain::{pickable_vendors, Vendor, VendorDetails};
use rentbook_core::shared::{ExpenseId, VendorId};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::expenses::{in_run, year_dto, ExpensesYearDto};
use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

/// `deletable` is false while any Expense names the Vendor (INV-E3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VendorRowDto {
    pub id: u64,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub business_number: Option<String>,
    pub note: Option<String>,
    pub hidden: bool,
    pub deletable: bool,
}

/// One entry of the Expense form's vendor list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VendorChoiceDto {
    pub id: u64,
    pub name: String,
    pub hidden: bool,
}

/// What the vendor form sends; only the name is required.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VendorInput {
    pub name: String,
    #[serde(default)]
    pub phone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub business_number: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[tauri::command]
pub async fn list_vendors(
    session: State<'_, Arc<Session>>,
    show_hidden: bool,
) -> Result<Vec<VendorRowDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_vendors_in(&session, show_hidden))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn vendor_choices(
    session: State<'_, Arc<Session>>,
    expense_id: Option<u64>,
) -> Result<Vec<VendorChoiceDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || vendor_choices_in(&session, expense_id))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn vendor_expenses(
    session: State<'_, Arc<Session>>,
    vendor_id: u64,
    year: Option<i32>,
) -> Result<ExpensesYearDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || vendor_expenses_in(&session, vendor_id, year))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_vendor(
    session: State<'_, Arc<Session>>,
    details: VendorInput,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || add_vendor_in(&session, details))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_vendor(
    session: State<'_, Arc<Session>>,
    vendor_id: u64,
    details: VendorInput,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || edit_vendor_in(&session, vendor_id, details))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn set_vendor_hidden(
    session: State<'_, Arc<Session>>,
    vendor_id: u64,
    hidden: bool,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || set_vendor_hidden_in(&session, vendor_id, hidden))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn delete_vendor(
    session: State<'_, Arc<Session>>,
    vendor_id: u64,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || delete_vendor_in(&session, vendor_id))
        .await
        .map_err(join_failed)?
}

/// Sorted by name ignoring case; hidden Vendors only when asked for.
pub fn list_vendors_in(
    session: &Session,
    show_hidden: bool,
) -> Result<Vec<VendorRowDto>, CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            let (expenses, vendors, _) = tx.expenses_and_vendors();
            let mut shown: Vec<Vendor> = vendors
                .list()?
                .into_iter()
                .filter(|vendor| show_hidden || !vendor.is_hidden())
                .collect();
            shown.sort_by_cached_key(|vendor| (vendor.name().to_lowercase(), vendor.id()));
            shown
                .into_iter()
                .map(|vendor| {
                    let deletable = !expenses.names_vendor(vendor.id())?;
                    Ok(row_dto(vendor, deletable))
                })
                .collect()
        })
    })
}

/// INV-E4: every visible Vendor, plus the hidden one the given Expense already names.
pub fn vendor_choices_in(
    session: &Session,
    expense_id: Option<u64>,
) -> Result<Vec<VendorChoiceDto>, CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            let (expenses, vendors, _) = tx.expenses_and_vendors();
            let current = match expense_id.map(ExpenseId::from_raw) {
                Some(id) => expenses
                    .get(id)?
                    .ok_or(AppError::ExpenseNotFound(id))?
                    .vendor_id(),
                None => None,
            };
            Ok(pickable_vendors(vendors.list()?, current)
                .iter()
                .map(|vendor| VendorChoiceDto {
                    id: vendor.id().raw(),
                    name: vendor.name().to_owned(),
                    hidden: vendor.is_hidden(),
                })
                .collect())
        })
    })
}

/// The chosen year, today's year without one; the year list always holds today's year.
pub fn vendor_expenses_in(
    session: &Session,
    vendor_id: u64,
    year: Option<i32>,
) -> Result<ExpensesYearDto, CommandError> {
    session.with_store(|store, today| {
        let installation = store.installation();
        in_run(store, |tx| {
            let id = VendorId::from_raw(vendor_id);
            let (expenses, categories, vendors, properties) = tx.expenses();
            if vendors.get(id)?.is_none() {
                return Err(AppError::VendorNotFound(id));
            }
            let shown = use_cases::vendor_expenses_for_year(
                expenses.list()?,
                id,
                year,
                today,
                installation,
            )?;
            Ok(year_dto(
                shown,
                &properties.all()?,
                &categories.list()?,
                &vendors.list()?,
            ))
        })
    })
}

pub fn add_vendor_in(session: &Session, input: VendorInput) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        let id = in_run(store, |tx| {
            use_cases::add_vendor(tx.expenses_and_vendors().1, details(input))
        })?;
        Ok(id.raw())
    })
}

pub fn edit_vendor_in(
    session: &Session,
    vendor_id: u64,
    input: VendorInput,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            use_cases::edit_vendor(
                tx.expenses_and_vendors().1,
                VendorId::from_raw(vendor_id),
                details(input),
            )
        })
    })
}

pub fn set_vendor_hidden_in(
    session: &Session,
    vendor_id: u64,
    hidden: bool,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            use_cases::set_vendor_hidden(
                tx.expenses_and_vendors().1,
                VendorId::from_raw(vendor_id),
                hidden,
            )
        })
    })
}

/// D28 and INV-E3: an unused Vendor goes and its documents stay, unlinked, in the same transaction.
pub fn delete_vendor_in(session: &Session, vendor_id: u64) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        in_run(store, |tx| {
            app::delete_vendor(tx, VendorId::from_raw(vendor_id))
        })
    })
}

fn details(input: VendorInput) -> VendorDetails {
    VendorDetails {
        name: input.name,
        phone: input.phone,
        email: input.email,
        address: input.address,
        business_number: input.business_number,
        note: input.note,
    }
}

fn row_dto(vendor: Vendor, deletable: bool) -> VendorRowDto {
    let parts = vendor.into_parts();
    let details = parts.details;
    VendorRowDto {
        id: parts.id.raw(),
        name: details.name,
        phone: details.phone,
        email: details.email,
        address: details.address,
        business_number: details.business_number,
        note: details.note,
        hidden: parts.hidden,
        deletable,
    }
}
