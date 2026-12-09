use std::sync::Arc;

use rentbook_core::application::AppError;
use rentbook_core::properties::application::{self as use_cases, PropertyRepository};
use rentbook_core::properties::domain::{
    PropertiesError, Property, PropertyAddress, Unit, UnitSpecs,
};
use rentbook_core::shared::{PropertyId, UnitId};
use rentbook_store::SqliteUnitOfWork;
use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::countries::is_supported_country;
use crate::error::CommandError;
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyDto {
    pub id: u64,
    pub address: AddressDto,
    pub units: Vec<UnitDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddressDto {
    pub street: String,
    pub house_number: Option<String>,
    pub city: String,
    pub postal_code: Option<String>,
    pub country: String,
    pub needs_review: bool,
    pub preserved_lines: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddressInput {
    pub street: String,
    #[serde(default)]
    pub house_number: Option<String>,
    pub city: String,
    #[serde(default)]
    pub postal_code: Option<String>,
    pub country: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitDto {
    pub id: u64,
    pub label: String,
    pub specs: UnitSpecsDto,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitSpecsDto {
    pub beds: Option<u8>,
    pub baths: Option<u8>,
    pub area_sqm: Option<u32>,
    pub notes: Option<String>,
}

/// Numbers arrive as JSON numbers of any size or sign, so a bad value is refused with its own
/// kind here instead of failing deserialization with a generic error.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitSpecsInput {
    pub beds: Option<f64>,
    pub baths: Option<f64>,
    pub area_sqm: Option<f64>,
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
    address: AddressInput,
) -> Result<u64, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || add_property_in(&session, address))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn edit_property(
    session: State<'_, Arc<Session>>,
    property_id: u64,
    address: AddressInput,
) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || edit_property_in(&session, property_id, address))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn add_unit(
    session: State<'_, Arc<Session>>,
    property_id: u64,
    label: String,
    specs: UnitSpecsInput,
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
    specs: UnitSpecsInput,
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

pub fn add_property_in(session: &Session, address: AddressInput) -> Result<u64, CommandError> {
    let address = supported_address(address)?;
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::add_property(properties, PropertyAddress::try_from(address)?)
        })
        .map(|id| id.raw())
    })
}

pub fn edit_property_in(
    session: &Session,
    property_id: u64,
    address: AddressInput,
) -> Result<(), CommandError> {
    let address = supported_address(address)?;
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::edit_property(
                properties,
                PropertyId::from_raw(property_id),
                PropertyAddress::try_from(address)?,
            )
        })
    })
}

pub fn add_unit_in(
    session: &Session,
    property_id: u64,
    label: &str,
    specs: UnitSpecsInput,
) -> Result<u64, CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::add_unit(
                properties,
                PropertyId::from_raw(property_id),
                label,
                specs.try_into()?,
            )
        })
        .map(|id| id.raw())
    })
}

pub fn edit_unit_in(
    session: &Session,
    unit_id: u64,
    label: &str,
    specs: UnitSpecsInput,
) -> Result<(), CommandError> {
    session.with_store(|store, _| {
        on_properties(store, |properties| {
            use_cases::edit_unit(
                properties,
                UnitId::from_raw(unit_id),
                label,
                specs.try_into()?,
            )
        })
    })
}

/// The supported-country list lives with the app, not in core, so it is checked here before
/// core sees the address.
fn supported_address(mut address: AddressInput) -> Result<AddressInput, CommandError> {
    address.country = address.country.trim().to_ascii_uppercase();
    if is_supported_country(&address.country) {
        Ok(address)
    } else {
        Err(CommandError::invalid_country())
    }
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
            address: AddressDto::from(property.address()),
            units: property.units().iter().map(UnitDto::from).collect(),
        }
    }
}

impl From<&PropertyAddress> for AddressDto {
    fn from(address: &PropertyAddress) -> Self {
        Self {
            street: address.street().to_owned(),
            house_number: address.house_number().map(str::to_owned),
            city: address.city().to_owned(),
            postal_code: address.postal_code().map(str::to_owned),
            country: address.country().to_owned(),
            needs_review: address.needs_review(),
            preserved_lines: address.preserved_lines().to_vec(),
        }
    }
}

impl TryFrom<AddressInput> for PropertyAddress {
    type Error = PropertiesError;

    fn try_from(address: AddressInput) -> Result<Self, Self::Error> {
        PropertyAddress::new(
            &address.street,
            address.house_number.as_deref(),
            &address.city,
            address.postal_code.as_deref(),
            &address.country,
        )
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

impl TryFrom<UnitSpecsInput> for UnitSpecs {
    type Error = PropertiesError;

    fn try_from(specs: UnitSpecsInput) -> Result<Self, Self::Error> {
        Ok(Self {
            beds: whole(specs.beds, PropertiesError::BedsOutOfRange)?,
            baths: whole(specs.baths, PropertiesError::BathsOutOfRange)?,
            area_sqm: whole(specs.area_sqm, PropertiesError::AreaOutOfRange)?,
            notes: specs.notes,
        })
    }
}

/// A value the target width cannot hold exactly is refused with the same error core gives for
/// an out-of-range value, never rounded or truncated.
fn whole<T: TryFrom<u64>>(
    value: Option<f64>,
    refusal: PropertiesError,
) -> Result<Option<T>, PropertiesError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if !value.is_finite() || value.fract() != 0.0 || value < 0.0 || value > u32::MAX as f64 {
        return Err(refusal);
    }
    T::try_from(value as u64).map(Some).map_err(|_| refusal)
}
