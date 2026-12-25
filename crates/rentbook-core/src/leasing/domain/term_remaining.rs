use time::Date;

/// Where today sits in a lease term, counted in calendar months with the day ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermRemaining {
    StartsOn(Date),
    MonthsLeft(u32),
    EndsThisMonth,
    TermOver,
}

pub fn term_remaining(term_start: Date, term_end: Date, today: Date) -> TermRemaining {
    if today < term_start {
        return TermRemaining::StartsOn(term_start);
    }
    if today > term_end {
        return TermRemaining::TermOver;
    }
    let months = month_index(term_end) - month_index(today);
    match u32::try_from(months) {
        Ok(0) | Err(_) => TermRemaining::EndsThisMonth,
        Ok(months) => TermRemaining::MonthsLeft(months),
    }
}

fn month_index(day: Date) -> i64 {
    i64::from(day.year()) * 12 + i64::from(u8::from(day.month()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn on_term(today: Date) -> TermRemaining {
        term_remaining(date!(2026 - 06 - 01), date!(2027 - 05 - 31), today)
    }

    #[test]
    fn term_remaining_before_the_start_names_the_start() {
        assert_eq!(
            on_term(date!(2026 - 05 - 20)),
            TermRemaining::StartsOn(date!(2026 - 06 - 01))
        );
    }

    #[test]
    fn term_remaining_the_day_before_the_start_still_names_the_start() {
        assert_eq!(
            on_term(date!(2026 - 05 - 31)),
            TermRemaining::StartsOn(date!(2026 - 06 - 01))
        );
    }

    #[test]
    fn term_remaining_on_the_start_day_counts_months() {
        assert_eq!(
            on_term(date!(2026 - 06 - 01)),
            TermRemaining::MonthsLeft(11)
        );
    }

    #[test]
    fn term_remaining_in_the_month_before_the_end_is_one_month() {
        assert_eq!(on_term(date!(2027 - 04 - 15)), TermRemaining::MonthsLeft(1));
    }

    #[test]
    fn term_remaining_in_the_end_month_ends_this_month() {
        assert_eq!(on_term(date!(2027 - 05 - 02)), TermRemaining::EndsThisMonth);
    }

    #[test]
    fn term_remaining_on_the_end_day_ends_this_month() {
        assert_eq!(on_term(date!(2027 - 05 - 31)), TermRemaining::EndsThisMonth);
    }

    #[test]
    fn term_remaining_after_the_end_is_term_over() {
        assert_eq!(on_term(date!(2027 - 06 - 01)), TermRemaining::TermOver);
    }

    #[test]
    fn term_remaining_folds_the_year_across_december_to_january() {
        assert_eq!(
            term_remaining(
                date!(2026 - 01 - 01),
                date!(2027 - 01 - 10),
                date!(2026 - 12 - 20)
            ),
            TermRemaining::MonthsLeft(1)
        );
    }

    #[test]
    fn term_remaining_ignores_the_day_of_month() {
        assert_eq!(
            term_remaining(
                date!(2026 - 06 - 01),
                date!(2027 - 05 - 01),
                date!(2027 - 04 - 30)
            ),
            TermRemaining::MonthsLeft(1)
        );
    }
}
