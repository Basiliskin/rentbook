use thiserror::Error;

use crate::shared::UnitId;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PropertiesError {
    #[error("an address needs a street")]
    MissingStreet,
    #[error("an address needs a city")]
    MissingCity,
    #[error("a country must be a two-letter code")]
    InvalidCountryCode,
    #[error("a unit label must not be blank")]
    EmptyUnitLabel,
    #[error("unit label {0:?} is already used in this property")]
    DuplicateUnitLabel(String),
    #[error("unit {0:?} appears twice in this property")]
    DuplicateUnitId(UnitId),
    #[error("unit {0:?} is not in this property")]
    UnknownUnit(UnitId),
    #[error("beds must be a whole number from 0 to 50")]
    BedsOutOfRange,
    #[error("baths must be a whole number from 0 to 50")]
    BathsOutOfRange,
    #[error("area must be between 1 and 100000 m²")]
    AreaOutOfRange,
}
