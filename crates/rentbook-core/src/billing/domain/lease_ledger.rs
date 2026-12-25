use time::Date;

use crate::shared::{Currency, LeaseId, LedgerEntryId, Money, MoneyError, RentPeriod};

use super::allocation::{self, Allocation, AllocationKind, AllocationParts, OpenCharge};
use super::errors::{BillingError, InconsistentLedgerParts};
use super::ledger_entry::{EntryKind, LedgerEntry, LedgerEntryParts, NewEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostOutcome {
    Posted(LedgerEntryId),
    AlreadyPosted,
}

/// Every value of a stored ledger, as `LeaseLedger::restore` takes it back. The balance is
/// not part of it: it is always recomputed from the entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseLedgerParts {
    pub lease_id: LeaseId,
    pub currency: Currency,
    pub entries: Vec<LedgerEntryParts>,
    pub allocations: Vec<AllocationParts>,
}

/// The append-only money record of one lease. Entries are never edited or removed;
/// a mistake is cancelled by appending its reversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaseLedger {
    lease_id: LeaseId,
    currency: Currency,
    entries: Vec<LedgerEntry>,
    balance: Money,
    allocations: Vec<Allocation>,
}

impl LeaseLedger {
    pub fn new(lease_id: LeaseId, currency: Currency) -> Self {
        Self {
            lease_id,
            currency,
            entries: Vec::new(),
            balance: Money::zero(currency),
            allocations: Vec::new(),
        }
    }

    /// Rebuilds a stored ledger by replaying every entry through the command that posts it,
    /// so a stored state no command could produce is rejected with that command's error. The
    /// replayed allocations must equal the stored ones exactly.
    pub fn restore(parts: LeaseLedgerParts) -> Result<Self, BillingError> {
        check_entry_ids(&parts.entries)?;
        check_release_positions(&parts.allocations)?;
        let mut ledger = Self::new(parts.lease_id, parts.currency);
        for stored in parts.entries {
            ledger.replay(stored)?;
        }
        ledger.ensure_allocations_match(&parts.allocations)?;
        Ok(ledger)
    }

    pub fn to_parts(&self) -> LeaseLedgerParts {
        LeaseLedgerParts {
            lease_id: self.lease_id,
            currency: self.currency,
            entries: self.entries.iter().map(LedgerEntry::to_parts).collect(),
            allocations: self.allocations.iter().map(Allocation::to_parts).collect(),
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

    pub fn allocations(&self) -> &[Allocation] {
        &self.allocations
    }

    /// What is still owed on one Charge: its amount minus the allocations to it.
    pub fn outstanding(&self, charge: LedgerEntryId) -> Result<Money, BillingError> {
        allocation::outstanding(&self.entries, &self.allocations, charge)
    }

    /// The part of one payment or other credit-side entry not yet applied to a Charge.
    pub fn unallocated(&self, credit_entry: LedgerEntryId) -> Result<Money, BillingError> {
        allocation::unallocated(&self.entries, &self.allocations, credit_entry)
    }

    /// Money paid but not yet applied to any Charge, across the whole ledger.
    pub fn credit(&self) -> Result<Money, BillingError> {
        allocation::credit(&self.entries, &self.allocations, Money::zero(self.currency))
    }

    /// Every Charge with something still owed on it, oldest first: by RentPeriod, then
    /// LedgerEntryId.
    pub fn open_charges(&self) -> Result<Vec<OpenCharge>, BillingError> {
        allocation::open_charges(&self.entries, &self.allocations)
    }

    /// What the lease still owes across all its open Charges.
    pub fn total_outstanding(&self) -> Result<Money, BillingError> {
        sum_outstanding(&self.open_charges()?, self.currency)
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

    /// Posts rent for `period` once; existing Credit pays it at once. Posting again for a
    /// period that already has a charge, even a reversed one or with a different amount,
    /// changes nothing and returns `AlreadyPosted`. A wrong charge is corrected with an
    /// adjustment, not by re-posting.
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
        self.append_and_settle(
            NewEntry {
                period: Some(period),
                ..NewEntry::new(EntryKind::RentCharge, amount, date)
            },
            Vec::new(),
        )
        .map(PostOutcome::Posted)
    }

    /// Records money received; it is stored as a negative amount and pays the oldest open
    /// Charges first. Whatever is left over stays as Credit.
    pub fn record_payment(
        &mut self,
        date: Date,
        amount: Money,
        payer: Option<String>,
    ) -> Result<LedgerEntryId, BillingError> {
        if !amount.is_positive() {
            return Err(BillingError::NonPositivePayment(amount));
        }
        self.append_and_settle(
            NewEntry {
                payer,
                ..NewEntry::new(EntryKind::Payment, amount.checked_neg()?, date)
            },
            Vec::new(),
        )
    }

    /// A negative adjustment pays open Charges oldest-first, like a payment; a positive one
    /// is a Charge that existing Credit pays at once.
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
        self.append_and_settle(
            NewEntry {
                note: Some(note.to_owned()),
                ..NewEntry::new(EntryKind::Adjustment, signed_amount, date)
            },
            Vec::new(),
        )
    }

    /// Forgives debt the landlord will never collect (INV-B9). Allowed only once the lease has
    /// Ended, with a reason, and never for more than the lease still owes, so it pays open
    /// Charges oldest-first and never leaves Credit.
    pub fn post_write_off(
        &mut self,
        lease_ended: bool,
        amount: Money,
        reason: &str,
        date: Date,
    ) -> Result<LedgerEntryId, BillingError> {
        if !lease_ended {
            return Err(BillingError::LeaseNotEnded);
        }
        if reason.trim().is_empty() {
            return Err(BillingError::MissingWriteOffReason);
        }
        self.post_capped_credit(EntryKind::WriteOff, amount, date, Some(reason.to_owned()))
    }

    /// Moves deposit money onto unpaid Charges, oldest-first, never for more than the lease
    /// still owes. Only a Deduction from the lease's deposit may create one.
    pub fn post_deposit_transfer(
        &mut self,
        amount: Money,
        date: Date,
    ) -> Result<LedgerEntryId, BillingError> {
        self.post_capped_credit(EntryKind::DepositTransfer, amount, date, None)
    }

    /// Cancels an entry by appending its mirror. The entry stops paying and being paid: every
    /// live Allocation from or to it is released, and spare Credit is re-applied at once.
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
        let releases = allocation::release(&self.allocations, target_id)?;
        self.append_and_settle(
            NewEntry {
                note,
                reverses_entry_id: Some(target_id),
                ..NewEntry::new(EntryKind::Reversal, signed_amount, date)
            },
            releases,
        )
    }

    fn replay(&mut self, stored: LedgerEntryParts) -> Result<(), BillingError> {
        let id = stored.id;
        let amount = stored.signed_amount;
        let date = stored.date;
        match stored.kind {
            EntryKind::OpeningBalance => {
                self.post_opening_balance(date, amount, stored.note.clone())?;
            }
            EntryKind::RentCharge => {
                let period = stored.period.ok_or(BillingError::InconsistentParts(
                    InconsistentLedgerParts::RentChargeWithoutPeriod(id),
                ))?;
                if self.post_rent_charge(period, date, amount)? == PostOutcome::AlreadyPosted {
                    return Err(BillingError::RentAlreadyPosted(period));
                }
            }
            EntryKind::Payment => {
                self.record_payment(date, amount.checked_neg()?, stored.payer.clone())?;
            }
            EntryKind::Adjustment => {
                self.add_adjustment(date, amount, stored.note.as_deref().unwrap_or_default())?;
            }
            EntryKind::Reversal => {
                let target = stored
                    .reverses_entry_id
                    .ok_or(BillingError::InconsistentParts(
                        InconsistentLedgerParts::ReversalWithoutTarget(id),
                    ))?;
                self.reverse(target, date, stored.note.clone())?;
            }
            EntryKind::WriteOff => {
                let reason = stored.note.as_deref().unwrap_or_default();
                self.post_write_off(true, amount.checked_neg()?, reason, date)?;
            }
            EntryKind::DepositTransfer => {
                self.post_deposit_transfer(amount.checked_neg()?, date)?;
            }
        }
        if self.entries.last() != Some(&LedgerEntry::from(stored)) {
            return Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::EntryDiffersFromReplay(id),
            ));
        }
        Ok(())
    }

    fn ensure_allocations_match(&self, stored: &[AllocationParts]) -> Result<(), BillingError> {
        let replayed = self.allocations.iter().map(Allocation::to_parts);
        let first_difference = replayed
            .zip(stored)
            .position(|(replayed, stored)| replayed != *stored)
            .or_else(|| {
                (self.allocations.len() != stored.len())
                    .then(|| self.allocations.len().min(stored.len()))
            });
        match first_difference {
            Some(position) => Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::AllocationDiffersFromReplay { position },
            )),
            None => Ok(()),
        }
    }

    fn post_capped_credit(
        &mut self,
        kind: EntryKind,
        amount: Money,
        date: Date,
        note: Option<String>,
    ) -> Result<LedgerEntryId, BillingError> {
        if !amount.is_positive() {
            return Err(BillingError::NonPositiveCredit(amount));
        }
        let open_charges = self.open_charges()?;
        if open_charges.is_empty() {
            return Err(BillingError::NoOpenCharge);
        }
        let outstanding = sum_outstanding(&open_charges, self.currency)?;
        if outstanding.checked_sub(amount)?.is_negative() {
            return Err(BillingError::ExceedsOutstanding {
                amount,
                outstanding,
            });
        }
        self.append_and_settle(
            NewEntry {
                note,
                ..NewEntry::new(kind, amount.checked_neg()?, date)
            },
            Vec::new(),
        )
    }

    fn append(&mut self, new: NewEntry) -> Result<LedgerEntryId, BillingError> {
        let (entry, balance) = self.prepare(new)?;
        Ok(self.commit(entry, balance, Vec::new()))
    }

    /// Appends `new` with `records`, then whatever Allocations leave no open Charge and
    /// Credit together, or changes nothing on error.
    fn append_and_settle(
        &mut self,
        new: NewEntry,
        mut records: Vec<Allocation>,
    ) -> Result<LedgerEntryId, BillingError> {
        let (entry, balance) = self.prepare(new)?;
        let with_new: Vec<&LedgerEntry> = self.entries.iter().chain([&entry]).collect();
        let staged: Vec<Allocation> = self.allocations.iter().chain(&records).copied().collect();
        records.extend(allocation::settle(&with_new, &staged)?);
        Ok(self.commit(entry, balance, records))
    }

    fn prepare(&self, new: NewEntry) -> Result<(LedgerEntry, Money), BillingError> {
        self.ensure_ledger_currency(new.signed_amount)?;
        self.ensure_not_before_opening_balance(new.date)?;
        let balance = self.balance.checked_add(new.signed_amount)?;
        let id = LedgerEntryId::from_raw(self.entries.len() as u64 + 1);
        Ok((LedgerEntry::new(id, new), balance))
    }

    fn commit(
        &mut self,
        entry: LedgerEntry,
        balance: Money,
        records: Vec<Allocation>,
    ) -> LedgerEntryId {
        let id = entry.id();
        self.entries.push(entry);
        self.balance = balance;
        self.allocations.extend(records);
        id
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

    pub fn is_reversed(&self, target_id: LedgerEntryId) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.reverses_entry_id() == Some(target_id))
    }
}

fn check_entry_ids(entries: &[LedgerEntryParts]) -> Result<(), BillingError> {
    for (position, entry) in entries.iter().enumerate() {
        let expected = LedgerEntryId::from_raw(position as u64 + 1);
        if entry.id != expected {
            return Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::EntryIdOutOfSequence {
                    position,
                    expected,
                    found: entry.id,
                },
            ));
        }
    }
    Ok(())
}

fn check_release_positions(allocations: &[AllocationParts]) -> Result<(), BillingError> {
    for (position, record) in allocations.iter().enumerate() {
        let AllocationKind::Released {
            allocation: released,
        } = record.kind
        else {
            continue;
        };
        if released >= allocations.len() {
            return Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::ReleaseOfMissingAllocation { position, released },
            ));
        }
        if released >= position {
            return Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::ReleaseOfLaterAllocation { position, released },
            ));
        }
    }
    Ok(())
}

fn sum_outstanding(charges: &[OpenCharge], currency: Currency) -> Result<Money, BillingError> {
    charges
        .iter()
        .try_fold(Money::zero(currency), |sum, charge| {
            sum.checked_add(charge.outstanding())
        })
        .map_err(BillingError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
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

    fn pay(ledger: &mut LeaseLedger, minor: i64) -> LedgerEntryId {
        ledger
            .record_payment(date!(2026 - 06 - 01), shekels(minor), None)
            .unwrap()
    }

    fn signed_minor(record: &Allocation) -> i64 {
        match record.kind() {
            AllocationKind::Applied => record.amount().minor(),
            AllocationKind::Released { .. } => -record.amount().minor(),
        }
    }

    fn allocated_to(ledger: &LeaseLedger, charge: LedgerEntryId) -> i64 {
        ledger
            .allocations()
            .iter()
            .filter(|a| a.charge_entry() == charge)
            .map(signed_minor)
            .sum()
    }

    fn allocated_from(ledger: &LeaseLedger, credit: LedgerEntryId) -> i64 {
        ledger
            .allocations()
            .iter()
            .filter(|a| a.credit_entry() == credit)
            .map(signed_minor)
            .sum()
    }

    fn live_minor(records: &[Allocation], position: usize) -> i64 {
        records[position].amount().minor()
            - records
                .iter()
                .filter(|r| {
                    r.kind()
                        == AllocationKind::Released {
                            allocation: position,
                        }
                })
                .map(|r| r.amount().minor())
                .sum::<i64>()
    }

    fn is_reversed(ledger: &LeaseLedger, id: LedgerEntryId) -> bool {
        ledger
            .entries()
            .iter()
            .any(|e| e.reverses_entry_id() == Some(id))
    }

    fn applied_records(records: &[Allocation]) -> Vec<(LedgerEntryId, LedgerEntryId, i64)> {
        records
            .iter()
            .map(|a| (a.credit_entry(), a.charge_entry(), a.amount().minor()))
            .collect()
    }

    fn assert_allocation_identities(ledger: &LeaseLedger) {
        assert!(ledger
            .allocations()
            .iter()
            .all(|a| a.amount().is_positive()));
        let mut open_charge = false;
        for entry in ledger.entries() {
            if is_reversed(ledger, entry.id()) {
                assert_eq!(allocated_to(ledger, entry.id()), 0);
                assert_eq!(allocated_from(ledger, entry.id()), 0);
                continue;
            }
            let amount = entry.signed_amount().minor();
            if let Ok(outstanding) = ledger.outstanding(entry.id()) {
                assert_eq!(
                    amount - allocated_to(ledger, entry.id()),
                    outstanding.minor()
                );
                assert!(
                    outstanding.minor() >= 0,
                    "charge {:?} over-allocated",
                    entry.id()
                );
                open_charge |= outstanding.is_positive();
            }
            if let Ok(unallocated) = ledger.unallocated(entry.id()) {
                assert_eq!(
                    -amount,
                    allocated_from(ledger, entry.id()) + unallocated.minor()
                );
                assert!(
                    unallocated.minor() >= 0,
                    "credit {:?} over-allocated",
                    entry.id()
                );
            }
        }
        let credit = ledger.credit().unwrap();
        assert!(
            !(open_charge && credit.is_positive()),
            "open charge and credit {credit:?} coexist"
        );
    }

    #[test]
    fn inv_b3_exact_payment_clears_the_charge() {
        let mut ledger = ledger();
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 5_000);

        assert_eq!(ledger.outstanding(rent), Ok(shekels(0)));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b3_partial_payment_leaves_the_rest_outstanding() {
        let mut ledger = ledger();
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 2_000);

        assert_eq!(ledger.outstanding(rent), Ok(shekels(3_000)));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_overpayment_keeps_the_leftover_as_credit() {
        let mut ledger = ledger();
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 7_500);

        assert_eq!(5_000 - allocated_to(&ledger, rent), 0);
        assert_eq!(ledger.outstanding(rent), Ok(shekels(0)));
        assert_eq!(7_500, allocated_from(&ledger, payment) + 2_500);
        assert_eq!(ledger.unallocated(payment), Ok(shekels(2_500)));
        assert_eq!(ledger.credit(), Ok(shekels(2_500)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_one_payment_spans_two_charges() {
        let mut ledger = ledger();
        let january = charge(&mut ledger, "2026-01", 5_000);
        let february = charge(&mut ledger, "2026-02", 5_000);
        let payment = pay(&mut ledger, 7_000);

        assert_eq!(5_000 - allocated_to(&ledger, january), 0);
        assert_eq!(5_000 - allocated_to(&ledger, february), 3_000);
        assert_eq!(ledger.outstanding(january), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(february), Ok(shekels(3_000)));
        assert_eq!(7_000, allocated_from(&ledger, payment));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_eq!(ledger.allocations().len(), 2);
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_older_credit_pays_before_a_newer_payment() {
        let mut ledger = ledger();
        let first = pay(&mut ledger, 1_000);
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let second = pay(&mut ledger, 4_500);

        assert_eq!(allocated_from(&ledger, first), 1_000);
        assert_eq!(allocated_from(&ledger, second), 4_000);
        assert_eq!(ledger.outstanding(rent), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(500)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_charges_are_paid_by_period_not_by_posting_order() {
        let mut ledger = ledger();
        let april = charge(&mut ledger, "2026-04", 5_000);
        let march = charge(&mut ledger, "2026-03", 5_000);
        pay(&mut ledger, 5_000);

        assert_eq!(ledger.outstanding(march), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(april), Ok(shekels(5_000)));
        assert_eq!(allocated_to(&ledger, april), 0);
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_same_period_charges_are_paid_by_entry_id() {
        let mut ledger = ledger();
        let fee = ledger
            .add_adjustment(date!(2026 - 03 - 20), shekels(800), "broken window")
            .unwrap();
        let rent = charge(&mut ledger, "2026-03", 5_000);
        pay(&mut ledger, 800);

        assert!(fee < rent);
        assert_eq!(ledger.outstanding(fee), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(rent), Ok(shekels(5_000)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_negative_adjustment_allocates_like_a_payment() {
        let mut ledger = ledger();
        let january = charge(&mut ledger, "2026-01", 5_000);
        let february = charge(&mut ledger, "2026-02", 5_000);
        let discount = ledger
            .add_adjustment(date!(2026 - 02 - 05), shekels(-6_000), "overbilled")
            .unwrap();

        assert_eq!(ledger.outstanding(january), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(february), Ok(shekels(4_000)));
        assert_eq!(allocated_from(&ledger, discount), 6_000);
        assert_eq!(ledger.unallocated(discount), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn positive_adjustment_is_a_charge_and_allocates_nothing_by_itself() {
        let mut ledger = ledger();
        let fee = ledger
            .add_adjustment(date!(2026 - 02 - 05), shekels(300), "late key return")
            .unwrap();

        assert!(ledger.allocations().is_empty());
        assert_eq!(ledger.outstanding(fee), Ok(shekels(300)));
    }

    #[test]
    fn inv_b4_positive_opening_balance_is_paid_before_later_rent() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(2_000), None)
            .unwrap();
        let april =
            match ledger.post_rent_charge(period("2025-04"), date!(2025 - 04 - 01), shekels(5_000))
            {
                Ok(PostOutcome::Posted(id)) => id,
                other => panic!("expected a posted charge, got {other:?}"),
            };
        pay(&mut ledger, 3_000);

        assert_eq!(ledger.outstanding(opening), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(april), Ok(shekels(4_000)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_opening_balance_sorts_under_the_month_before_tracking_start() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(2_000), None)
            .unwrap();
        let february = charge(&mut ledger, "2025-02", 1_000);
        pay(&mut ledger, 1_000);

        assert_eq!(ledger.outstanding(february), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_opening_balance_on_the_first_shares_the_previous_month_and_wins_on_id() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 04 - 01), shekels(2_000), None)
            .unwrap();
        let march = charge(&mut ledger, "2025-03", 1_000);
        let april = charge(&mut ledger, "2025-04", 1_000);
        pay(&mut ledger, 2_000);

        assert_eq!(ledger.outstanding(opening), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(march), Ok(shekels(1_000)));
        assert_eq!(ledger.outstanding(april), Ok(shekels(1_000)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_negative_opening_balance_is_credit() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(-1_500), None)
            .unwrap();

        assert!(ledger.allocations().is_empty());
        assert_eq!(ledger.unallocated(opening), Ok(shekels(1_500)));
        assert_eq!(ledger.credit(), Ok(shekels(1_500)));
    }

    #[test]
    fn inv_b4_negative_opening_balance_pays_the_next_posted_charge() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(-1_500), None)
            .unwrap();
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 1_000);

        assert_eq!(allocated_from(&ledger, opening), 1_500);
        assert_eq!(allocated_from(&ledger, payment), 1_000);
        assert_eq!(ledger.outstanding(rent), Ok(shekels(2_500)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn zero_opening_balance_is_neither_charge_nor_credit() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(0), None)
            .unwrap();

        assert_eq!(
            ledger.outstanding(opening),
            Err(BillingError::NotACharge(opening))
        );
        assert_eq!(
            ledger.unallocated(opening),
            Err(BillingError::NotCreditSide(opening))
        );
    }

    #[test]
    fn inv_b4_credit_auto_applies_to_next_posted_rent_charge() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 7_500);
        let records_before = ledger.allocations().len();

        let february = charge(&mut ledger, "2026-02", 5_000);

        assert_eq!(ledger.outstanding(february), Ok(shekels(2_500)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_eq!(
            applied_records(&ledger.allocations()[records_before..]),
            [(payment, february, 2_500)]
        );
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_credit_larger_than_the_new_charge_clears_it_and_keeps_the_rest() {
        let mut ledger = ledger();
        pay(&mut ledger, 7_000);

        let january = charge(&mut ledger, "2026-01", 5_000);

        assert_eq!(ledger.outstanding(january), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(2_000)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_partial_credit_leaves_the_new_charge_open() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        pay(&mut ledger, 6_200);
        let credit_before = ledger.credit().unwrap();

        let february = charge(&mut ledger, "2026-02", 5_000);

        assert_eq!(credit_before, shekels(1_200));
        assert_eq!(ledger.outstanding(february), Ok(shekels(3_800)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_already_posted_rerun_creates_no_allocation() {
        let mut ledger = ledger();
        let january = charge(&mut ledger, "2026-01", 5_000);
        ledger
            .reverse(january, date!(2026 - 01 - 02), None)
            .unwrap();
        charge(&mut ledger, "2026-02", 5_000);
        pay(&mut ledger, 8_000);
        let (entries, allocations) = (ledger.entries().len(), ledger.allocations().len());
        assert_eq!(ledger.credit(), Ok(shekels(3_000)));

        let rerun =
            ledger.post_rent_charge(period("2026-01"), date!(2026 - 01 - 01), shekels(5_000));

        assert_eq!(rerun, Ok(PostOutcome::AlreadyPosted));
        assert_eq!(ledger.entries().len(), entries);
        assert_eq!(ledger.allocations().len(), allocations);
        assert_eq!(ledger.credit(), Ok(shekels(3_000)));
    }

    #[test]
    fn inv_b4_positive_adjustment_consumes_existing_credit() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 5_500);
        let credit_before = ledger.credit().unwrap();
        let records_before = ledger.allocations().len();

        let fee = ledger
            .add_adjustment(date!(2026 - 02 - 05), shekels(300), "late key return")
            .unwrap();

        assert_eq!(credit_before, shekels(500));
        assert_eq!(ledger.outstanding(fee), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(200)));
        assert_eq!(
            applied_records(&ledger.allocations()[records_before..]),
            [(payment, fee, 300)]
        );
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn failed_charge_with_credit_leaves_entries_allocations_and_balance_unchanged() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(-1_500), None)
            .unwrap();
        let (entries, allocations, balance) = (
            ledger.entries().to_vec(),
            ledger.allocations().to_vec(),
            ledger.balance(),
        );

        let failures = [
            ledger
                .post_rent_charge(period("2026-01"), date!(2026 - 01 - 01), dollars(5_000))
                .map(|_| ()),
            ledger
                .post_rent_charge(period("2025-02"), date!(2025 - 02 - 01), shekels(5_000))
                .map(|_| ()),
            ledger
                .add_adjustment(date!(2026 - 01 - 05), dollars(300), "fee")
                .map(|_| ()),
        ];

        assert!(failures.iter().all(Result::is_err), "{failures:?}");
        assert_eq!(ledger.entries(), entries.as_slice());
        assert_eq!(ledger.allocations(), allocations.as_slice());
        assert_eq!(ledger.balance(), balance);
        assert_eq!(ledger.credit(), Ok(shekels(1_500)));
    }

    #[test]
    fn inv_b3_reads_on_unknown_or_wrong_side_entries_are_errors() {
        let mut ledger = ledger();
        let rent = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 1_000);
        let unknown = LedgerEntryId::from_raw(99);

        assert_eq!(
            ledger.outstanding(payment),
            Err(BillingError::NotACharge(payment))
        );
        assert_eq!(
            ledger.unallocated(rent),
            Err(BillingError::NotCreditSide(rent))
        );
        assert_eq!(
            ledger.outstanding(unknown),
            Err(BillingError::UnknownEntry(unknown))
        );
        assert_eq!(
            ledger.unallocated(unknown),
            Err(BillingError::UnknownEntry(unknown))
        );
    }

    #[test]
    fn failed_payment_leaves_entries_allocations_and_balance_unchanged() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2025 - 03 - 15), shekels(2_000), None)
            .unwrap();
        charge(&mut ledger, "2026-01", 5_000);
        pay(&mut ledger, 6_000);
        charge(&mut ledger, "2026-02", 5_000);
        let (entries, allocations, balance) = (
            ledger.entries().to_vec(),
            ledger.allocations().to_vec(),
            ledger.balance(),
        );

        let failures = [
            ledger.record_payment(date!(2026 - 06 - 01), dollars(100), None),
            ledger.record_payment(date!(2025 - 03 - 01), shekels(100), None),
            ledger.add_adjustment(date!(2026 - 06 - 01), dollars(-100), "refund"),
        ];

        assert!(failures.iter().all(Result::is_err), "{failures:?}");
        assert_eq!(ledger.entries(), entries.as_slice());
        assert_eq!(ledger.allocations(), allocations.as_slice());
        assert_eq!(ledger.balance(), balance);
    }

    fn reverse_on(ledger: &mut LeaseLedger, id: LedgerEntryId) {
        ledger.reverse(id, date!(2026 - 07 - 01), None).unwrap();
    }

    fn releases_since(
        ledger: &LeaseLedger,
        start: usize,
    ) -> Vec<(usize, LedgerEntryId, LedgerEntryId, i64)> {
        ledger.allocations()[start..]
            .iter()
            .filter_map(|r| match r.kind() {
                AllocationKind::Released { allocation } => Some((
                    allocation,
                    r.credit_entry(),
                    r.charge_entry(),
                    r.amount().minor(),
                )),
                AllocationKind::Applied => None,
            })
            .collect()
    }

    #[test]
    fn inv_b4_reversing_a_fully_allocated_payment_reopens_its_charges() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let feb = charge(&mut ledger, "2026-02", 5_000);
        let payment = pay(&mut ledger, 10_000);

        reverse_on(&mut ledger, payment);

        assert_eq!(
            releases_since(&ledger, 2),
            vec![(0, payment, jan, 5_000), (1, payment, feb, 5_000)]
        );
        assert_eq!(ledger.outstanding(jan), Ok(shekels(5_000)));
        assert_eq!(ledger.outstanding(feb), Ok(shekels(5_000)));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_a_payment_releases_its_later_auto_applied_allocation() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 8_000);
        let feb = charge(&mut ledger, "2026-02", 5_000);
        assert_eq!(
            applied_records(ledger.allocations()),
            vec![(payment, jan, 5_000), (payment, feb, 3_000)]
        );

        reverse_on(&mut ledger, payment);

        assert_eq!(
            releases_since(&ledger, 2),
            vec![(0, payment, jan, 5_000), (1, payment, feb, 3_000)]
        );
        assert_eq!(live_minor(ledger.allocations(), 0), 0);
        assert_eq!(live_minor(ledger.allocations(), 1), 0);
        assert_eq!(ledger.outstanding(jan), Ok(shekels(5_000)));
        assert_eq!(ledger.outstanding(feb), Ok(shekels(5_000)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_an_allocated_rent_charge_reapplies_its_credit_to_the_next_open_charge() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let feb = charge(&mut ledger, "2026-02", 5_000);
        let payment = pay(&mut ledger, 5_000);

        reverse_on(&mut ledger, jan);

        assert_eq!(releases_since(&ledger, 1), vec![(0, payment, jan, 5_000)]);
        assert_eq!(
            ledger.allocations().last().map(|a| (
                a.kind(),
                a.credit_entry(),
                a.charge_entry(),
                a.amount()
            )),
            Some((AllocationKind::Applied, payment, feb, shekels(5_000)))
        );
        assert_eq!(ledger.outstanding(feb), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(jan), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_an_allocated_rent_charge_without_other_open_charges_leaves_credit() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 5_000);

        reverse_on(&mut ledger, jan);

        assert_eq!(ledger.unallocated(payment), Ok(shekels(5_000)));
        assert_eq!(ledger.credit(), Ok(shekels(5_000)));
        assert_eq!(
            ledger.post_rent_charge(period("2026-01"), date!(2026 - 07 - 02), shekels(5_000)),
            Ok(PostOutcome::AlreadyPosted)
        );
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_a_positive_opening_balance_frees_the_payment_for_rent() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 12 - 15), shekels(2_000), None)
            .unwrap();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 4_000);
        assert_eq!(ledger.outstanding(jan), Ok(shekels(3_000)));

        reverse_on(&mut ledger, opening);

        assert_eq!(ledger.outstanding(opening), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(jan), Ok(shekels(1_000)));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_a_negative_opening_balance_reopens_the_rent_it_paid() {
        let mut ledger = ledger();
        let opening = ledger
            .post_opening_balance(date!(2025 - 12 - 15), shekels(-1_500), None)
            .unwrap();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        assert_eq!(ledger.outstanding(jan), Ok(shekels(3_500)));

        reverse_on(&mut ledger, opening);

        assert_eq!(ledger.outstanding(jan), Ok(shekels(5_000)));
        assert_eq!(ledger.unallocated(opening), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_a_positive_adjustment_returns_its_credit_to_open_rent() {
        let mut ledger = ledger();
        let payment = pay(&mut ledger, 300);
        let fee = ledger
            .add_adjustment(date!(2026 - 06 - 02), shekels(250), "late fee")
            .unwrap();
        let jul = ledger
            .post_rent_charge(period("2026-07"), date!(2026 - 06 - 03), shekels(5_000))
            .unwrap();
        let PostOutcome::Posted(jul) = jul else {
            panic!("expected a posted charge");
        };
        assert_eq!(ledger.outstanding(jul), Ok(shekels(4_950)));

        reverse_on(&mut ledger, fee);

        assert_eq!(ledger.outstanding(fee), Ok(shekels(0)));
        assert_eq!(ledger.outstanding(jul), Ok(shekels(4_700)));
        assert_eq!(ledger.unallocated(payment), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversing_a_negative_adjustment_reopens_the_charge_it_paid() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let refund = ledger
            .add_adjustment(date!(2026 - 06 - 02), shekels(-700), "broken heater")
            .unwrap();
        assert_eq!(ledger.outstanding(jan), Ok(shekels(4_300)));

        reverse_on(&mut ledger, refund);

        assert_eq!(ledger.outstanding(jan), Ok(shekels(5_000)));
        assert_eq!(ledger.unallocated(refund), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn inv_b4_reversed_entry_never_pays_or_is_paid_again() {
        let mut ledger = ledger();
        let jan = charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 9_000);
        reverse_on(&mut ledger, payment);
        reverse_on(&mut ledger, jan);
        let after_reversals = ledger.allocations().len();

        let feb = charge(&mut ledger, "2026-02", 5_000);
        let refund = pay(&mut ledger, 2_000);
        ledger
            .add_adjustment(date!(2026 - 07 - 02), shekels(-500), "repair")
            .unwrap();

        assert!(ledger.allocations()[after_reversals..]
            .iter()
            .all(|a| !a.involves(payment) && !a.involves(jan)));
        assert_eq!(ledger.outstanding(feb), Ok(shekels(2_500)));
        assert_eq!(ledger.unallocated(refund), Ok(shekels(0)));
        assert_allocation_identities(&ledger);
    }

    #[test]
    fn correction_via_reversal_leaves_full_audit_trail_original_untouched() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 8_000);
        charge(&mut ledger, "2026-02", 5_000);
        let entries_before = ledger.entries().to_vec();
        let records_before = ledger.allocations().to_vec();
        let original = ledger.entries()[1].clone();

        let reversal = ledger
            .reverse(payment, date!(2026 - 07 - 01), Some("bounced".into()))
            .unwrap();

        assert!(ledger.entries().starts_with(&entries_before));
        assert!(ledger.allocations().starts_with(&records_before));
        assert_eq!(ledger.entries()[1], original);
        let reversal_entry = ledger.entries().last().unwrap();
        assert_eq!(reversal_entry.id(), reversal);
        assert_eq!(reversal_entry.reverses_entry_id(), Some(payment));
        let releases = releases_since(&ledger, records_before.len());
        assert_eq!(releases.len(), 2);
        for (position, credit_entry, charge_entry, amount) in releases {
            let released = &records_before[position];
            assert_eq!(released.kind(), AllocationKind::Applied);
            assert_eq!(
                (released.credit_entry(), released.charge_entry()),
                (credit_entry, charge_entry)
            );
            assert!(amount > 0 && amount <= live_minor(&records_before, position));
        }
    }

    #[test]
    fn failed_reversal_of_an_allocated_entry_leaves_entries_allocations_and_balance_unchanged() {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(0), None)
            .unwrap();
        charge(&mut ledger, "2026-01", 5_000);
        let payment = pay(&mut ledger, 8_000);
        charge(&mut ledger, "2026-02", 5_000);
        let (entries, allocations, balance) = (
            ledger.entries().to_vec(),
            ledger.allocations().to_vec(),
            ledger.balance(),
        );

        assert!(matches!(
            ledger.reverse(payment, date!(2025 - 12 - 31), None),
            Err(BillingError::DatedBeforeOpeningBalance { .. })
        ));
        assert_eq!(ledger.entries(), entries.as_slice());
        assert_eq!(ledger.allocations(), allocations.as_slice());
        assert_eq!(ledger.balance(), balance);
    }

    fn every_kind_ledger() -> LeaseLedger {
        let mut ledger = ledger();
        ledger
            .post_opening_balance(date!(2026 - 01 - 01), shekels(1_000), Some(String::new()))
            .unwrap();
        charge(&mut ledger, "2026-01", 5_000);
        let payment = ledger
            .record_payment(date!(2026 - 01 - 05), shekels(8_000), Some(String::new()))
            .unwrap();
        ledger
            .add_adjustment(date!(2026 - 01 - 06), shekels(500), "late fee")
            .unwrap();
        charge(&mut ledger, "2026-02", 5_000);
        ledger
            .reverse(payment, date!(2026 - 02 - 03), None)
            .unwrap();
        ledger
            .post_deposit_transfer(shekels(1_000), date!(2026 - 02 - 10))
            .unwrap();
        ledger
            .post_write_off(true, shekels(500), "tenant left", date!(2026 - 02 - 11))
            .unwrap();
        ledger
    }

    fn stored(id: u64, kind: EntryKind, minor: i64) -> LedgerEntryParts {
        LedgerEntryParts {
            id: LedgerEntryId::from_raw(id),
            kind,
            signed_amount: shekels(minor),
            period: None,
            date: date!(2026 - 01 - 10),
            note: None,
            payer: None,
            reverses_entry_id: None,
        }
    }

    fn stored_rent(id: u64, month: &str, minor: i64) -> LedgerEntryParts {
        LedgerEntryParts {
            period: Some(period(month)),
            ..stored(id, EntryKind::RentCharge, minor)
        }
    }

    fn stored_reversal(id: u64, target: u64, minor: i64) -> LedgerEntryParts {
        LedgerEntryParts {
            reverses_entry_id: Some(LedgerEntryId::from_raw(target)),
            ..stored(id, EntryKind::Reversal, minor)
        }
    }

    fn restore_entries(entries: Vec<LedgerEntryParts>) -> Result<LeaseLedger, BillingError> {
        LeaseLedger::restore(LeaseLedgerParts {
            lease_id: LeaseId::from_raw(1),
            currency: ils(),
            entries,
            allocations: Vec::new(),
        })
    }

    fn restore_with(edit: impl FnOnce(&mut LeaseLedgerParts)) -> Result<LeaseLedger, BillingError> {
        let mut parts = every_kind_ledger().to_parts();
        edit(&mut parts);
        LeaseLedger::restore(parts)
    }

    fn inconsistent(fault: InconsistentLedgerParts) -> Result<LeaseLedger, BillingError> {
        Err(BillingError::InconsistentParts(fault))
    }

    fn first_released(parts: &LeaseLedgerParts) -> usize {
        parts
            .allocations
            .iter()
            .position(|record| matches!(record.kind, AllocationKind::Released { .. }))
            .unwrap()
    }

    #[test]
    fn restore_round_trips_a_ledger_with_every_entry_kind_and_a_release() {
        let ledger = every_kind_ledger();
        let kinds: HashSet<EntryKind> = ledger.entries().iter().map(LedgerEntry::kind).collect();
        assert_eq!(kinds.len(), 7);
        assert!(ledger
            .allocations()
            .iter()
            .any(|record| matches!(record.kind(), AllocationKind::Released { .. })));

        let restored = LeaseLedger::restore(ledger.to_parts());

        assert_eq!(restored, Ok(ledger.clone()));
        assert_eq!(restored.unwrap().balance(), ledger.balance());
    }

    #[test]
    fn restore_accepts_a_reversed_write_off() {
        let mut written_off = ledger();
        written_off
            .post_rent_charge(period("2026-01"), date!(2026 - 01 - 01), shekels(450_000))
            .unwrap();
        let write_off = written_off
            .post_write_off(true, shekels(450_000), "tenant left", date!(2026 - 02 - 01))
            .unwrap();
        written_off
            .reverse(write_off, date!(2026 - 02 - 02), None)
            .unwrap();

        let restored = LeaseLedger::restore(written_off.to_parts()).unwrap();

        assert_eq!(restored.to_parts(), written_off.to_parts());
        assert!(restored.is_reversed(write_off));
    }

    #[test]
    fn restore_accepts_a_reversed_opening_balance() {
        let mut opened = ledger();
        let opening = opened
            .post_opening_balance(date!(2026 - 01 - 01), shekels(80_000), None)
            .unwrap();
        opened
            .reverse(opening, date!(2026 - 01 - 02), None)
            .unwrap();

        let restored = LeaseLedger::restore(opened.to_parts()).unwrap();

        assert_eq!(restored.to_parts(), opened.to_parts());
        assert!(restored.is_reversed(opening));
    }

    #[test]
    fn restore_round_trips_an_empty_ledger() {
        assert_eq!(LeaseLedger::restore(ledger().to_parts()), Ok(ledger()));
    }

    #[test]
    fn restore_keeps_empty_note_and_payer_distinct_from_none() {
        let restored = LeaseLedger::restore(every_kind_ledger().to_parts()).unwrap();
        let entry = |kind| {
            restored
                .entries()
                .iter()
                .find(|entry| entry.kind() == kind)
                .unwrap()
        };

        assert_eq!(entry(EntryKind::OpeningBalance).note(), Some(""));
        assert_eq!(entry(EntryKind::Payment).payer(), Some(""));
        assert_eq!(entry(EntryKind::Reversal).note(), None);
        assert_eq!(entry(EntryKind::RentCharge).payer(), None);
    }

    #[test]
    fn restore_recomputes_the_balance_from_the_entries() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        pay(&mut ledger, 2_000);

        let restored = LeaseLedger::restore(ledger.to_parts()).unwrap();

        assert_eq!(restored.balance(), shekels(3_000));
        assert_eq!(
            restored.outstanding(LedgerEntryId::from_raw(1)),
            Ok(shekels(3_000))
        );
    }

    #[test]
    fn inv_b1_restore_rejects_reversing_a_reversal() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_reversal(2, 1, -5_000),
            stored_reversal(3, 2, 5_000),
        ]);
        assert_eq!(
            result,
            Err(BillingError::CannotReverseReversal(
                LedgerEntryId::from_raw(2)
            ))
        );
    }

    #[test]
    fn inv_b1_restore_rejects_reversing_an_entry_twice() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_reversal(2, 1, -5_000),
            stored_reversal(3, 1, -5_000),
        ]);
        assert_eq!(
            result,
            Err(BillingError::AlreadyReversed(LedgerEntryId::from_raw(1)))
        );
    }

    #[test]
    fn inv_b1_restore_rejects_reversing_an_unknown_or_later_entry() {
        let result = restore_entries(vec![
            stored_reversal(1, 2, -5_000),
            stored_rent(2, "2026-01", 5_000),
        ]);
        assert_eq!(
            result,
            Err(BillingError::UnknownEntry(LedgerEntryId::from_raw(2)))
        );
    }

    #[test]
    fn inv_b2_restore_rejects_two_rent_charges_for_one_period() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_rent(2, "2026-01", 5_000),
        ]);
        assert_eq!(
            result,
            Err(BillingError::RentAlreadyPosted(period("2026-01")))
        );
    }

    #[test]
    fn inv_b2_restore_rejects_a_second_charge_for_a_reversed_period() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_reversal(2, 1, -5_000),
            stored_rent(3, "2026-01", 4_000),
        ]);
        assert_eq!(
            result,
            Err(BillingError::RentAlreadyPosted(period("2026-01")))
        );
    }

    #[test]
    fn inv_b3_restore_rejects_a_non_positive_rent_charge() {
        let result = restore_entries(vec![stored_rent(1, "2026-01", -5_000)]);
        assert_eq!(
            result,
            Err(BillingError::NonPositiveRentCharge(shekels(-5_000)))
        );
    }

    #[test]
    fn inv_b3_restore_rejects_an_allocation_paying_a_charge_more_than_it_owes() {
        let mut ledger = ledger();
        charge(&mut ledger, "2026-01", 5_000);
        pay(&mut ledger, 2_000);
        let mut parts = ledger.to_parts();
        parts.allocations[0].amount = shekels(6_000);

        let result = LeaseLedger::restore(parts);

        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::AllocationDiffersFromReplay { position: 0 })
        );
    }

    #[test]
    fn inv_b4_restore_rejects_a_payment_stored_as_a_charge() {
        let result = restore_entries(vec![stored(1, EntryKind::Payment, 3_000)]);
        assert_eq!(
            result,
            Err(BillingError::NonPositivePayment(shekels(-3_000)))
        );
    }

    #[test]
    fn inv_b4_restore_rejects_credit_left_unapplied_while_a_charge_is_open() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored(2, EntryKind::Payment, -2_000),
        ]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::AllocationDiffersFromReplay { position: 0 })
        );
    }

    #[test]
    fn inv_b5_restore_rejects_an_entry_in_a_foreign_currency() {
        let result = restore_entries(vec![LedgerEntryParts {
            signed_amount: dollars(5_000),
            ..stored_rent(1, "2026-01", 0)
        }]);
        assert_eq!(result, Err(foreign_currency()));
    }

    #[test]
    fn inv_b9_restore_rejects_a_write_off_larger_than_what_was_owed() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            LedgerEntryParts {
                note: Some("tenant left".to_owned()),
                ..stored(2, EntryKind::WriteOff, -6_000)
            },
        ]);
        assert_eq!(
            result,
            Err(BillingError::ExceedsOutstanding {
                amount: shekels(6_000),
                outstanding: shekels(5_000),
            })
        );
    }

    #[test]
    fn inv_b9_restore_rejects_a_write_off_without_a_reason() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored(2, EntryKind::WriteOff, -1_000),
        ]);
        assert_eq!(result, Err(BillingError::MissingWriteOffReason));
    }

    #[test]
    fn inv_b10_restore_rejects_an_opening_balance_that_is_not_first() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored(2, EntryKind::OpeningBalance, 1_000),
        ]);
        assert_eq!(result, Err(BillingError::OpeningBalanceNotFirst));
    }

    #[test]
    fn inv_b10_restore_rejects_an_entry_dated_before_the_opening_balance() {
        let result = restore_entries(vec![
            LedgerEntryParts {
                date: date!(2026 - 02 - 01),
                ..stored(1, EntryKind::OpeningBalance, 1_000)
            },
            stored(2, EntryKind::Payment, -500),
        ]);
        assert_eq!(
            result,
            Err(BillingError::DatedBeforeOpeningBalance {
                date: date!(2026 - 01 - 10),
                opening: date!(2026 - 02 - 01),
            })
        );
    }

    #[test]
    fn inconsistent_parts_entry_ids_with_a_gap() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_rent(3, "2026-02", 5_000),
        ]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::EntryIdOutOfSequence {
                position: 1,
                expected: LedgerEntryId::from_raw(2),
                found: LedgerEntryId::from_raw(3),
            })
        );
    }

    #[test]
    fn inconsistent_parts_entry_ids_out_of_order() {
        let result = restore_entries(vec![
            stored_rent(2, "2026-01", 5_000),
            stored_rent(1, "2026-02", 5_000),
        ]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::EntryIdOutOfSequence {
                position: 0,
                expected: LedgerEntryId::from_raw(1),
                found: LedgerEntryId::from_raw(2),
            })
        );
    }

    #[test]
    fn inconsistent_parts_release_of_a_missing_allocation() {
        let mut released = 0;
        let result = restore_with(|parts| {
            released = first_released(parts);
            parts.allocations[released].kind = AllocationKind::Released { allocation: 99 };
        });
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::ReleaseOfMissingAllocation {
                position: released,
                released: 99,
            })
        );
    }

    #[test]
    fn inconsistent_parts_release_of_its_own_or_a_later_allocation() {
        for offset in [0, 1] {
            let mut position = 0;
            let result = restore_with(|parts| {
                position = first_released(parts);
                let later = (position + offset).min(parts.allocations.len() - 1);
                parts.allocations[position].kind = AllocationKind::Released { allocation: later };
            });
            assert!(matches!(
                result,
                Err(BillingError::InconsistentParts(
                    InconsistentLedgerParts::ReleaseOfLaterAllocation { position: p, .. }
                )) if p == position
            ));
        }
    }

    #[test]
    fn inconsistent_parts_allocation_differing_only_in_amount() {
        let mut position = 0;
        let result = restore_with(|parts| {
            position = parts.allocations.len() - 1;
            let last = &mut parts.allocations[position];
            last.amount = last.amount.checked_add(shekels(1)).unwrap();
        });
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::AllocationDiffersFromReplay { position })
        );
    }

    #[test]
    fn inconsistent_parts_allocation_missing_or_extra() {
        let ledger = every_kind_ledger();
        let count = ledger.allocations().len();
        let missing = restore_with(|parts| {
            parts.allocations.pop();
        });
        let extra = restore_with(|parts| {
            let last = parts.allocations[count - 1];
            parts.allocations.push(last);
        });
        let fault = InconsistentLedgerParts::AllocationDiffersFromReplay {
            position: count - 1,
        };
        assert_eq!(missing, inconsistent(fault.clone()));
        assert!(matches!(
            extra,
            Err(BillingError::InconsistentParts(
                InconsistentLedgerParts::AllocationDiffersFromReplay { position }
            )) if position == count
        ));
    }

    #[test]
    fn inconsistent_parts_rent_charge_without_a_period() {
        let result = restore_entries(vec![stored(1, EntryKind::RentCharge, 5_000)]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::RentChargeWithoutPeriod(
                LedgerEntryId::from_raw(1)
            ))
        );
    }

    #[test]
    fn inconsistent_parts_reversal_without_a_target() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored(2, EntryKind::Reversal, -5_000),
        ]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::ReversalWithoutTarget(
                LedgerEntryId::from_raw(2)
            ))
        );
    }

    #[test]
    fn inconsistent_parts_reversal_not_mirroring_its_target() {
        let result = restore_entries(vec![
            stored_rent(1, "2026-01", 5_000),
            stored_reversal(2, 1, -4_000),
        ]);
        assert_eq!(
            result,
            inconsistent(InconsistentLedgerParts::EntryDiffersFromReplay(
                LedgerEntryId::from_raw(2)
            ))
        );
    }

    #[test]
    fn inconsistent_parts_entry_with_a_field_its_command_never_sets() {
        let id = LedgerEntryId::from_raw(2);
        let fault = inconsistent(InconsistentLedgerParts::EntryDiffersFromReplay(id));
        let payment_reversing = LedgerEntryParts {
            reverses_entry_id: Some(LedgerEntryId::from_raw(1)),
            ..stored(2, EntryKind::Payment, -1_000)
        };
        let payment_with_period = LedgerEntryParts {
            period: Some(period("2026-01")),
            ..stored(2, EntryKind::Payment, -1_000)
        };
        let adjustment_with_payer = LedgerEntryParts {
            note: Some("fee".to_owned()),
            payer: Some("Dana".to_owned()),
            ..stored(2, EntryKind::Adjustment, 300)
        };
        for second in [
            payment_reversing,
            payment_with_period,
            adjustment_with_payer,
        ] {
            let result = restore_entries(vec![stored_rent(1, "2026-01", 5_000), second]);
            assert_eq!(result, fault);
        }
    }
}
