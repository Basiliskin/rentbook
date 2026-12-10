use time::Date;

use crate::shared::Money;

use super::BillingError;

/// Where Billing stands on a lease whose ledger has not been started yet: `Held` leases are
/// not billed until someone sets their tracking start; a `Pending` start and opening balance
/// are written to the ledger as its first entry on the lease's first post or payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseTracking {
    Held,
    Pending {
        tracking_start: Date,
        opening_balance: Money,
    },
}

impl LeaseTracking {
    /// The opening balance may be a debt, a credit or zero.
    pub fn pending(
        term_start: Date,
        tracking_start: Date,
        opening_balance: Money,
        today: Date,
    ) -> Result<Self, BillingError> {
        if tracking_start < term_start {
            return Err(BillingError::TrackingStartBeforeTermStart);
        }
        if tracking_start > today {
            return Err(BillingError::TrackingStartInFuture);
        }
        Ok(Self::Pending {
            tracking_start,
            opening_balance,
        })
    }
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::shared::Currency;

    fn shekels(minor: i64) -> Money {
        let ils = Currency::new("ILS").unwrap();
        Money::new(minor, ils, ils).unwrap()
    }

    const TERM_START: Date = date!(2026 - 03 - 01);
    const TODAY: Date = date!(2026 - 12 - 10);

    #[test]
    fn tracking_start_on_term_start_or_today_is_accepted() {
        for start in [TERM_START, TODAY] {
            assert_eq!(
                LeaseTracking::pending(TERM_START, start, shekels(0), TODAY),
                Ok(LeaseTracking::Pending {
                    tracking_start: start,
                    opening_balance: shekels(0),
                })
            );
        }
    }

    #[test]
    fn tracking_start_outside_term_start_to_today_is_refused() {
        assert_eq!(
            LeaseTracking::pending(TERM_START, date!(2026 - 02 - 28), shekels(0), TODAY),
            Err(BillingError::TrackingStartBeforeTermStart)
        );
        assert_eq!(
            LeaseTracking::pending(TERM_START, date!(2026 - 12 - 11), shekels(0), TODAY),
            Err(BillingError::TrackingStartInFuture)
        );
    }

    #[test]
    fn opening_balance_may_be_a_debt_a_credit_or_zero() {
        for minor in [120_000, -50_000, 0] {
            assert!(LeaseTracking::pending(TERM_START, TODAY, shekels(minor), TODAY).is_ok());
        }
    }
}
