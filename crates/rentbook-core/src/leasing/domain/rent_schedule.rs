use crate::shared::{Currency, Money, RentPeriod};

use super::errors::{InconsistentParts, LeasingError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RentScheduleEntry {
    effective_from: RentPeriod,
    amount: Money,
}

impl RentScheduleEntry {
    pub fn effective_from(&self) -> RentPeriod {
        self.effective_from
    }

    pub fn amount(&self) -> Money {
        self.amount
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RentChanged {
    pub effective_from: RentPeriod,
    pub amount: Money,
}

/// The rent a lease charges over time: append-only, ordered by `effective_from`,
/// starting at the period of the lease term's start (INV-L6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RentSchedule {
    entries: Vec<RentScheduleEntry>,
}

impl RentSchedule {
    pub fn new(start_period: RentPeriod, amount: Money) -> Result<Self, LeasingError> {
        ensure_positive(amount)?;
        Ok(Self {
            entries: vec![RentScheduleEntry {
                effective_from: start_period,
                amount,
            }],
        })
    }

    /// Rebuilds a stored schedule as it was, without re-applying the rules `change_rent`
    /// enforces at the time of a change (such as the retroactive-change check).
    pub fn restore(entries: Vec<(RentPeriod, Money)>) -> Result<Self, LeasingError> {
        let Some(&(_, first_amount)) = entries.first() else {
            return Err(LeasingError::InconsistentParts(
                InconsistentParts::EmptyRentSchedule,
            ));
        };
        let currency = first_amount.currency();
        for &(_, amount) in &entries {
            ensure_positive(amount)?;
            if amount.currency() != currency {
                return Err(LeasingError::RentCurrencyMismatch {
                    expected: currency,
                    found: amount.currency(),
                });
            }
        }
        for pair in entries.windows(2) {
            let (latest, effective_from) = (pair[0].0, pair[1].0);
            if effective_from <= latest {
                return Err(LeasingError::RentChangeNotAfterLatest {
                    effective_from,
                    latest,
                });
            }
        }
        Ok(Self {
            entries: entries
                .into_iter()
                .map(|(effective_from, amount)| RentScheduleEntry {
                    effective_from,
                    amount,
                })
                .collect(),
        })
    }

    pub fn entries(&self) -> &[RentScheduleEntry] {
        &self.entries
    }

    pub fn currency(&self) -> Currency {
        self.entries[0].amount.currency()
    }

    pub fn rent_for(&self, period: RentPeriod) -> Option<Money> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.effective_from <= period)
            .map(|entry| entry.amount)
    }

    /// `first_unposted_period` is the earliest period with no RentCharge posted yet; the
    /// caller supplies it so Leasing never reads Billing.
    pub fn change_rent(
        &mut self,
        effective_from: RentPeriod,
        amount: Money,
        first_unposted_period: RentPeriod,
    ) -> Result<RentChanged, LeasingError> {
        ensure_positive(amount)?;
        if amount.currency() != self.currency() {
            return Err(LeasingError::RentCurrencyMismatch {
                expected: self.currency(),
                found: amount.currency(),
            });
        }
        if effective_from < first_unposted_period {
            return Err(LeasingError::RetroactiveRentChange {
                effective_from,
                first_unposted: first_unposted_period,
            });
        }
        let latest = self.entries[self.entries.len() - 1].effective_from;
        if effective_from <= latest {
            return Err(LeasingError::RentChangeNotAfterLatest {
                effective_from,
                latest,
            });
        }
        self.entries.push(RentScheduleEntry {
            effective_from,
            amount,
        });
        Ok(RentChanged {
            effective_from,
            amount,
        })
    }
}

fn ensure_positive(amount: Money) -> Result<(), LeasingError> {
    if amount.is_positive() {
        Ok(())
    } else {
        Err(LeasingError::NonPositiveRent(amount))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    fn schedule_from(start: &str, minor: i64) -> RentSchedule {
        RentSchedule::new(period(start), shekels(minor)).unwrap()
    }

    fn entry_count(schedule: &RentSchedule) -> usize {
        schedule.entries().len()
    }

    #[test]
    fn inv_l4_rent_amount_must_be_positive() {
        for minor in [0, -1] {
            assert_eq!(
                RentSchedule::new(period("2026-01"), shekels(minor)),
                Err(LeasingError::NonPositiveRent(shekels(minor)))
            );

            let mut schedule = schedule_from("2026-01", 450_000);
            assert_eq!(
                schedule.change_rent(period("2026-06"), shekels(minor), period("2026-03")),
                Err(LeasingError::NonPositiveRent(shekels(minor)))
            );
            assert_eq!(entry_count(&schedule), 1);
        }
    }

    #[test]
    fn inv_l4_rent_change_in_foreign_currency_rejected() {
        let usd = Currency::new("USD").unwrap();
        let dollars = Money::new(120_000, usd, usd).unwrap();
        let mut schedule = schedule_from("2026-01", 450_000);

        assert_eq!(
            schedule.change_rent(period("2026-06"), dollars, period("2026-03")),
            Err(LeasingError::RentCurrencyMismatch {
                expected: ils(),
                found: usd,
            })
        );
        assert_eq!(entry_count(&schedule), 1);
    }

    #[test]
    fn inv_l6_first_entry_is_term_start_period() {
        let schedule = schedule_from("2026-03", 450_000);
        let start = period("2026-03");

        let first = schedule.entries()[0];
        assert_eq!(first.effective_from(), start);
        assert_eq!(first.amount(), shekels(450_000));
        assert_eq!(schedule.rent_for(start), Some(shekels(450_000)));
        assert_eq!(schedule.rent_for(start.prev().unwrap()), None);
    }

    #[test]
    fn inv_l6_schedule_append_only_and_ordered() {
        let mut schedule = schedule_from("2026-01", 450_000);
        schedule
            .change_rent(period("2026-07"), shekels(470_000), period("2026-02"))
            .unwrap();

        assert_eq!(
            schedule.change_rent(period("2026-07"), shekels(490_000), period("2026-02")),
            Err(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-07"),
                latest: period("2026-07"),
            })
        );
        assert_eq!(
            schedule.change_rent(period("2026-05"), shekels(490_000), period("2026-02")),
            Err(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-05"),
                latest: period("2026-07"),
            })
        );

        let starts: Vec<_> = schedule
            .entries()
            .iter()
            .map(|e| e.effective_from())
            .collect();
        assert_eq!(starts, vec![period("2026-01"), period("2026-07")]);
        assert_eq!(schedule.rent_for(period("2026-07")), Some(shekels(470_000)));
    }

    #[test]
    fn change_rent_applies_from_effective_period() {
        let mut schedule = schedule_from("2026-01", 450_000);
        let effective_from = period("2026-05");

        let event = schedule
            .change_rent(effective_from, shekels(480_000), period("2026-04"))
            .unwrap();

        assert_eq!(
            event,
            RentChanged {
                effective_from,
                amount: shekels(480_000),
            }
        );
        assert_eq!(
            schedule.rent_for(effective_from.prev().unwrap()),
            Some(shekels(450_000))
        );
        assert_eq!(schedule.rent_for(effective_from), Some(shekels(480_000)));
        assert_eq!(schedule.rent_for(period("2026-11")), Some(shekels(480_000)));
    }

    #[test]
    fn change_rent_retroactive_rejected() {
        let mut schedule = schedule_from("2026-01", 450_000);
        let first_unposted = period("2026-04");
        let one_before = first_unposted.prev().unwrap();

        assert_eq!(
            schedule.change_rent(one_before, shekels(480_000), first_unposted),
            Err(LeasingError::RetroactiveRentChange {
                effective_from: one_before,
                first_unposted,
            })
        );
        assert_eq!(entry_count(&schedule), 1);
        assert_eq!(schedule.rent_for(one_before), Some(shekels(450_000)));
    }

    #[test]
    fn change_rent_in_first_unposted_period_accepted() {
        let mut schedule = schedule_from("2026-01", 450_000);
        let first_unposted = period("2026-04");

        assert!(schedule
            .change_rent(first_unposted, shekels(480_000), first_unposted)
            .is_ok());
        assert_eq!(entry_count(&schedule), 2);
        assert_eq!(schedule.rent_for(first_unposted), Some(shekels(480_000)));
    }

    #[test]
    fn rent_for_picks_the_latest_entry_in_effect() {
        let mut schedule = schedule_from("2026-01", 450_000);
        schedule
            .change_rent(period("2026-04"), shekels(460_000), period("2026-02"))
            .unwrap();
        schedule
            .change_rent(period("2026-09"), shekels(470_000), period("2026-05"))
            .unwrap();

        for (month, expected) in [
            ("2026-01", 450_000),
            ("2026-03", 450_000),
            ("2026-04", 460_000),
            ("2026-08", 460_000),
            ("2026-09", 470_000),
            ("2027-02", 470_000),
        ] {
            assert_eq!(
                schedule.rent_for(period(month)),
                Some(shekels(expected)),
                "{month}"
            );
        }
    }

    #[test]
    fn restore_rebuilds_a_schedule_without_reapplying_the_retroactive_rule() {
        let mut schedule = schedule_from("2026-01", 450_000);
        schedule
            .change_rent(period("2026-04"), shekels(460_000), period("2026-02"))
            .unwrap();
        let stored = schedule
            .entries()
            .iter()
            .map(|entry| (entry.effective_from(), entry.amount()))
            .collect();

        assert_eq!(RentSchedule::restore(stored), Ok(schedule));
    }

    #[test]
    fn inv_l6_restore_rejects_an_empty_schedule() {
        assert_eq!(
            RentSchedule::restore(Vec::new()),
            Err(LeasingError::InconsistentParts(
                InconsistentParts::EmptyRentSchedule
            ))
        );
    }

    #[test]
    fn inv_l6_restore_rejects_an_unsorted_schedule() {
        assert_eq!(
            RentSchedule::restore(vec![
                (period("2026-03"), shekels(450_000)),
                (period("2026-02"), shekels(460_000)),
            ]),
            Err(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-02"),
                latest: period("2026-03"),
            })
        );
    }

    #[test]
    fn inv_l6_restore_rejects_a_duplicate_period() {
        assert_eq!(
            RentSchedule::restore(vec![
                (period("2026-03"), shekels(450_000)),
                (period("2026-03"), shekels(460_000)),
            ]),
            Err(LeasingError::RentChangeNotAfterLatest {
                effective_from: period("2026-03"),
                latest: period("2026-03"),
            })
        );
    }

    #[test]
    fn inv_l6_restore_rejects_a_zero_amount() {
        assert_eq!(
            RentSchedule::restore(vec![
                (period("2026-03"), shekels(450_000)),
                (period("2026-05"), shekels(0)),
            ]),
            Err(LeasingError::NonPositiveRent(shekels(0)))
        );
    }

    #[test]
    fn inv_l6_restore_rejects_mixed_currencies() {
        let usd = Currency::new("USD").unwrap();
        let dollars = Money::new(120_000, usd, usd).unwrap();
        assert_eq!(
            RentSchedule::restore(vec![
                (period("2026-03"), shekels(450_000)),
                (period("2026-05"), dollars),
            ]),
            Err(LeasingError::RentCurrencyMismatch {
                expected: ils(),
                found: usd,
            })
        );
    }

    proptest! {
        #[test]
        fn rent_for_matches_the_latest_accepted_change(
            steps in prop::collection::vec((0u8..4, 1i64..1_000_000), 1..8),
            probe in 0u8..48,
        ) {
            let start = period("2026-01");
            let mut schedule = RentSchedule::new(start, shekels(100_000)).unwrap();
            let mut expected = vec![(start, shekels(100_000))];
            let mut effective_from = start;

            for (gap, minor) in steps {
                for _ in 0..gap {
                    effective_from = effective_from.next().unwrap();
                }
                let before = entry_count(&schedule);
                let result = schedule.change_rent(effective_from, shekels(minor), start);
                if gap == 0 {
                    prop_assert!(result.is_err());
                    prop_assert_eq!(entry_count(&schedule), before);
                } else {
                    prop_assert!(result.is_ok());
                    expected.push((effective_from, shekels(minor)));
                }
            }

            let mut target = start;
            for _ in 0..probe {
                target = target.next().unwrap();
            }
            let want = expected
                .iter()
                .take_while(|(from, _)| *from <= target)
                .last()
                .map(|(_, amount)| *amount);
            prop_assert_eq!(schedule.rent_for(target), want);
        }
    }
}
