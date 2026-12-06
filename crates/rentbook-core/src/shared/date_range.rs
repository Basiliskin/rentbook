use thiserror::Error;
use time::Date;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DateRangeError {
    #[error("range starts on {start} after it ends on {end}")]
    StartAfterEnd { start: Date, end: Date },
}

/// A run of days that includes both its start and its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DateRange {
    start: Date,
    end: Date,
}

impl DateRange {
    pub fn new(start: Date, end: Date) -> Result<Self, DateRangeError> {
        if start > end {
            return Err(DateRangeError::StartAfterEnd { start, end });
        }
        Ok(Self { start, end })
    }

    pub fn start(&self) -> Date {
        self.start
    }

    pub fn end(&self) -> Date {
        self.end
    }

    /// True when the two ranges share at least one day.
    pub fn overlaps(&self, other: &DateRange) -> bool {
        self.start <= other.end && other.start <= self.end
    }

    pub fn contains(&self, date: Date) -> bool {
        self.start <= date && date <= self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use time::macros::date;

    fn range(start: Date, end: Date) -> DateRange {
        DateRange::new(start, end).unwrap()
    }

    #[test]
    fn ranges_sharing_one_day_overlap() {
        let january = range(date!(2026 - 01 - 01), date!(2026 - 01 - 31));
        let handover = range(date!(2026 - 01 - 31), date!(2026 - 02 - 28));
        assert!(january.overlaps(&handover));
        assert!(handover.overlaps(&january));
    }

    #[test]
    fn adjacent_ranges_do_not_overlap() {
        let january = range(date!(2026 - 01 - 01), date!(2026 - 01 - 31));
        let february = range(date!(2026 - 02 - 01), date!(2026 - 02 - 28));
        assert!(!january.overlaps(&february));
        assert!(!february.overlaps(&january));
    }

    #[test]
    fn a_range_inside_another_overlaps() {
        let year = range(date!(2026 - 01 - 01), date!(2026 - 12 - 31));
        let day = range(date!(2026 - 06 - 15), date!(2026 - 06 - 15));
        assert!(year.overlaps(&day));
        assert!(day.overlaps(&year));
    }

    #[test]
    fn contains_both_ends_and_nothing_past_them() {
        let january = range(date!(2026 - 01 - 01), date!(2026 - 01 - 31));
        assert!(january.contains(date!(2026 - 01 - 01)));
        assert!(january.contains(date!(2026 - 01 - 31)));
        assert!(!january.contains(date!(2026 - 02 - 01)));
        assert!(!january.contains(date!(2025 - 12 - 31)));
    }

    #[test]
    fn single_day_range_is_valid_and_reversed_range_is_rejected() {
        let d = date!(2026 - 03 - 10);
        let next = date!(2026 - 03 - 11);
        assert_eq!(DateRange::new(d, d).map(|r| r.contains(d)), Ok(true));
        assert_eq!(
            DateRange::new(next, d),
            Err(DateRangeError::StartAfterEnd {
                start: next,
                end: d
            })
        );
    }

    fn day(offset: i32) -> Date {
        Date::from_julian_day(date!(2026 - 01 - 01).to_julian_day() + offset).unwrap()
    }

    proptest! {
        #[test]
        fn overlap_means_a_shared_day(a in 0i32..60, a_len in 0i32..30, b in 0i32..60, b_len in 0i32..30) {
            let first = range(day(a), day(a + a_len));
            let second = range(day(b), day(b + b_len));
            let shares_a_day = (a..=a + a_len).any(|d| second.contains(day(d)));
            prop_assert_eq!(first.overlaps(&second), shares_a_day);
            prop_assert_eq!(first.overlaps(&second), second.overlaps(&first));
        }
    }
}
