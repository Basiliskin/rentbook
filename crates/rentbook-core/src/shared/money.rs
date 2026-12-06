use std::fmt;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Currency([u8; 3]);

impl Currency {
    /// Accepts a three-letter uppercase ISO 4217 style code such as `ILS`.
    pub fn new(code: &str) -> Result<Self, MoneyError> {
        match code.as_bytes() {
            &[a, b, c] if [a, b, c].iter().all(u8::is_ascii_uppercase) => Ok(Self([a, b, c])),
            _ => Err(MoneyError::InvalidCurrency(code.to_owned())),
        }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MoneyError {
    #[error("currency {found} does not match {expected}")]
    CurrencyMismatch { expected: Currency, found: Currency },
    #[error("amount is out of range")]
    Overflow,
    #[error("invalid currency code {0:?}")]
    InvalidCurrency(String),
}

/// An exact amount in integer minor units (e.g. agorot) of one currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    minor: i64,
    currency: Currency,
}

impl Money {
    /// Builds an amount, refusing any currency other than the installation's (INV-B5).
    pub fn new(minor: i64, currency: Currency, installation: Currency) -> Result<Self, MoneyError> {
        if currency != installation {
            return Err(MoneyError::CurrencyMismatch {
                expected: installation,
                found: currency,
            });
        }
        Ok(Self { minor, currency })
    }

    pub fn zero(installation: Currency) -> Self {
        Self {
            minor: 0,
            currency: installation,
        }
    }

    pub fn minor(&self) -> i64 {
        self.minor
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    pub fn checked_add(self, other: Money) -> Result<Money, MoneyError> {
        self.same_currency(other)?;
        self.with_minor(self.minor.checked_add(other.minor))
    }

    pub fn checked_sub(self, other: Money) -> Result<Money, MoneyError> {
        self.same_currency(other)?;
        self.with_minor(self.minor.checked_sub(other.minor))
    }

    pub fn checked_neg(self) -> Result<Money, MoneyError> {
        self.with_minor(self.minor.checked_neg())
    }

    pub fn is_positive(&self) -> bool {
        self.minor > 0
    }

    pub fn is_zero(&self) -> bool {
        self.minor == 0
    }

    pub fn is_negative(&self) -> bool {
        self.minor < 0
    }

    fn same_currency(&self, other: Money) -> Result<(), MoneyError> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(MoneyError::CurrencyMismatch {
                expected: self.currency,
                found: other.currency,
            })
        }
    }

    fn with_minor(self, minor: Option<i64>) -> Result<Money, MoneyError> {
        minor
            .map(|minor| Money { minor, ..self })
            .ok_or(MoneyError::Overflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn usd() -> Currency {
        Currency::new("USD").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn mismatch() -> MoneyError {
        MoneyError::CurrencyMismatch {
            expected: ils(),
            found: usd(),
        }
    }

    #[test]
    fn inv_b5_money_rejects_foreign_currency() {
        assert_eq!(Money::new(100, usd(), ils()), Err(mismatch()));
        assert_eq!(Money::new(100, ils(), ils()).map(|m| m.minor()), Ok(100));
    }

    #[test]
    fn inv_b5_mixed_currency_arithmetic_rejected() {
        let dollars = Money::new(100, usd(), usd()).unwrap();
        assert_eq!(shekels(100).checked_add(dollars), Err(mismatch()));
        assert_eq!(shekels(100).checked_sub(dollars), Err(mismatch()));
    }

    #[test]
    fn currency_code_must_be_three_uppercase_letters() {
        for bad in ["", "IL", "ILSS", "ils", "I1S", "₪"] {
            assert!(Currency::new(bad).is_err(), "{bad:?} accepted");
        }
        assert_eq!(ils().to_string(), "ILS");
    }

    #[test]
    fn checked_add_overflow_is_an_error() {
        assert_eq!(
            shekels(i64::MAX).checked_add(shekels(1)),
            Err(MoneyError::Overflow)
        );
    }

    #[test]
    fn checked_sub_overflow_is_an_error() {
        assert_eq!(
            shekels(i64::MIN).checked_sub(shekels(1)),
            Err(MoneyError::Overflow)
        );
    }

    #[test]
    fn negating_i64_min_is_an_error() {
        assert_eq!(shekels(i64::MIN).checked_neg(), Err(MoneyError::Overflow));
        assert_eq!(shekels(-5).checked_neg(), Ok(shekels(5)));
    }

    #[test]
    fn arithmetic_keeps_the_currency() {
        assert_eq!(shekels(250).checked_add(shekels(50)), Ok(shekels(300)));
        assert_eq!(shekels(250).checked_sub(shekels(300)), Ok(shekels(-50)));
        assert_eq!(Money::zero(ils()), shekels(0));
    }

    #[test]
    fn sign_helpers_cover_zero_positive_and_negative() {
        assert!(shekels(0).is_zero());
        assert!(!shekels(0).is_positive());
        assert!(!shekels(0).is_negative());

        assert!(shekels(-1).is_negative());
        assert!(!shekels(-1).is_positive());
        assert!(!shekels(-1).is_zero());

        assert!(shekels(1).is_positive());
        assert!(!shekels(1).is_negative());
        assert!(!shekels(1).is_zero());
    }

    proptest! {
        #[test]
        fn inv_b5_prop_mixed_currency_always_rejected(a: i64, b: i64) {
            let foreign = Money::new(b, usd(), usd()).unwrap();
            prop_assert_eq!(shekels(a).checked_add(foreign), Err(mismatch()));
            prop_assert_eq!(shekels(a).checked_sub(foreign), Err(mismatch()));
        }

        #[test]
        fn add_then_sub_round_trips_or_reports_overflow(a: i64, b: i64) {
            match shekels(a).checked_add(shekels(b)) {
                Ok(sum) => prop_assert_eq!(sum.checked_sub(shekels(b)), Ok(shekels(a))),
                Err(e) => {
                    prop_assert_eq!(e, MoneyError::Overflow);
                    prop_assert!(a.checked_add(b).is_none());
                }
            }
        }
    }
}
