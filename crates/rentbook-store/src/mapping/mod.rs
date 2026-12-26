//! Conversions between domain values and their stored column values.

mod billing;
mod expenses;
mod leasing;

use rentbook_core::shared::{Currency, DateRangeError, Money, MoneyError, RentPeriodError};
use thiserror::Error;
use time::{Date, Month};

pub(crate) use billing::{
    allocation_kind_from_text, allocation_kind_text, deduction_kind_from_text, deduction_kind_text,
    deposit_kind_from_text, deposit_kind_text, entry_kind_from_text, entry_kind_text,
    StoredAllocationKind, StoredDeductionKind, StoredDepositKind,
};
pub(crate) use expenses::{seed_key_from_text, seed_key_text};
pub(crate) use leasing::{end_reason_from_text, end_reason_text, status_from_text, status_text};

#[derive(Debug, Error)]
pub(crate) enum MappingError {
    #[error("id {0} does not fit in a database integer")]
    IdTooLarge(u64),
    #[error("stored id {0} is negative")]
    NegativeId(i64),
    #[error("position {0} does not fit in a database integer")]
    PositionTooLarge(usize),
    #[error("year {0} cannot be stored as a YYYY-MM-DD date")]
    YearOutOfRange(i32),
    #[error("{0:?} is not a YYYY-MM-DD date")]
    InvalidDate(String),
    #[error("stored due day {0} is out of range")]
    InvalidDueDay(i64),
    #[error("stored notice period {0} is out of range")]
    InvalidNoticeDays(i64),
    #[error("unknown lease status {0:?}")]
    UnknownStatus(String),
    #[error("unknown end reason {0:?}")]
    UnknownEndReason(String),
    #[error("unknown ledger entry type {0:?}")]
    UnknownEntryKind(String),
    #[error("unknown allocation kind {0:?}")]
    UnknownAllocationKind(String),
    #[error("unknown deposit entry kind {0:?}")]
    UnknownDepositKind(String),
    #[error("unknown deduction kind {0:?}")]
    UnknownDeductionKind(String),
    #[error("unknown expense category key {0:?}")]
    UnknownCategory(String),
    #[error("stored expense has no category")]
    MissingCategory,
    #[error("stored position {0} is negative")]
    NegativePosition(i64),
    #[error("stored {column} {value} is out of range")]
    OutOfRange { column: &'static str, value: i64 },
    #[error(transparent)]
    Money(#[from] MoneyError),
    #[error(transparent)]
    Period(#[from] RentPeriodError),
    #[error(transparent)]
    DateRange(#[from] DateRangeError),
}

pub(crate) fn id_to_sql(raw: u64) -> Result<i64, MappingError> {
    i64::try_from(raw).map_err(|_| MappingError::IdTooLarge(raw))
}

pub(crate) fn id_from_sql(stored: i64) -> Result<u64, MappingError> {
    u64::try_from(stored).map_err(|_| MappingError::NegativeId(stored))
}

pub(crate) fn position_to_sql(position: usize) -> Result<i64, MappingError> {
    i64::try_from(position).map_err(|_| MappingError::PositionTooLarge(position))
}

pub(crate) fn position_from_sql(stored: i64) -> Result<usize, MappingError> {
    usize::try_from(stored).map_err(|_| MappingError::NegativePosition(stored))
}

pub(crate) fn count_from_sql<T: TryFrom<i64>>(
    column: &'static str,
    stored: i64,
) -> Result<T, MappingError> {
    T::try_from(stored).map_err(|_| MappingError::OutOfRange {
        column,
        value: stored,
    })
}

pub(crate) fn due_day_from_sql(stored: i64) -> Result<u8, MappingError> {
    u8::try_from(stored).map_err(|_| MappingError::InvalidDueDay(stored))
}

pub(crate) fn notice_days_from_sql(stored: Option<i64>) -> Result<Option<u16>, MappingError> {
    stored
        .map(|days| u16::try_from(days).map_err(|_| MappingError::InvalidNoticeDays(days)))
        .transpose()
}

pub(crate) fn date_to_sql(date: Date) -> Result<String, MappingError> {
    let year = date.year();
    if !(0..=9999).contains(&year) {
        return Err(MappingError::YearOutOfRange(year));
    }
    Ok(format!(
        "{year:04}-{:02}-{:02}",
        u8::from(date.month()),
        date.day()
    ))
}

pub(crate) fn date_from_sql(text: &str) -> Result<Date, MappingError> {
    let invalid = || MappingError::InvalidDate(text.to_owned());
    let bytes = text.as_bytes();
    let well_formed = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
    if !well_formed {
        return Err(invalid());
    }
    let year: i32 = text[..4].parse().map_err(|_| invalid())?;
    let month: u8 = text[5..7].parse().map_err(|_| invalid())?;
    let day: u8 = text[8..].parse().map_err(|_| invalid())?;
    let month = Month::try_from(month).map_err(|_| invalid())?;
    Date::from_calendar_date(year, month, day).map_err(|_| invalid())
}

/// Refuses money in any currency but the installation's, so a foreign amount is never written.
pub(crate) fn money_to_sql(money: Money, installation: Currency) -> Result<Money, MappingError> {
    Ok(Money::new(money.minor(), money.currency(), installation)?)
}

pub(crate) fn money_from_sql(
    minor: i64,
    currency: &str,
    installation: Currency,
) -> Result<Money, MappingError> {
    Ok(Money::new(minor, Currency::new(currency)?, installation)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: Month, day: u8) -> Date {
        Date::from_calendar_date(year, month, day).unwrap()
    }

    #[test]
    fn dates_are_stored_as_iso_text_and_read_back_unchanged() {
        for (value, text) in [
            (date(2026, Month::January, 1), "2026-01-01"),
            (date(2024, Month::February, 29), "2024-02-29"),
            (date(1, Month::December, 31), "0001-12-31"),
            (date(9999, Month::December, 31), "9999-12-31"),
        ] {
            assert_eq!(date_to_sql(value).unwrap(), text);
            assert_eq!(date_from_sql(text).unwrap(), value);
        }
    }

    #[test]
    fn malformed_or_impossible_dates_are_rejected() {
        for bad in [
            "",
            "2026-1-01",
            "2026/01/01",
            "2026-13-01",
            "2026-02-30",
            "+026-01-01",
            "2026-01-01 ",
        ] {
            assert!(date_from_sql(bad).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn ids_convert_only_within_the_database_integer_range() {
        assert_eq!(id_to_sql(7).unwrap(), 7);
        assert!(matches!(
            id_to_sql(u64::MAX),
            Err(MappingError::IdTooLarge(_))
        ));
        assert_eq!(id_from_sql(i64::MAX).unwrap(), i64::MAX.unsigned_abs());
        assert!(matches!(id_from_sql(-1), Err(MappingError::NegativeId(-1))));
    }

    #[test]
    fn positions_round_trip_and_negative_stored_positions_are_rejected() {
        assert_eq!(position_from_sql(position_to_sql(3).unwrap()).unwrap(), 3);
        assert!(matches!(
            position_from_sql(-1),
            Err(MappingError::NegativePosition(-1))
        ));
    }

    #[test]
    fn counts_read_back_only_when_they_fit_their_type() {
        assert_eq!(count_from_sql::<u8>("beds", 3).unwrap(), 3);
        assert_eq!(count_from_sql::<u32>("area_sqm", 85).unwrap(), 85);
        assert!(matches!(
            count_from_sql::<u8>("beds", 256),
            Err(MappingError::OutOfRange {
                column: "beds",
                value: 256
            })
        ));
        assert!(count_from_sql::<u32>("area_sqm", -1).is_err());
    }

    #[test]
    fn money_in_a_foreign_currency_is_refused_both_ways() {
        let ils = Currency::new("ILS").unwrap();
        let usd = Currency::new("USD").unwrap();
        let dollars = Money::new(100, usd, usd).unwrap();
        assert!(money_to_sql(dollars, ils).is_err());
        assert!(money_from_sql(100, "USD", ils).is_err());
        assert!(money_from_sql(100, "ils", ils).is_err());
        assert_eq!(money_from_sql(100, "ILS", ils).unwrap().minor(), 100);
    }
}
