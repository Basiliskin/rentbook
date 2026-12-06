use time::Date;

/// The only way domain code learns what day it is; callers inject the implementation.
pub trait Clock {
    fn today(&self) -> Date;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock {
    today: Date,
}

impl FixedClock {
    pub fn new(today: Date) -> Self {
        Self { today }
    }
}

impl Clock for FixedClock {
    fn today(&self) -> Date {
        self.today
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn fixed_clock_returns_the_date_it_was_built_with() {
        let clock: Box<dyn Clock> = Box::new(FixedClock::new(date!(2026 - 02 - 28)));
        assert_eq!(clock.today(), date!(2026 - 02 - 28));
    }

    #[test]
    fn clock_works_through_a_trait_object_reference() {
        fn period_start(clock: &dyn Clock) -> Date {
            clock.today().replace_day(1).unwrap()
        }
        assert_eq!(
            period_start(&FixedClock::new(date!(2026 - 07 - 19))),
            date!(2026 - 07 - 01)
        );
    }
}
