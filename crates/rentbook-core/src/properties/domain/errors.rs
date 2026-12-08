use thiserror::Error;

use crate::shared::UnitId;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PropertiesError {
    #[error("an address needs at least one non-blank line")]
    EmptyAddress,
    #[error("a unit label must not be blank")]
    EmptyUnitLabel,
    #[error("unit label {0:?} is already used in this property")]
    DuplicateUnitLabel(String),
    #[error("unit {0:?} appears twice in this property")]
    DuplicateUnitId(UnitId),
    #[error("unit {0:?} is not in this property")]
    UnknownUnit(UnitId),
}
