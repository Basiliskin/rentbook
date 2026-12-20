use std::collections::HashSet;

use time::Date;

use crate::shared::{Currency, LeaseId, Money};

use super::errors::{DepositError, InconsistentDepositParts};

/// Numbers the entries of one DepositAccount, from 1, in the order they were recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepositEntryId(u64);

impl DepositEntryId {
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn raw(&self) -> u64 {
        self.0
    }
}

/// Deposit money the landlord received for a lease, in full or in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepositHold {
    pub id: DepositEntryId,
    pub amount: Money,
    pub received_on: Date,
}

/// Undoes a DepositHold recorded by mistake. The Hold itself stays in the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepositHoldReversal {
    pub id: DepositEntryId,
    pub reverses: DepositEntryId,
    pub on: Date,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepositEntry {
    DepositHold(DepositHold),
    DepositHoldReversal(DepositHoldReversal),
}

impl DepositEntry {
    pub fn id(&self) -> DepositEntryId {
        match self {
            Self::DepositHold(hold) => hold.id,
            Self::DepositHoldReversal(reversal) => reversal.id,
        }
    }
}

/// Every value of a stored DepositAccount, as `DepositAccount::restore` takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepositAccountParts {
    pub lease_id: LeaseId,
    pub currency: Currency,
    pub entries: Vec<DepositEntry>,
}

/// The append-only record of the deposit money held for one lease. It is never rent income
/// and never touches the lease's ledger. A mistake is undone by appending a reversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepositAccount {
    lease_id: LeaseId,
    currency: Currency,
    entries: Vec<DepositEntry>,
}

impl DepositAccount {
    pub fn new(lease_id: LeaseId, currency: Currency) -> Self {
        Self {
            lease_id,
            currency,
            entries: Vec::new(),
        }
    }

    /// Rebuilds a stored account, re-checking only the account's own rules. The agreed-deposit
    /// cap is not re-checked here: it is enforced when a Hold is recorded, and a stored account
    /// must always open so a mistaken Hold can still be undone.
    pub fn restore(parts: DepositAccountParts) -> Result<Self, DepositError> {
        let mut holds = HashSet::new();
        let mut reversed = HashSet::new();
        for (position, entry) in parts.entries.iter().enumerate() {
            let expected = DepositEntryId::from_raw(position as u64 + 1);
            if entry.id() != expected {
                return Err(inconsistent(
                    InconsistentDepositParts::EntryIdOutOfSequence { position },
                ));
            }
            match entry {
                DepositEntry::DepositHold(hold) => {
                    if hold.amount.currency() != parts.currency {
                        return Err(inconsistent(
                            InconsistentDepositParts::HoldInOtherCurrency { position },
                        ));
                    }
                    if !hold.amount.is_positive() {
                        return Err(inconsistent(InconsistentDepositParts::NonPositiveHold {
                            position,
                        }));
                    }
                    holds.insert(hold.id);
                }
                DepositEntry::DepositHoldReversal(reversal) => {
                    if !holds.contains(&reversal.reverses) {
                        return Err(inconsistent(
                            InconsistentDepositParts::ReversalOfNoEarlierHold { position },
                        ));
                    }
                    if !reversed.insert(reversal.reverses) {
                        return Err(inconsistent(InconsistentDepositParts::HoldReversedTwice {
                            position,
                        }));
                    }
                }
            }
        }
        let account = Self {
            lease_id: parts.lease_id,
            currency: parts.currency,
            entries: parts.entries,
        };
        account.held()?;
        Ok(account)
    }

    pub fn to_parts(&self) -> DepositAccountParts {
        DepositAccountParts {
            lease_id: self.lease_id,
            currency: self.currency,
            entries: self.entries.clone(),
        }
    }

    pub fn lease_id(&self) -> LeaseId {
        self.lease_id
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    pub fn entries(&self) -> &[DepositEntry] {
        &self.entries
    }

    pub fn is_reversed(&self, hold_id: DepositEntryId) -> bool {
        self.entries.iter().any(|entry| {
            matches!(entry, DepositEntry::DepositHoldReversal(reversal) if reversal.reverses == hold_id)
        })
    }

    /// The deposit money held now: every Hold that has not been reversed (INV-B6: never below 0).
    pub fn held(&self) -> Result<Money, DepositError> {
        self.entries
            .iter()
            .filter_map(|entry| match entry {
                DepositEntry::DepositHold(hold) if !self.is_reversed(hold.id) => Some(hold.amount),
                _ => None,
            })
            .try_fold(Money::zero(self.currency), Money::checked_add)
            .map_err(DepositError::from)
    }

    /// The part of the agreed deposit not received yet.
    pub fn still_to_come(&self, agreed: Money) -> Result<Money, DepositError> {
        Ok(agreed.checked_sub(self.held()?)?)
    }

    /// Records deposit money received. `draft` says whether the lease is still a Draft, and
    /// `today` comes from the caller's Clock.
    pub fn record_hold(
        &mut self,
        agreed: Money,
        draft: bool,
        amount: Money,
        received_on: Date,
        today: Date,
    ) -> Result<DepositEntryId, DepositError> {
        if draft {
            return Err(DepositError::HoldOnDraftLease);
        }
        if !amount.is_positive() {
            return Err(DepositError::NonPositiveHold);
        }
        if amount.currency() != agreed.currency() {
            return Err(DepositError::HoldCurrencyDiffersFromAgreed);
        }
        if received_on > today {
            return Err(DepositError::HoldReceivedInFuture);
        }
        if amount.minor() > self.still_to_come(agreed)?.minor() {
            return Err(DepositError::HoldExceedsAgreed);
        }
        let id = self.next_id();
        self.entries.push(DepositEntry::DepositHold(DepositHold {
            id,
            amount,
            received_on,
        }));
        Ok(id)
    }

    /// Undoes a mistaken Hold by appending its reversal. A Hold is reversed at most once and a
    /// reversal is never reversed.
    pub fn reverse_hold(
        &mut self,
        hold_id: DepositEntryId,
        on: Date,
    ) -> Result<DepositEntryId, DepositError> {
        let target = self
            .entries
            .iter()
            .find(|entry| entry.id() == hold_id)
            .ok_or(DepositError::UnknownDepositEntry)?;
        if matches!(target, DepositEntry::DepositHoldReversal(_)) {
            return Err(DepositError::CannotReverseDepositReversal);
        }
        if self.is_reversed(hold_id) {
            return Err(DepositError::DepositHoldAlreadyReversed);
        }
        let id = self.next_id();
        self.entries
            .push(DepositEntry::DepositHoldReversal(DepositHoldReversal {
                id,
                reverses: hold_id,
                on,
            }));
        Ok(id)
    }

    fn next_id(&self) -> DepositEntryId {
        DepositEntryId::from_raw(self.entries.len() as u64 + 1)
    }
}

fn inconsistent(reason: InconsistentDepositParts) -> DepositError {
    DepositError::InconsistentParts(reason)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::shared::MoneyError;

    const TODAY: Date = date!(2026 - 12 - 10);
    const SIGNED: bool = false;
    const DRAFT: bool = true;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn dollars(minor: i64) -> Money {
        let usd = Currency::new("USD").unwrap();
        Money::new(minor, usd, usd).unwrap()
    }

    fn account() -> DepositAccount {
        DepositAccount::new(LeaseId::from_raw(7), ils())
    }

    fn hold(account: &mut DepositAccount, agreed: i64, amount: i64) -> DepositEntryId {
        account
            .record_hold(shekels(agreed), SIGNED, shekels(amount), TODAY, TODAY)
            .unwrap()
    }

    fn id(raw: u64) -> DepositEntryId {
        DepositEntryId::from_raw(raw)
    }

    fn stored_hold(raw: u64, amount: i64) -> DepositEntry {
        DepositEntry::DepositHold(DepositHold {
            id: id(raw),
            amount: shekels(amount),
            received_on: TODAY,
        })
    }

    fn stored_reversal(raw: u64, reverses: u64) -> DepositEntry {
        DepositEntry::DepositHoldReversal(DepositHoldReversal {
            id: id(raw),
            reverses: id(reverses),
            on: TODAY,
        })
    }

    fn restore(entries: Vec<DepositEntry>) -> Result<DepositAccount, DepositError> {
        DepositAccount::restore(DepositAccountParts {
            lease_id: LeaseId::from_raw(7),
            currency: ils(),
            entries,
        })
    }

    #[test]
    fn a_new_account_holds_nothing_and_the_whole_agreed_deposit_is_still_to_come() {
        let account = account();
        assert_eq!(account.held(), Ok(shekels(0)));
        assert_eq!(
            account.still_to_come(shekels(500_000)),
            Ok(shekels(500_000))
        );
    }

    #[test]
    fn holds_add_up_and_still_to_come_is_the_rest_of_the_agreed_deposit() {
        let mut account = account();
        hold(&mut account, 500_000, 200_000);
        hold(&mut account, 500_000, 100_000);
        assert_eq!(account.held(), Ok(shekels(300_000)));
        assert_eq!(
            account.still_to_come(shekels(500_000)),
            Ok(shekels(200_000))
        );
    }

    #[test]
    fn inv_b15_a_hold_of_exactly_what_is_still_to_come_is_accepted() {
        let mut account = account();
        hold(&mut account, 500_000, 200_000);
        assert_eq!(
            account.record_hold(shekels(500_000), SIGNED, shekels(300_000), TODAY, TODAY),
            Ok(id(2))
        );
        assert_eq!(account.held(), Ok(shekels(500_000)));
        assert_eq!(account.still_to_come(shekels(500_000)), Ok(shekels(0)));
    }

    #[test]
    fn inv_b15_a_hold_one_minor_unit_over_what_is_still_to_come_is_refused() {
        let mut account = account();
        hold(&mut account, 500_000, 200_000);
        assert_eq!(
            account.record_hold(shekels(500_000), SIGNED, shekels(300_001), TODAY, TODAY),
            Err(DepositError::HoldExceedsAgreed)
        );
        assert_eq!(account.entries().len(), 1);
    }

    #[test]
    fn inv_b15_every_hold_is_refused_when_the_agreed_deposit_is_zero() {
        let mut account = account();
        assert_eq!(
            account.record_hold(shekels(0), SIGNED, shekels(1), TODAY, TODAY),
            Err(DepositError::HoldExceedsAgreed)
        );
        assert!(account.entries().is_empty());
    }

    #[test]
    fn inv_b15_a_reversed_hold_releases_its_amount_for_a_new_hold() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 500_000);
        account.reverse_hold(first, TODAY).unwrap();
        assert_eq!(
            account.record_hold(shekels(500_000), SIGNED, shekels(500_000), TODAY, TODAY),
            Ok(id(3))
        );
        assert_eq!(account.held(), Ok(shekels(500_000)));
    }

    #[test]
    fn inv_b16_a_hold_of_zero_or_less_is_refused() {
        let mut account = account();
        for amount in [0, -1, -100_000] {
            assert_eq!(
                account.record_hold(shekels(500_000), SIGNED, shekels(amount), TODAY, TODAY),
                Err(DepositError::NonPositiveHold)
            );
        }
        assert!(account.entries().is_empty());
    }

    #[test]
    fn inv_b16_a_hold_in_another_currency_than_the_agreed_deposit_is_refused() {
        let mut account = account();
        assert_eq!(
            account.record_hold(shekels(500_000), SIGNED, dollars(100), TODAY, TODAY),
            Err(DepositError::HoldCurrencyDiffersFromAgreed)
        );
        assert!(account.entries().is_empty());
    }

    #[test]
    fn inv_b17_a_hold_on_a_draft_lease_is_refused() {
        let mut account = account();
        assert_eq!(
            account.record_hold(shekels(500_000), DRAFT, shekels(100_000), TODAY, TODAY),
            Err(DepositError::HoldOnDraftLease)
        );
        assert!(account.entries().is_empty());
    }

    #[test]
    fn inv_b17_a_hold_on_a_lease_past_draft_is_accepted() {
        let mut account = account();
        assert_eq!(
            account.record_hold(shekels(500_000), SIGNED, shekels(100_000), TODAY, TODAY),
            Ok(id(1))
        );
    }

    #[test]
    fn inv_b19_a_hold_received_today_or_earlier_is_accepted() {
        let mut account = account();
        for received_on in [TODAY, date!(2025 - 01 - 31)] {
            assert!(account
                .record_hold(shekels(500_000), SIGNED, shekels(1_000), received_on, TODAY)
                .is_ok());
        }
    }

    #[test]
    fn inv_b19_a_hold_received_after_today_is_refused() {
        let mut account = account();
        assert_eq!(
            account.record_hold(
                shekels(500_000),
                SIGNED,
                shekels(1_000),
                date!(2026 - 12 - 11),
                TODAY
            ),
            Err(DepositError::HoldReceivedInFuture)
        );
        assert!(account.entries().is_empty());
    }

    #[test]
    fn each_hold_refusal_has_its_own_error() {
        let refusals = [
            DepositError::HoldOnDraftLease,
            DepositError::NonPositiveHold,
            DepositError::HoldCurrencyDiffersFromAgreed,
            DepositError::HoldReceivedInFuture,
            DepositError::HoldExceedsAgreed,
        ];
        let distinct: HashSet<String> = refusals.iter().map(|e| format!("{e:?}")).collect();
        assert_eq!(distinct.len(), refusals.len());
    }

    #[test]
    fn inv_b18_reversing_a_hold_appends_a_reversal_and_keeps_the_hold() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 200_000);
        let original = account.entries()[0];

        assert_eq!(account.reverse_hold(first, TODAY), Ok(id(2)));

        assert_eq!(account.entries().len(), 2);
        assert_eq!(account.entries()[0], original);
        assert_eq!(
            account.entries()[1],
            DepositEntry::DepositHoldReversal(DepositHoldReversal {
                id: id(2),
                reverses: first,
                on: TODAY,
            })
        );
        assert_eq!(account.held(), Ok(shekels(0)));
    }

    #[test]
    fn inv_b18_a_hold_is_reversed_only_once() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 200_000);
        account.reverse_hold(first, TODAY).unwrap();
        assert_eq!(
            account.reverse_hold(first, TODAY),
            Err(DepositError::DepositHoldAlreadyReversed)
        );
        assert_eq!(account.entries().len(), 2);
    }

    #[test]
    fn inv_b18_an_earlier_hold_is_still_reversible_after_a_later_one_was_reversed() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 100_000);
        let second = hold(&mut account, 500_000, 100_000);
        account.reverse_hold(second, TODAY).unwrap();
        assert_eq!(account.reverse_hold(first, TODAY), Ok(id(4)));
        assert_eq!(
            account.reverse_hold(second, TODAY),
            Err(DepositError::DepositHoldAlreadyReversed)
        );
        assert_eq!(account.held(), Ok(shekels(0)));
    }

    #[test]
    fn inv_b18_a_reversal_is_never_reversed() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 200_000);
        let reversal = account.reverse_hold(first, TODAY).unwrap();
        assert_eq!(
            account.reverse_hold(reversal, TODAY),
            Err(DepositError::CannotReverseDepositReversal)
        );
        assert_eq!(account.entries().len(), 2);
    }

    #[test]
    fn reversing_an_unknown_entry_is_refused() {
        let mut account = account();
        hold(&mut account, 500_000, 200_000);
        assert_eq!(
            account.reverse_hold(id(9), TODAY),
            Err(DepositError::UnknownDepositEntry)
        );
        assert_eq!(account.entries().len(), 1);
    }

    #[test]
    fn inv_b6_held_never_drops_below_zero_after_reversals() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 300_000);
        let second = hold(&mut account, 500_000, 200_000);
        for target in [first, second, first, second] {
            let _ = account.reverse_hold(target, TODAY);
            assert!(!account.held().unwrap().is_negative());
        }
        assert_eq!(account.held(), Ok(shekels(0)));
    }

    #[test]
    fn inv_b6_restore_refuses_a_stored_hold_of_zero_or_less() {
        assert_eq!(
            restore(vec![stored_hold(1, 100), stored_hold(2, -100)]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::NonPositiveHold { position: 1 }
            ))
        );
    }

    #[test]
    fn restore_gives_back_the_account_it_was_saved_from() {
        let mut account = account();
        let first = hold(&mut account, 500_000, 200_000);
        hold(&mut account, 500_000, 100_000);
        account.reverse_hold(first, TODAY).unwrap();
        assert_eq!(DepositAccount::restore(account.to_parts()), Ok(account));
    }

    #[test]
    fn restore_accepts_holds_above_a_smaller_agreed_deposit() {
        let account = restore(vec![stored_hold(1, 400_000), stored_hold(2, 400_000)]).unwrap();
        assert_eq!(account.held(), Ok(shekels(800_000)));
        assert_eq!(
            account.still_to_come(shekels(500_000)),
            Ok(shekels(-300_000))
        );
    }

    #[test]
    fn restore_refuses_a_reversal_naming_an_unknown_entry() {
        assert_eq!(
            restore(vec![stored_hold(1, 100), stored_reversal(2, 5)]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::ReversalOfNoEarlierHold { position: 1 }
            ))
        );
    }

    #[test]
    fn restore_refuses_a_reversal_naming_another_reversal() {
        assert_eq!(
            restore(vec![
                stored_hold(1, 100),
                stored_reversal(2, 1),
                stored_reversal(3, 2)
            ]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::ReversalOfNoEarlierHold { position: 2 }
            ))
        );
    }

    #[test]
    fn restore_refuses_two_reversals_of_one_hold() {
        assert_eq!(
            restore(vec![
                stored_hold(1, 100),
                stored_reversal(2, 1),
                stored_reversal(3, 1)
            ]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::HoldReversedTwice { position: 2 }
            ))
        );
    }

    #[test]
    fn restore_refuses_duplicate_entry_ids() {
        assert_eq!(
            restore(vec![stored_hold(1, 100), stored_hold(1, 200)]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::EntryIdOutOfSequence { position: 1 }
            ))
        );
    }

    #[test]
    fn restore_refuses_a_hold_in_another_currency() {
        let stored = DepositEntry::DepositHold(DepositHold {
            id: id(1),
            amount: dollars(100),
            received_on: TODAY,
        });
        assert_eq!(
            restore(vec![stored]),
            Err(DepositError::InconsistentParts(
                InconsistentDepositParts::HoldInOtherCurrency { position: 0 }
            ))
        );
    }

    #[test]
    fn an_agreed_deposit_in_another_currency_than_the_account_is_a_money_error() {
        let mut account = account();
        assert!(matches!(
            account.record_hold(dollars(500), SIGNED, dollars(100), TODAY, TODAY),
            Err(DepositError::Money(MoneyError::CurrencyMismatch { .. }))
        ));
    }
}
