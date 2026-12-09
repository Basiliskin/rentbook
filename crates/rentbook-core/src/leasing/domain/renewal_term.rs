use time::{Date, Month};

use crate::shared::DateRange;

/// The one-year term a renewal is offered with: it starts the day after the prior term
/// ends, or today when the prior lease is already in holdover, so nothing is backdated.
/// `None` only at the far end of the calendar.
pub fn suggested_renewal_term(prior_term_end: Date, today: Date) -> Option<DateRange> {
    let start = prior_term_end.next_day()?.max(today);
    let end = same_date_next_year(start)?.previous_day()?;
    DateRange::new(start, end).ok()
}

/// Feb 29 has no twin in a common year; March 1 stands in, so the year still ends on Feb 28.
fn same_date_next_year(day: Date) -> Option<Date> {
    let year = day.year().checked_add(1)?;
    day.replace_year(year)
        .or_else(|_| Date::from_calendar_date(year, Month::March, 1))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn suggested(prior_term_end: Date, today: Date) -> (Date, Date) {
        let term = suggested_renewal_term(prior_term_end, today).unwrap();
        (term.start(), term.end())
    }

    #[test]
    fn a_term_ending_in_the_future_is_followed_the_next_day() {
        assert_eq!(
            suggested(date!(2027 - 06 - 30), date!(2027 - 05 - 10)),
            (date!(2027 - 07 - 01), date!(2028 - 06 - 30))
        );
    }

    #[test]
    fn a_holdover_renewal_starts_today() {
        assert_eq!(
            suggested(date!(2027 - 06 - 30), date!(2027 - 08 - 14)),
            (date!(2027 - 08 - 14), date!(2028 - 08 - 13))
        );
    }

    #[test]
    fn a_term_that_ended_yesterday_is_followed_today() {
        assert_eq!(
            suggested(date!(2027 - 08 - 13), date!(2027 - 08 - 14)),
            (date!(2027 - 08 - 14), date!(2028 - 08 - 13))
        );
    }

    #[test]
    fn a_year_spanning_a_leap_day_ends_on_feb_29() {
        assert_eq!(
            suggested(date!(2027 - 02 - 28), date!(2027 - 01 - 05)),
            (date!(2027 - 03 - 01), date!(2028 - 02 - 29))
        );
    }

    #[test]
    fn a_feb_29_start_ends_on_feb_28_the_next_year() {
        assert_eq!(
            suggested(date!(2028 - 02 - 28), date!(2028 - 01 - 05)),
            (date!(2028 - 02 - 29), date!(2029 - 02 - 28))
        );
    }

    #[test]
    fn a_dec_31_term_end_is_followed_on_jan_1() {
        assert_eq!(
            suggested(date!(2027 - 12 - 31), date!(2027 - 11 - 20)),
            (date!(2028 - 01 - 01), date!(2028 - 12 - 31))
        );
    }

    #[test]
    fn the_last_representable_day_has_no_suggestion() {
        assert_eq!(suggested_renewal_term(Date::MAX, Date::MAX), None);
    }
}
