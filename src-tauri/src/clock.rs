use std::panic;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{Datelike, Local, NaiveDate, Utc};
use rentbook_core::shared::Clock;
use time::{Date, Month};

/// Today's date in the OS time zone. Read through chrono, which works in a multi-threaded process,
/// unlike `time`'s local offset.
///
/// When the zone read fails, today is the UTC date instead, so near midnight a lease may activate
/// a day early or late. That fallback is logged once to stderr. chrono itself already treats a
/// machine with no zone configured as UTC, without telling us.
pub struct LocalDateClock {
    read_local: fn() -> Option<NaiveDate>,
    warn: fn(&str),
    warned: AtomicBool,
}

impl LocalDateClock {
    pub fn new() -> Self {
        Self::reading(local_date, warn_on_stderr)
    }

    fn reading(read_local: fn() -> Option<NaiveDate>, warn: fn(&str)) -> Self {
        Self {
            read_local,
            warn,
            warned: AtomicBool::new(false),
        }
    }

    fn utc_fallback(&self) -> Option<Date> {
        if !self.warned.swap(true, Ordering::Relaxed) {
            (self.warn)("the local time zone could not be read; using today's UTC date");
        }
        to_time_date(Utc::now().date_naive())
    }
}

impl Default for LocalDateClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for LocalDateClock {
    fn today(&self) -> Date {
        (self.read_local)()
            .and_then(to_time_date)
            .or_else(|| self.utc_fallback())
            // Only a system clock past year 9999 gets here; the earliest date activates nothing.
            .unwrap_or(Date::MIN)
    }
}

/// chrono panics on a zone file it cannot use, rather than returning an error.
fn local_date() -> Option<NaiveDate> {
    panic::catch_unwind(|| Local::now().date_naive()).ok()
}

fn warn_on_stderr(message: &str) {
    eprintln!("rentbook: {message}");
}

fn to_time_date(date: NaiveDate) -> Option<Date> {
    let month = Month::try_from(u8::try_from(date.month()).ok()?).ok()?;
    let day = u8::try_from(date.day()).ok()?;
    Date::from_calendar_date(date.year(), month, day).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    use super::*;

    #[test]
    fn reads_the_local_date_from_a_spawned_thread() {
        let today = thread::spawn(|| LocalDateClock::new().today())
            .join()
            .unwrap();

        let local = Local::now().date_naive();
        assert_eq!(Some(today), to_time_date(local));
    }

    #[test]
    fn falls_back_to_the_utc_date_and_warns_once() {
        static WARNINGS: AtomicUsize = AtomicUsize::new(0);
        fn count(_: &str) {
            WARNINGS.fetch_add(1, Ordering::Relaxed);
        }
        let clock = LocalDateClock::reading(|| None, count);

        let first = clock.today();
        let second = clock.today();

        let utc = to_time_date(Utc::now().date_naive()).unwrap();
        assert_eq!(first, utc);
        assert_eq!(second, utc);
        assert_eq!(WARNINGS.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn converts_calendar_dates_without_text() {
        let leap_day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
        assert_eq!(
            to_time_date(leap_day),
            Some(Date::from_calendar_date(2028, Month::February, 29).unwrap())
        );
    }

    #[test]
    fn a_year_time_cannot_hold_is_not_converted() {
        let far = NaiveDate::from_ymd_opt(20_000, 1, 1).unwrap();
        assert_eq!(to_time_date(far), None);
    }
}
