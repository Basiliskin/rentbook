use time::{Date, Month};

/// The defaults a new lease form offers for a start, as of today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraftTermSuggestion {
    pub end_six_months: Date,
    pub end_one_year: Date,
    pub end_two_years: Date,
    pub due_day_default: u8,
    pub started_already: bool,
    pub starts_today: bool,
    /// Billing starts with this month, or on the start itself when that is later.
    pub tracking_start_default: Option<Date>,
}

/// The day before the same date `months` later; a day the target month lacks rolls to the 1st
/// of the month after, so 31 Aug + 6 ends on 28 Feb. `None` only at the far end of the calendar.
pub fn suggested_term_end(start: Date, months: u32) -> Option<Date> {
    let index =
        i64::from(start.year()) * 12 + i64::from(u8::from(start.month()) - 1) + i64::from(months);
    let year = i32::try_from(index.div_euclid(12)).ok()?;
    let month = Month::try_from(u8::try_from(index.rem_euclid(12) + 1).ok()?).ok()?;
    // Only months shorter than 31 days lack a day, and December is not one of them.
    let anniversary = Date::from_calendar_date(year, month, start.day())
        .or_else(|_| Date::from_calendar_date(year, month.next(), 1))
        .ok()?;
    anniversary.previous_day()
}

pub fn draft_term_suggestion(start: Date, today: Date) -> Option<DraftTermSuggestion> {
    let started_already = start < today;
    let month_start = today.replace_day(1).ok()?;
    Some(DraftTermSuggestion {
        end_six_months: suggested_term_end(start, 6)?,
        end_one_year: suggested_term_end(start, 12)?,
        end_two_years: suggested_term_end(start, 24)?,
        due_day_default: start.day().min(28),
        started_already,
        starts_today: start == today,
        tracking_start_default: started_already.then(|| start.max(month_start)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn end(start: Date, months: u32) -> Date {
        suggested_term_end(start, months).unwrap()
    }

    fn suggestion(start: Date) -> DraftTermSuggestion {
        draft_term_suggestion(start, date!(2026 - 05 - 10)).unwrap()
    }

    #[test]
    fn suggested_term_end_is_the_day_before_the_same_date() {
        assert_eq!(end(date!(2026 - 06 - 01), 12), date!(2027 - 05 - 31));
    }

    #[test]
    fn suggested_term_end_rolls_a_missing_day_to_the_next_month() {
        assert_eq!(end(date!(2026 - 08 - 31), 6), date!(2027 - 02 - 28));
        assert_eq!(end(date!(2026 - 01 - 31), 1), date!(2026 - 02 - 28));
        assert_eq!(end(date!(2026 - 03 - 31), 6), date!(2026 - 09 - 30));
    }

    #[test]
    fn suggested_term_end_from_feb_29_lands_on_feb_28() {
        assert_eq!(end(date!(2028 - 02 - 29), 12), date!(2029 - 02 - 28));
    }

    #[test]
    fn suggested_term_end_uses_feb_29_when_it_exists() {
        assert_eq!(end(date!(2027 - 08 - 31), 6), date!(2028 - 02 - 29));
        assert_eq!(end(date!(2028 - 01 - 31), 1), date!(2028 - 02 - 29));
    }

    #[test]
    fn suggested_term_end_carries_into_the_next_year() {
        assert_eq!(end(date!(2026 - 12 - 15), 1), date!(2027 - 01 - 14));
        assert_eq!(end(date!(2026 - 11 - 01), 24), date!(2028 - 10 - 31));
    }

    #[test]
    fn suggested_term_end_past_the_calendar_is_none() {
        assert_eq!(suggested_term_end(Date::MAX, 6), None);
        assert_eq!(suggested_term_end(date!(9999 - 08 - 01), 6), None);
    }

    #[test]
    fn draft_term_suggestion_offers_six_twelve_and_twenty_four_months() {
        let s = suggestion(date!(2026 - 08 - 31));
        assert_eq!(s.end_six_months, date!(2027 - 02 - 28));
        assert_eq!(s.end_one_year, date!(2027 - 08 - 30));
        assert_eq!(s.end_two_years, date!(2028 - 08 - 30));
    }

    #[test]
    fn draft_term_suggestion_caps_the_due_day_at_28() {
        assert_eq!(suggestion(date!(2026 - 07 - 29)).due_day_default, 28);
        assert_eq!(suggestion(date!(2026 - 06 - 30)).due_day_default, 28);
        assert_eq!(suggestion(date!(2026 - 08 - 31)).due_day_default, 28);
        assert_eq!(suggestion(date!(2026 - 08 - 28)).due_day_default, 28);
        assert_eq!(suggestion(date!(2026 - 08 - 15)).due_day_default, 15);
    }

    #[test]
    fn draft_term_suggestion_for_a_future_start_has_not_started() {
        let s = suggestion(date!(2026 - 05 - 11));
        assert!(!s.started_already);
        assert!(!s.starts_today);
        assert_eq!(s.tracking_start_default, None);
    }

    #[test]
    fn draft_term_suggestion_starting_today_has_not_started_already() {
        let s = suggestion(date!(2026 - 05 - 10));
        assert!(!s.started_already);
        assert!(s.starts_today);
        assert_eq!(s.tracking_start_default, None);
    }

    #[test]
    fn draft_term_suggestion_tracks_an_earlier_start_from_this_month() {
        let s = suggestion(date!(2026 - 03 - 15));
        assert!(s.started_already);
        assert!(!s.starts_today);
        assert_eq!(s.tracking_start_default, Some(date!(2026 - 05 - 01)));
        assert_eq!(
            suggestion(date!(2024 - 11 - 20)).tracking_start_default,
            Some(date!(2026 - 05 - 01))
        );
    }

    #[test]
    fn draft_term_suggestion_tracks_a_start_earlier_this_month_from_the_start() {
        let s = suggestion(date!(2026 - 05 - 03));
        assert!(s.started_already);
        assert_eq!(s.tracking_start_default, Some(date!(2026 - 05 - 03)));
    }

    #[test]
    fn draft_term_suggestion_past_the_calendar_is_none() {
        assert_eq!(
            draft_term_suggestion(Date::MAX, date!(2026 - 05 - 10)),
            None
        );
    }
}
