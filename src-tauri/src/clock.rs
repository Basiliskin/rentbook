use std::sync::atomic::{AtomicBool, Ordering};

use rentbook_core::shared::Clock;
use time::{Date, OffsetDateTime, UtcOffset};

/// Today's date in the OS time zone, read through `time` on every call.
///
/// `time` (0.3.37 and later) reads the offset with the thread-safe `localtime_r`, so it works in a
/// multi-threaded process such as a Tauri app; the old "fails once a second thread starts" check is
/// gone. Each call first asks `time` to re-read the zone (`refresh_tz`, which only runs where it is
/// sound: always on macOS, single-threaded elsewhere), so a daylight-saving change or a new system
/// zone is picked up while the app runs, as with chrono before.
///
/// When the offset read fails, today is the UTC date instead, so near midnight a lease may activate
/// a day early or late. That fallback is logged once to stderr.
pub struct LocalDateClock {
    read_local: fn() -> Option<Date>,
    warn: fn(&str),
    warned: AtomicBool,
}

impl LocalDateClock {
    pub fn new() -> Self {
        Self::reading(local_date, warn_on_stderr)
    }

    fn reading(read_local: fn() -> Option<Date>, warn: fn(&str)) -> Self {
        Self {
            read_local,
            warn,
            warned: AtomicBool::new(false),
        }
    }

    fn utc_fallback(&self) -> Date {
        if !self.warned.swap(true, Ordering::Relaxed) {
            (self.warn)("the local time zone could not be read; using today's UTC date");
        }
        OffsetDateTime::now_utc().date()
    }
}

impl Default for LocalDateClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for LocalDateClock {
    fn today(&self) -> Date {
        (self.read_local)().unwrap_or_else(|| self.utc_fallback())
    }
}

fn local_date() -> Option<Date> {
    // Where re-reading the zone is not known to be sound, the zone read at the first call stays.
    let _ = time::util::refresh_tz();
    let now = OffsetDateTime::now_utc();
    let offset = UtcOffset::local_offset_at(now).ok()?;
    now.checked_to_offset(offset).map(|local| local.date())
}

fn warn_on_stderr(message: &str) {
    eprintln!("rentbook: {message}");
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process::Command;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    use super::*;

    /// Set only in the child processes `matches_the_system_date_in_far_apart_zones` starts.
    const CHILD_FLAG: &str = "RENTBOOK_CLOCK_TEST_CHILD";

    /// Today's date as the OS `date` command prints it, `YYYY-MM-DD`, in the zone `tz` (or the
    /// inherited zone when `None`).
    fn system_date(tz: Option<&str>) -> String {
        let mut date = Command::new("date");
        date.arg("+%Y-%m-%d");
        if let Some(tz) = tz {
            date.env("TZ", tz);
        }
        let out = date.output().expect("run date");
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn iso(date: Date) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            date.year(),
            u8::from(date.month()),
            date.day()
        )
    }

    /// The clock's date in a spawned thread (so the process is multi-threaded) must be the OS
    /// date read just before or just after (the two differ only across midnight).
    fn assert_matches_system_date(tz: Option<&str>) {
        let before = system_date(tz);
        let today = thread::spawn(|| LocalDateClock::new().today())
            .join()
            .unwrap();
        let after = system_date(tz);
        let today = iso(today);
        assert!(
            today == before || today == after,
            "clock says {today}, the OS says {before} / {after} (TZ {tz:?})"
        );
    }

    #[test]
    fn reads_the_local_date_from_a_spawned_thread() {
        assert_matches_system_date(None);
    }

    /// Runs this test binary again with TZ set to zones 25 hours apart: at any moment at least one
    /// of them is on a different date from UTC, so a clock that ignored the offset would fail.
    #[test]
    fn matches_the_system_date_in_far_apart_zones() {
        if env::var_os(CHILD_FLAG).is_some() {
            return;
        }
        for tz in ["Pacific/Kiritimati", "Pacific/Pago_Pago", "Europe/Berlin"] {
            let out = Command::new(env::current_exe().unwrap())
                .args(["--exact", "clock::tests::child_matches_the_system_date"])
                .env(CHILD_FLAG, "1")
                .env("TZ", tz)
                .output()
                .expect("rerun the test binary");
            assert!(
                out.status.success(),
                "TZ {tz}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                String::from_utf8_lossy(&out.stdout).contains("1 passed"),
                "TZ {tz}: the child test did not run"
            );
        }
    }

    /// Does its check only in a child started by `matches_the_system_date_in_far_apart_zones`.
    #[test]
    fn child_matches_the_system_date() {
        if let Ok(tz) = env::var("TZ") {
            if env::var_os(CHILD_FLAG).is_some() {
                assert_matches_system_date(Some(&tz));
            }
        }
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

        let utc = OffsetDateTime::now_utc().date();
        assert_eq!(first, utc);
        assert_eq!(second, utc);
        assert_eq!(WARNINGS.load(Ordering::Relaxed), 1);
    }
}
