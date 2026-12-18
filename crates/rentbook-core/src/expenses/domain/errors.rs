use thiserror::Error;

use crate::shared::MoneyError;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExpensesError {
    #[error("an expense amount must be above zero")]
    NonPositiveAmount,
    #[error("an expense note can be at most 2000 characters")]
    NoteTooLong,
    #[error("a unit can only be chosen together with its property")]
    UnitWithoutProperty,
    #[error("the unit is not on the chosen property")]
    UnitNotOnProperty,
    #[error("the unit is not on record")]
    UnknownUnit,
    #[error("the property is not on record")]
    UnknownProperty,
    #[error(transparent)]
    Money(#[from] MoneyError),
}
