use std::fmt;
use std::str::FromStr;

use thiserror::Error;
use time::{Date, Month};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RentPeriodError {
    #[error("{0:?} is not a YYYY-MM rent period")]
    InvalidFormat(String),
    #[error("year {year} month {month} is not a valid rent period")]
    OutOfRange { year: i32, month: u8 },
    #[error("due day {0} must be between 1 and 28")]
    InvalidDueDay(u8),
}

/// One calendar month that rent is billed for, written `YYYY-MM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RentPeriod {
    first_day: Date,
}

impl RentPeriod {
    pub fn new(year: i32, month: u8) -> Result<Self, RentPeriodError> {
        let out_of_range = || RentPeriodError::OutOfRange { year, month };
        if !(1..=9999).contains(&year) {
            return Err(out_of_range());
        }
        let month = Month::try_from(month).map_err(|_| out_of_range())?;
        let first_day = Date::from_calendar_date(year, month, 1).map_err(|_| out_of_range())?;
        Ok(Self { first_day })
    }

    pub fn of(date: Date) -> Result<Self, RentPeriodError> {
        Self::new(date.year(), u8::from(date.month()))
    }

    pub fn parse(text: &str) -> Result<Self, RentPeriodError> {
        let invalid = || RentPeriodError::InvalidFormat(text.to_owned());
        let bytes = text.as_bytes();
        let well_formed = bytes.len() == 7
            && bytes[4] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || b.is_ascii_digit());
        if !well_formed {
            return Err(invalid());
        }
        let year = text[..4].parse().map_err(|_| invalid())?;
        let month = text[5..].parse().map_err(|_| invalid())?;
        Self::new(year, month)
    }

    pub fn year(&self) -> i32 {
        self.first_day.year()
    }

    pub fn month(&self) -> u8 {
        u8::from(self.first_day.month())
    }

    pub fn first_day(&self) -> Date {
        self.first_day
    }

    /// The following month, or `None` past year 9999.
    pub fn next(&self) -> Option<Self> {
        let (year, month) = match self.month() {
            12 => (self.year() + 1, 1),
            m => (self.year(), m + 1),
        };
        Self::new(year, month).ok()
    }

    /// The preceding month, or `None` before year 1.
    pub fn prev(&self) -> Option<Self> {
        let (year, month) = match self.month() {
            1 => (self.year() - 1, 12),
            m => (self.year(), m - 1),
        };
        Self::new(year, month).ok()
    }

    /// Due days stop at 28 so every month, February included, has one.
    pub fn due_date(&self, due_day: u8) -> Result<Date, RentPeriodError> {
        if !(1..=28).contains(&due_day) {
            return Err(RentPeriodError::InvalidDueDay(due_day));
        }
        self.first_day
            .replace_day(due_day)
            .map_err(|_| RentPeriodError::InvalidDueDay(due_day))
    }
}

impl fmt::Display for RentPeriod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year(), self.month())
    }
}

impl FromStr for RentPeriod {
    type Err = RentPeriodError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use time::macros::date;

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    #[test]
    fn december_rolls_over_to_january_and_back() {
        assert_eq!(period("2025-12").next(), Some(period("2026-01")));
        assert_eq!(period("2026-01").prev(), Some(period("2025-12")));
        assert_eq!(period("2026-03").next(), Some(period("2026-04")));
    }

    #[test]
    fn next_and_prev_stop_at_the_year_range() {
        assert_eq!(period("9999-12").next(), None);
        assert_eq!(period("0001-01").prev(), None);
    }

    #[test]
    fn periods_order_chronologically() {
        assert!(period("2025-12") < period("2026-01"));
        assert!(period("2026-01") < period("2026-02"));
        assert!(period("2025-02") < period("2026-01"));
    }

    #[test]
    fn due_date_works_on_day_28_of_february() {
        assert_eq!(period("2026-02").due_date(28), Ok(date!(2026 - 02 - 28)));
        assert_eq!(period("2026-02").due_date(1), Ok(date!(2026 - 02 - 01)));
    }

    #[test]
    fn due_date_rejects_days_outside_1_to_28() {
        for day in [0, 29, 31] {
            assert_eq!(
                period("2026-02").due_date(day),
                Err(RentPeriodError::InvalidDueDay(day))
            );
        }
    }

    #[test]
    fn parse_rejects_malformed_text() {
        for bad in [
            "2026-13", "2026-00", "2026-1", "26-01", "2026/01", "2026-1a", "+026-01", "0000-01",
            "2026-011", "",
        ] {
            assert!(RentPeriod::parse(bad).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn parse_and_format_round_trip() {
        assert_eq!(period("2026-03").to_string(), "2026-03");
        assert_eq!(period("0042-11").to_string(), "0042-11");
        assert_eq!("2026-03".parse::<RentPeriod>(), Ok(period("2026-03")));
    }

    #[test]
    fn of_takes_the_month_of_a_date() {
        assert_eq!(RentPeriod::of(date!(2026 - 03 - 31)), Ok(period("2026-03")));
        assert_eq!(period("2026-03").first_day(), date!(2026 - 03 - 01));
    }

    #[test]
    fn new_rejects_invalid_months_and_years() {
        assert!(RentPeriod::new(2026, 0).is_err());
        assert!(RentPeriod::new(2026, 13).is_err());
        assert!(RentPeriod::new(0, 1).is_err());
        assert!(RentPeriod::new(10000, 1).is_err());
    }

    proptest! {
        #[test]
        fn next_then_prev_returns_the_same_period(year in 1i32..=9998, month in 1u8..=12) {
            let p = RentPeriod::new(year, month).unwrap();
            let next = p.next().unwrap();
            prop_assert!(p < next);
            prop_assert_eq!(next.prev(), Some(p));
        }

        #[test]
        fn format_then_parse_returns_the_same_period(year in 1i32..=9999, month in 1u8..=12) {
            let p = RentPeriod::new(year, month).unwrap();
            prop_assert_eq!(RentPeriod::parse(&p.to_string()), Ok(p));
        }
    }
}
