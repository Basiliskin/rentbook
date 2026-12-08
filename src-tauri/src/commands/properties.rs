use std::sync::Arc;

use rentbook_core::application::AppError;
use rentbook_core::properties::application::{self as use_cases, PropertyRepository};
use rentbook_core::properties::domain::{Address, Property, Unit, UnitSpecs};
use rentbook_core::shared::{PropertyId, UnitId};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyDto {
    pub id: u64,
    pub address_lines: Vec<String>,
    pub units: Vec<UnitDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitDto {
    pub id: u64,
    pub label: String,
    pub specs: UnitSpecsDto,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitSpecsDto {
    pub beds: Option<u8>,
    pub baths: Option<u8>,
    pub area_sqm: Option<u32>,
    pub notes: Option<String>,
}

#[tauri::command]
pub async fn list_properties(
    session: State<'_, Arc<Session>>,
) -> Result<Vec<PropertyDto>, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || list_properties_in(&session))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_property(
    session: State<'_, Arc<Session>>,
    address_lines: Vec<String>,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || add_property_in(&session, address_lines))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_property(
    session: State<'_, Arc<Session>>,
    property_id: u64,
    address_lines: Vec<String>,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || edit_property_in(&session, property_id, address_lines))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_unit(
    session: State<'_, Arc<Session>>,
    property_id: u64,
    label: String,
    specs: UnitSpecsDto,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || add_unit_in(&session, property_id, &label, specs))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_unit(
    session: State<'_, Arc<Session>>,
    unit_id: u64,
    label: String,
    specs: UnitSpecsDto,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || edit_unit_in(&session, unit_id, &label, specs))
        .await
        .map_err(join_failed)?
}

/// Every property with its units, ordered by id.
pub fn list_properties_in(session: &Session) -> Result<Vec<PropertyDto>, CommandError> {
    session.with_store(|store, _| {
        let mut properties = on_properties(store, |properties| Ok(properties.all()?))?;
        properties.sort_by_key(Property::id);
        Ok(properties.iter().map(PropertyDto::from).collect())
    })
}

pub fn add_property_in(session: &Session, address_lines: Vec<String>) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::add_property(properties, Address::new(address_lines)?)
        })
        .map(|id| id.raw())
    })
}

pub fn edit_property_in(
    session: &Session,
    property_id: u64,
    address_lines: Vec<String>,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::edit_property(
                properties,
                PropertyId::from_raw(property_id),
                Address::new(address_lines)?,
            )
        })
    })
}

pub fn add_unit_in(
    session: &Session,
    property_id: u64,
    label: &str,
    specs: UnitSpecsDto,
) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::add_unit(
                properties,
                PropertyId::from_raw(property_id),
                label,
                specs.into(),
            )
        })
        .map(|id| id.raw())
    })
}

pub fn edit_unit_in(
    session: &Session,
    unit_id: u64,
    label: &str,
    specs: UnitSpecsDto,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::edit_unit(properties, UnitId::from_raw(unit_id), label, specs.into())
        })
    })
}

fn on_properties<T>(
    store: &mut SqliteUnitOfWork<'_>,
    work: impl FnOnce(&mut dyn PropertyRepository) -> Result<T, AppError>,
) -> Result<T, CommandError> {
    store
        .run::<T, (), _>(|tx| Ok((work(tx.properties())?, Vec::new())), &[])
        .map_err(CommandError::from)
}

impl From<&Property> for PropertyDto {
    fn from(property: &Property) -> Self {
        Self {
            id: property.id().raw(),
            address_lines: property.address().lines().to_vec(),
            units: property.units().iter().map(UnitDto::from).collect(),
        }
    }
}

impl From<&Unit> for UnitDto {
    fn from(unit: &Unit) -> Self {
        let specs = unit.specs();
        Self {
            id: unit.id().raw(),
            label: unit.label().to_owned(),
            specs: UnitSpecsDto {
                beds: specs.beds,
                baths: specs.baths,
                area_sqm: specs.area_sqm,
                notes: specs.notes.clone(),
            },
        }
    }
}

impl From<UnitSpecsDto> for UnitSpecs {
    fn from(specs: UnitSpecsDto) -> Self {
        Self {
            beds: specs.beds,
            baths: specs.baths,
            area_sqm: specs.area_sqm,
            notes: specs.notes,
        }
    }
}
