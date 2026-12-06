use time::Date;

use crate::shared::{Currency, LeaseId, LedgerEntryId, Money, MoneyError, RentPeriod};

use super::errors::BillingError;
use super::ledger_entry::{EntryKind, LedgerEntry, NewEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostOutcome {
    Posted(LedgerEntryId),
    AlreadyPosted,
}

/// The append-only money record of one lease. Entries are never edited or removed;
/// a mistake is cancelled by appending its reversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseLedger {
    lease_id: LeaseId,
    currency: Currency,
    entries: Vec<LedgerEntry>,
    balance: Money,
}

impl LeaseLedger {
    pub fn new(lease_id: LeaseId, currency: Currency) -> Self {
        Self {
            lease_id,
            currency,
            entries: Vec::new(),
            balance: Money::zero(currency),
        }
    }

    pub fn lease_id(&self) -> LeaseId {
        self.lease_id
    }

    pub fn currency(&self) -> Currency {
        self.currency
    }

    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    /// The sum of every entry's signed amount; positive means the tenant owes money.
    pub fn balance(&self) -> Money {
        self.balance
    }

    /// The date of the OpeningBalance entry: rent is billed only for periods starting on or
    /// after it. `None` when tracking began with the lease itself.
    pub fn tracking_start(&self) -> Option<Date> {
        self.entries
            .first()
            .filter(|entry| entry.kind() == EntryKind::OpeningBalance)
            .map(LedgerEntry::date)
    }

    /// The latest period with a rent charge. A reversed charge still counts, because
    /// `post_rent_charge` treats its period as already posted.
    pub fn last_posted_rent_period(&self) -> Option<RentPeriod> {
        self.entries
            .iter()
            .filter(|entry| entry.kind() == EntryKind::RentCharge)
            .filter_map(LedgerEntry::period)
            .max()
    }

    /// Records what the lease owed (positive) or had in credit (negative) when tracking began.
    pub fn post_opening_balance(
        &mut self,
        date: Date,
        amount: Money,
        note: Option<String>,
    ) -> Result<LedgerEntryId, BillingError> {
        if !self.entries.is_empty() {
            return Err(BillingError::OpeningBalanceNotFirst);
        }
        self.append(NewEntry {
            note,
            ..NewEntry::new(EntryKind::OpeningBalance, amount, date)
        })
    }

    /// Posts rent for `period` once. Posting again for a period that already has a charge,
    /// even a reversed one or with a different amount, changes nothing and returns
    /// `AlreadyPosted`. A wrong charge is corrected with an adjustment, not by re-posting.
    pub fn post_rent_charge(
        &mut self,
        period: RentPeriod,
        date: Date,
        amount: Money,
    ) -> Result<PostOutcome, BillingError> {
        if !amount.is_positive() {
            return Err(BillingError::NonPositiveRentCharge(amount));
        }
        if self.has_rent_charge_for(period) {
            return Ok(PostOutcome::AlreadyPosted);
        }
        self.append(NewEntry {
            period: Some(period),
            ..NewEntry::new(EntryKind::RentCharge, amount, date)
        })
        .map(PostOutcome::Posted)
    }

    /// Records money received; it is stored as a negative amount.
    pub fn record_payment(
        &mut self,
        date: Date,
        amount: Money,
        payer: Option<String>,
    ) -> Result<LedgerEntryId, BillingError> {
        if !amount.is_positive() {
            return Err(BillingError::NonPositivePayment(amount));
        }
        self.append(NewEntry {
            payer,
            ..NewEntry::new(EntryKind::Payment, amount.checked_neg()?, date)
        })
    }

    pub fn add_adjustment(
        &mut self,
        date: Date,
        signed_amount: Money,
        note: &str,
    ) -> Result<LedgerEntryId, BillingError> {
        if signed_amount.is_zero() {
            return Err(BillingError::ZeroAdjustment);
        }
        if note.trim().is_empty() {
            return Err(BillingError::MissingAdjustmentNote);
        }
        self.append(NewEntry {
            note: Some(note.to_owned()),
            ..NewEntry::new(EntryKind::Adjustment, signed_amount, date)
        })
    }

    pub fn reverse(
        &mut self,
        target_id: LedgerEntryId,
        date: Date,
        note: Option<String>,
    ) -> Result<LedgerEntryId, BillingError> {
        let target = self
            .entries
            .iter()
            .find(|entry| entry.id() == target_id)
            .ok_or(BillingError::UnknownEntry(target_id))?;
        if target.kind() == EntryKind::Reversal {
            return Err(BillingError::CannotReverseReversal(target_id));
        }
        if self.is_reversed(target_id) {
            return Err(BillingError::AlreadyReversed(target_id));
        }
        let signed_amount = target.signed_amount().checked_neg()?;
        self.append(NewEntry {
            note,
            reverses_entry_id: Some(target_id),
            ..NewEntry::new(EntryKind::Reversal, signed_amount, date)
        })
    }

    fn append(&mut self, new: NewEntry) -> Result<LedgerEntryId, BillingError> {
        self.ensure_ledger_currency(new.signed_amount)?;
        self.ensure_not_before_opening_balance(new.date)?;
        let balance = self.balance.checked_add(new.signed_amount)?;
        let id = LedgerEntryId::from_raw(self.entries.len() as u64 + 1);
        self.entries.push(LedgerEntry::new(id, new));
        self.balance = balance;
        Ok(id)
    }

    fn ensure_ledger_currency(&self, amount: Money) -> Result<(), BillingError> {
        if amount.currency() == self.currency {
            return Ok(());
        }
        Err(MoneyError::CurrencyMismatch {
            expected: self.currency,
            found: amount.currency(),
        }
        .into())
    }

    fn ensure_not_before_opening_balance(&self, date: Date) -> Result<(), BillingError> {
        match self.tracking_start() {
            Some(opening) if date < opening => {
                Err(BillingError::DatedBeforeOpeningBalance { date, opening })
            }
            _ => Ok(()),
        }
    }

    fn has_rent_charge_for(&self, period: RentPeriod) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.kind() == EntryKind::RentCharge && entry.period() == Some(period))
    }

    fn is_reversed(&self, target_id: LedgerEntryId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.reverses_entry_id() == Some(target_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn ils() -> Currency {
        Currency::new("ILS").unwrap()
    }

    fn usd() -> Currency {
        Currency::new("USD").unwrap()
    }

    fn shekels(minor: i64) -> Money {
        Money::new(minor, ils(), ils()).unwrap()
    }

    fn dollars(minor: i64) -> Money {
        Money::new(minor, usd(), usd()).unwrap()
    }

    fn period(text: &str) -> RentPeriod {
        RentPeriod::parse(text).unwrap()
    }

    fn ledger() -> LeaseLedger {
        LeaseLedger::new(LeaseId::from_raw(1), ils())
    }

    fn sum_of_entries(ledger: &LeaseLedger) -> i64 {
        ledger
            .entries()
            .iter()
            .map(|e| e.signed_amount().minor())
            .sum()
    }

    fn charge(ledger: &mut LeaseLedger, month: &str, minor: i64) -> LedgerEntryId {
        match ledger.post_rent_charge(period(month), date!(2026 - 01 - 01), shekels(minor)) {
            Ok(PostOutcome::Posted(id)) => id,
            other => panic!("expected a posted charge, got {other:?}"),
        }
    }

    fn rent_charges_for(ledger: &LeaseLedger, month: &str) -> usize {
        ledger
            .entries()
            .iter()
            .filter(|e| e.kind() == EntryKind::RentCharge && e.period() == Some(period(month)))
            .count()
    }

    fn foreign_currency() -> BillingError {
        BillingError::Money(MoneyError::CurrencyMismatch {
            expected: ils(),
            found: usd(),
        })
    }

    #[test]
    fn inv_b1_entries_have_no_mutators_and_reversal_appends() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let target = charge(&mut ledger, "2026-02", 5_000);
        let target_index = 1;
        let snapshot = ledger.entries()[target_index].clone();
        let before = ledger.entries().len();

        let reversal = ledger
            .reverse(
                target,
                date!(2026 - 02 - 10),
                Some("posted by mistake".into()),
            )
            .unwrap();

        assert_eq!(ledger.entries()[target_index], snapshot);
        assert_eq!(ledger.entries().len(), before + 1);
        let last = ledger.entries().last().unwrap();
        assert_eq!(last.id(), reversal);
        assert_eq!(last.kind(), EntryKind::Reversal);
        assert_eq!(last.reverses_entry_id(), Some(target));
        assert_eq!(
            last.signed_amount(),
            snapshot.signed_amount().checked_neg().unwrap()
        );
        assert_eq!(last.note(), Some("posted by mistake"));
    }

    #[test]
    fn inv_b1_reversing_same_entry_twice_rejected() {
        let mut ledger = ledger();
        let target = charge(&mut ledger, "2026-01", 5_000);
        ledger.reverse(target, date!(2026 - 01 - 02), None).unwrap();
        ledger
            .record_payment(date!(2026 - 01 - 03), shekels(100), None)
            .unwrap();
        let before = ledger.entries().to_vec();

        assert_eq!(
            ledger.reverse(target, date!(2026 - 01 - 04), None),
            Err(BillingError::AlreadyReversed(target))
        );
        assert_eq!(ledger.entries(), before.as_slice());
    }

    #[test]
    fn inv_b1_reversing_a_reversal_rejected() {
        let mut ledger = ledger();
        let target = charge(&mut ledger, "2026-01", 5_000);
        let reversal = ledger.reverse(target, date!(2026 - 01 - 02), None).unwrap();
        let before = ledger.entries().len();

        assert_eq!(
            ledger.reverse(reversal, date!(2026 - 01 - 03), None),
            Err(BillingError::CannotReverseReversal(reversal))
        );
        assert_eq!(ledger.entries().len(), before);
    }

    #[test]
    fn inv_b1_reversing_unknown_entry_rejected() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let unknown = LedgerEntryId::from_raw(99);

        assert_eq!(
            ledger.reverse(unknown, date!(2026 - 01 - 02), None),
            Err(BillingError::UnknownEntry(unknown))
        );
        assert_eq!(ledger.entries().len(), 1);
    }

    #[test]
    fn inv_b1_reversing_a_payment_cancels_it() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let balance_before_payment = ledger.balance();
        let payment = ledger
            .record_payment(
                date!(2026 - 01 - 05),
                shekels(3_000),
                Some("Tenant A".into()),
            )
            .unwrap();

        ledger
            .reverse(payment, date!(2026 - 01 - 06), None)
            .unwrap();

        let reversal = ledger.entries().last().unwrap();
        assert_eq!(reversal.signed_amount(), shekels(3_000));
        assert_eq!(ledger.balance(), balance_before_payment);
    }

    #[test]
    fn inv_b1_reversing_a_negative_adjustment_cancels_it() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let credit = ledger
            .add_adjustment(date!(2026 - 01 - 05), shekels(-700), "broken heater")
            .unwrap();

        ledger.reverse(credit, date!(2026 - 01 - 06), None).unwrap();

        assert_eq!(
            ledger.entries().last().unwrap().signed_amount(),
            shekels(700)
        );
        assert_eq!(ledger.balance(), shekels(5_000));
    }

    #[test]
    fn failed_operations_leave_no_gap_in_entry_ids() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        assert!(ledger
            .reverse(LedgerEntryId::from_raw(42), date!(2026 - 01 - 02), None)
            .is_err());
        assert!(ledger
            .record_payment(date!(2026 - 01 - 02), dollars(100), None)
            .is_err());
        let next = charge(&mut ledger, "2026-02", 5_000);
        assert_eq!(next, LedgerEntryId::from_raw(2));
    }

    #[test]
    fn inv_b2_second_rent_charge_same_period_is_ignored() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-03", 5_000);
        let balance = ledger.balance();

        let again =
            ledger.post_rent_charge(period("2026-03"), date!(2026 - 03 - 02), shekels(5_000));
        let different_amount =
            ledger.post_rent_charge(period("2026-03"), date!(2026 - 03 - 03), shekels(6_000));

        assert_eq!(again, Ok(PostOutcome::AlreadyPosted));
        assert_eq!(different_amount, Ok(PostOutcome::AlreadyPosted));
        assert_eq!(rent_charges_for(&ledger, "2026-03"), 1);
        assert_eq!(ledger.entries()[0].signed_amount(), shekels(5_000));
        assert_eq!(ledger.balance(), balance);
    }

    #[test]
    fn inv_b2_reversed_charge_still_blocks_repost() {
        let mut ledger = ledger();
        let first = charge(&mut ledger, "2026-03", 5_000);
        ledger.reverse(first, date!(2026 - 03 - 02), None).unwrap();

        assert_eq!(
            ledger.post_rent_charge(period("2026-03"), date!(2026 - 03 - 03), shekels(5_000)),
            Ok(PostOutcome::AlreadyPosted)
        );
        assert_eq!(rent_charges_for(&ledger, "2026-03"), 1);
    }

    #[test]
    fn inv_b2_different_periods_each_get_a_charge() {
        let mut ledger = ledger();
        let march = charge(&mut ledger, "2026-03", 5_000);
        let april = charge(&mut ledger, "2026-04", 5_000);
        assert_ne!(march, april);
    }

    #[test]
    fn rent_charge_must_be_positive() {
        let mut ledger = ledger();
        for minor in [0, -5_000] {
            assert_eq!(
                ledger.post_rent_charge(period("2026-03"), date!(2026 - 03 - 01), shekels(minor)),
                Err(BillingError::NonPositiveRentCharge(shekels(minor)))
            );
        }
        assert!(ledger.entries().is_empty());
    }

    #[test]
    fn inv_b3_balance_equals_sum_of_entries() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(1_200), None)
            .unwrap();
        charge(&mut ledger, "2026-01", 5_000);
        ledger
            .record_payment(date!(2026 - 01 - 10), shekels(500), None)
            .unwrap();
        ledger
            .add_adjustment(date!(2026 - 01 - 11), shekels(-300), "repair credit")
            .unwrap();

        assert_eq!(ledger.entries()[2].signed_amount(), shekels(-500));
        assert_eq!(ledger.balance(), shekels(1_200 + 5_000 - 500 - 300));
        assert_eq!(ledger.balance().minor(), sum_of_entries(&ledger));
    }

    #[test]
    fn inv_b3_payment_lowers_balance_by_its_amount() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        ledger
            .record_payment(date!(2026 - 01 - 10), shekels(500), None)
            .unwrap();

        assert_eq!(ledger.entries()[1].signed_amount(), shekels(-500));
        assert_eq!(ledger.balance(), shekels(4_500));
    }

    #[test]
    fn inv_b3_reversal_brings_balance_back() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let before = ledger.balance();
        let adjustment = ledger
            .add_adjustment(date!(2026 - 01 - 02), shekels(250), "late fee")
            .unwrap();
        ledger
            .reverse(adjustment, date!(2026 - 01 - 03), None)
            .unwrap();

        assert_eq!(ledger.balance(), before);
        assert_eq!(ledger.balance().minor(), sum_of_entries(&ledger));
    }

    #[test]
    fn payment_must_be_positive() {
        let mut ledger = ledger();
        for minor in [0, -500] {
            assert_eq!(
                ledger.record_payment(date!(2026 - 01 - 10), shekels(minor), None),
                Err(BillingError::NonPositivePayment(shekels(minor)))
            );
        }
        assert!(ledger.entries().is_empty());
    }

    #[test]
    fn adjustment_needs_a_nonzero_amount_and_a_note() {
        let mut ledger = ledger();
        assert_eq!(
            ledger.add_adjustment(date!(2026 - 01 - 10), shekels(0), "note"),
            Err(BillingError::ZeroAdjustment)
        );
        for note in ["", "   \t"] {
            assert_eq!(
                ledger.add_adjustment(date!(2026 - 01 - 10), shekels(100), note),
                Err(BillingError::MissingAdjustmentNote)
            );
        }
        assert!(ledger.entries().is_empty());
    }

    #[test]
    fn inv_b5_ledger_rejects_foreign_currency_amount() {
        let mut ledger = ledger();
        let day = date!(2026 - 01 - 10);

        assert_eq!(
            ledger.post_opening_balance(day, dollars(100), None),
            Err(foreign_currency())
        );
        assert_eq!(
            ledger.post_rent_charge(period("2026-01"), day, dollars(100)),
            Err(foreign_currency())
        );
        assert_eq!(
            ledger.record_payment(day, dollars(100), None),
            Err(foreign_currency())
        );
        assert_eq!(
            ledger.add_adjustment(day, dollars(100), "note"),
            Err(foreign_currency())
        );
        assert!(ledger.entries().is_empty());
        assert_eq!(ledger.balance(), Money::zero(ils()));
    }

    #[test]
    fn balance_overflow_is_rejected_without_appending() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(i64::MAX), None)
            .unwrap();

        assert_eq!(
            ledger.post_rent_charge(period("2026-01"), date!(2026 - 01 - 01), shekels(1)),
            Err(BillingError::Money(MoneyError::Overflow))
        );
        assert_eq!(ledger.entries().len(), 1);
    }

    #[test]
    fn inv_b10_second_opening_balance_rejected() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(1_000), None)
            .unwrap();

        assert_eq!(
            ledger.post_opening_balance(date!(2026 - 01 - 01), shekels(1_000), None),
            Err(BillingError::OpeningBalanceNotFirst)
        );
        assert_eq!(ledger.entries().len(), 1);
    }

    #[test]
    fn inv_b10_opening_balance_must_be_first_entry() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);

        assert_eq!(
            ledger.post_opening_balance(date!(2025 - 12 - 01), shekels(0), None),
            Err(BillingError::OpeningBalanceNotFirst)
        );
        assert_eq!(ledger.entries().len(), 1);
    }

    #[test]
    fn inv_b10_zero_and_credit_opening_balances_accepted() {
        for minor in [0, -1_000] {
            let mut ledger = ledger();
            ledger
                .post_opening_balance(
                    date!(2026 - 01 - 01),
                    shekels(minor),
                    Some("from spreadsheet".into()),
                )
                .unwrap();
            assert_eq!(ledger.balance(), shekels(minor));
            assert_eq!(ledger.entries()[0].kind(), EntryKind::OpeningBalance);
            assert_eq!(ledger.entries()[0].note(), Some("from spreadsheet"));
        }
    }

    #[test]
    fn inv_b10_entry_dated_before_opening_balance_rejected() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2026 - 02 - 15), shekels(1_000), None)
            .unwrap();
        let day_before = date!(2026 - 02 - 14);
        let rejected = |date| BillingError::DatedBeforeOpeningBalance {
            date,
            opening: date!(2026 - 02 - 15),
        };

        assert_eq!(
            ledger.record_payment(day_before, shekels(100), None),
            Err(rejected(day_before))
        );
        assert_eq!(
            ledger.post_rent_charge(period("2026-02"), day_before, shekels(100)),
            Err(rejected(day_before))
        );
        assert_eq!(
            ledger.add_adjustment(day_before, shekels(100), "note"),
            Err(rejected(day_before))
        );
        assert_eq!(
            ledger.reverse(opening, day_before, None),
            Err(rejected(day_before))
        );
        assert_eq!(ledger.entries().len(), 1);

        ledger
            .record_payment(date!(2026 - 02 - 15), shekels(100), None)
            .unwrap();
        assert_eq!(ledger.entries().len(), 2);
    }

    #[test]
    fn last_posted_rent_period_is_none_without_charges() {
        let mut ledger = ledger();
        assert_eq!(ledger.last_posted_rent_period(), None);

        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(1_000), None)
            .unwrap();
        ledger
            .record_payment(date!(2026 - 01 - 02), shekels(500), None)
            .unwrap();
        ledger
            .add_adjustment(date!(2026 - 01 - 03), shekels(200), "late fee")
            .unwrap();

        assert_eq!(ledger.last_posted_rent_period(), None);
    }

    #[test]
    fn last_posted_rent_period_counts_a_reversed_latest_charge() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        charge(&mut ledger, "2026-02", 5_000);
        let latest = charge(&mut ledger, "2026-03", 5_000);
        ledger.reverse(latest, date!(2026 - 03 - 05), None).unwrap();

        assert_eq!(ledger.last_posted_rent_period(), Some(period("2026-03")));
    }

    #[test]
    fn last_posted_rent_period_is_the_max_not_the_last_appended() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-06", 5_000);
        charge(&mut ledger, "2026-05", 5_000);

        assert_eq!(ledger.last_posted_rent_period(), Some(period("2026-06")));
    }
}
