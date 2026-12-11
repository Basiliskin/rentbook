use std::borrow::Borrow;
use std::collections::HashSet;

use time::Date;

use crate::shared::{LedgerEntryId, Money, RentPeriod, RentPeriodError};

use super::errors::BillingError;
use super::ledger_entry::{EntryKind, LedgerEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocationKind {
    Applied,
    /// Cancels part or all of the Applied record at this position in the records list.
    Released {
        allocation: usize,
    },
}

/// Part of one credit-side entry's amount applied to one Charge, or the release of such a
/// part. Records are only ever appended; a Release cancels an earlier record instead of
/// editing it, and repeats that record's credit and charge entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocation {
    kind: AllocationKind,
    credit_entry: LedgerEntryId,
    charge_entry: LedgerEntryId,
    amount: Money,
}

/// Every value of a stored allocation record, as `LeaseLedger::restore` takes it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllocationParts {
    pub kind: AllocationKind,
    pub credit_entry: LedgerEntryId,
    pub charge_entry: LedgerEntryId,
    pub amount: Money,
}

impl From<AllocationParts> for Allocation {
    fn from(parts: AllocationParts) -> Self {
        Self {
            kind: parts.kind,
            credit_entry: parts.credit_entry,
            charge_entry: parts.charge_entry,
            amount: parts.amount,
        }
    }
}

impl Allocation {
    fn applied(credit_entry: LedgerEntryId, charge_entry: LedgerEntryId, amount: Money) -> Self {
        Self {
            kind: AllocationKind::Applied,
            credit_entry,
            charge_entry,
            amount,
        }
    }

    fn release_of(allocation: usize, applied: &Allocation, amount: Money) -> Self {
        Self {
            kind: AllocationKind::Released { allocation },
            credit_entry: applied.credit_entry,
            charge_entry: applied.charge_entry,
            amount,
        }
    }

    pub fn to_parts(&self) -> AllocationParts {
        AllocationParts {
            kind: self.kind,
            credit_entry: self.credit_entry,
            charge_entry: self.charge_entry,
            amount: self.amount,
        }
    }

    pub fn kind(&self) -> AllocationKind {
        self.kind
    }

    pub fn credit_entry(&self) -> LedgerEntryId {
        self.credit_entry
    }

    pub fn charge_entry(&self) -> LedgerEntryId {
        self.charge_entry
    }

    /// Always greater than zero, for an Applied record and a Release alike.
    pub fn amount(&self) -> Money {
        self.amount
    }

    pub(super) fn involves(&self, entry: LedgerEntryId) -> bool {
        self.credit_entry == entry || self.charge_entry == entry
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Charge,
    Credit,
}

fn side_of(entry: &LedgerEntry) -> Option<Side> {
    let amount = entry.signed_amount();
    match entry.kind() {
        EntryKind::RentCharge => Some(Side::Charge),
        EntryKind::Payment | EntryKind::WriteOff | EntryKind::DepositTransfer => Some(Side::Credit),
        EntryKind::Adjustment | EntryKind::OpeningBalance if amount.is_positive() => {
            Some(Side::Charge)
        }
        EntryKind::Adjustment | EntryKind::OpeningBalance if amount.is_negative() => {
            Some(Side::Credit)
        }
        EntryKind::Adjustment | EntryKind::OpeningBalance | EntryKind::Reversal => None,
    }
}

/// The RentPeriod an opening balance covers: the month before tracking started, i.e. the
/// month containing trackingStart − 1 day.
pub fn opening_balance_period(tracking_start: Date) -> Result<RentPeriod, BillingError> {
    let day_before = tracking_start
        .previous_day()
        .ok_or(RentPeriodError::OutOfRange {
            year: tracking_start.year(),
            month: u8::from(tracking_start.month()),
        })?;
    Ok(RentPeriod::of(day_before)?)
}

/// The RentPeriod a Charge sorts under; a positive OpeningBalance sorts under
/// [`opening_balance_period`].
fn sort_period(entry: &LedgerEntry) -> Result<RentPeriod, BillingError> {
    if let Some(period) = entry.period() {
        return Ok(period);
    }
    match entry.kind() {
        EntryKind::OpeningBalance => opening_balance_period(entry.date()),
        EntryKind::RentCharge
        | EntryKind::Adjustment
        | EntryKind::Payment
        | EntryKind::Reversal
        | EntryKind::WriteOff
        | EntryKind::DepositTransfer => Ok(RentPeriod::of(entry.date())?),
    }
}

/// Applied amounts minus released amounts over the selected records.
fn live_sum(
    records: &[Allocation],
    zero: Money,
    selects: impl Fn(&Allocation) -> bool,
) -> Result<Money, BillingError> {
    records
        .iter()
        .filter(|record| selects(record))
        .try_fold(zero, |sum, record| match record.kind {
            AllocationKind::Applied => sum.checked_add(record.amount),
            AllocationKind::Released { .. } => sum.checked_sub(record.amount),
        })
        .map_err(BillingError::from)
}

/// What is left of the Applied record at `position` after the Releases of it.
fn live_amount(records: &[Allocation], position: usize) -> Result<Money, BillingError> {
    let applied = records[position].amount;
    let released = live_sum(records, Money::zero(applied.currency()), |record| {
        record.kind
            == AllocationKind::Released {
                allocation: position,
            }
    })?;
    Ok(applied.checked_add(released)?)
}

fn open_charge_amount(entry: &LedgerEntry, records: &[Allocation]) -> Result<Money, BillingError> {
    let amount = entry.signed_amount();
    let allocated = live_sum(records, Money::zero(amount.currency()), |record| {
        record.charge_entry == entry.id()
    })?;
    Ok(amount.checked_sub(allocated)?)
}

fn open_credit_amount(entry: &LedgerEntry, records: &[Allocation]) -> Result<Money, BillingError> {
    let amount = entry.signed_amount().checked_neg()?;
    let allocated = live_sum(records, Money::zero(amount.currency()), |record| {
        record.credit_entry == entry.id()
    })?;
    Ok(amount.checked_sub(allocated)?)
}

fn find<E: Borrow<LedgerEntry>>(
    entries: &[E],
    id: LedgerEntryId,
) -> Result<&LedgerEntry, BillingError> {
    entries
        .iter()
        .map(Borrow::borrow)
        .find(|entry| entry.id() == id)
        .ok_or(BillingError::UnknownEntry(id))
}

fn active<E: Borrow<LedgerEntry>>(entries: &[E]) -> impl Iterator<Item = &LedgerEntry> {
    let reversed: HashSet<LedgerEntryId> = entries
        .iter()
        .filter_map(|entry| entry.borrow().reverses_entry_id())
        .collect();
    entries
        .iter()
        .map(Borrow::borrow)
        .filter(move |entry| !reversed.contains(&entry.id()))
}

fn is_reversed<E: Borrow<LedgerEntry>>(entries: &[E], id: LedgerEntryId) -> bool {
    entries
        .iter()
        .any(|entry| entry.borrow().reverses_entry_id() == Some(id))
}

/// What is still owed on one Charge: its amount minus the live allocations to it (INV-B3).
/// A reversed Charge owes nothing.
pub(super) fn outstanding<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
    charge: LedgerEntryId,
) -> Result<Money, BillingError> {
    let entry = find(entries, charge)?;
    if side_of(entry) != Some(Side::Charge) {
        return Err(BillingError::NotACharge(charge));
    }
    if is_reversed(entries, charge) {
        return Ok(Money::zero(entry.signed_amount().currency()));
    }
    open_charge_amount(entry, records)
}

/// The part of one credit-side entry not yet applied to any Charge (INV-B4). A reversed
/// entry holds no Credit.
pub(super) fn unallocated<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
    credit_entry: LedgerEntryId,
) -> Result<Money, BillingError> {
    let entry = find(entries, credit_entry)?;
    if side_of(entry) != Some(Side::Credit) {
        return Err(BillingError::NotCreditSide(credit_entry));
    }
    if is_reversed(entries, credit_entry) {
        return Ok(Money::zero(entry.signed_amount().currency()));
    }
    open_credit_amount(entry, records)
}

/// The total unallocated amount over every credit-side entry that has not been reversed.
pub(super) fn credit<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
    zero: Money,
) -> Result<Money, BillingError> {
    active(entries)
        .filter(|entry| side_of(entry) == Some(Side::Credit))
        .try_fold(zero, |sum, entry| {
            Ok(sum.checked_add(open_credit_amount(entry, records)?)?)
        })
}

/// One Release for every Applied record from or to `reversed` that still has a live
/// amount, in record order.
pub(super) fn release(
    records: &[Allocation],
    reversed: LedgerEntryId,
) -> Result<Vec<Allocation>, BillingError> {
    let mut releases = Vec::new();
    for (position, record) in records.iter().enumerate() {
        if record.kind != AllocationKind::Applied || !record.involves(reversed) {
            continue;
        }
        let live = live_amount(records, position)?;
        if live.is_positive() {
            releases.push(Allocation::release_of(position, record, live));
        }
    }
    Ok(releases)
}

/// A Charge that still has something owed on it, and the RentPeriod it sorts under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenCharge {
    charge_id: LedgerEntryId,
    period: RentPeriod,
    outstanding: Money,
}

impl OpenCharge {
    pub fn charge_id(&self) -> LedgerEntryId {
        self.charge_id
    }

    pub fn period(&self) -> RentPeriod {
        self.period
    }

    pub fn outstanding(&self) -> Money {
        self.outstanding
    }
}

struct OpenCredit {
    id: LedgerEntryId,
    remaining: Money,
}

fn smaller(a: Money, b: Money) -> Money {
    if a.minor() <= b.minor() {
        a
    } else {
        b
    }
}

/// Every Charge that is not reversed and still has something owed, oldest first: by
/// RentPeriod, then LedgerEntryId.
pub(super) fn open_charges<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
) -> Result<Vec<OpenCharge>, BillingError> {
    let mut charges = Vec::new();
    for entry in active(entries).filter(|entry| side_of(entry) == Some(Side::Charge)) {
        let outstanding = open_charge_amount(entry, records)?;
        if outstanding.is_positive() {
            charges.push(OpenCharge {
                charge_id: entry.id(),
                period: sort_period(entry)?,
                outstanding,
            });
        }
    }
    charges.sort_by_key(|charge| (charge.period, charge.charge_id));
    Ok(charges)
}

fn open_credits<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
) -> Result<Vec<OpenCredit>, BillingError> {
    let mut credits = Vec::new();
    for entry in active(entries).filter(|entry| side_of(entry) == Some(Side::Credit)) {
        let remaining = open_credit_amount(entry, records)?;
        if remaining.is_positive() {
            credits.push(OpenCredit {
                id: entry.id(),
                remaining,
            });
        }
    }
    credits.sort_by_key(|credit| credit.id);
    Ok(credits)
}

/// The new Allocation records that leave no open Charge and Credit together: the oldest
/// credit-side entry with Credit (by LedgerEntryId) pays the oldest open Charge
/// (by RentPeriod, then LedgerEntryId) until one side runs out.
pub(super) fn settle<E: Borrow<LedgerEntry>>(
    entries: &[E],
    records: &[Allocation],
) -> Result<Vec<Allocation>, BillingError> {
    let mut charges = open_charges(entries, records)?;
    let mut credits = open_credits(entries, records)?;

    let mut new_records = Vec::new();
    let mut charges = charges.iter_mut().peekable();
    let mut credits = credits.iter_mut().peekable();
    while let (Some(charge), Some(credit)) = (charges.peek_mut(), credits.peek_mut()) {
        let amount = smaller(charge.outstanding, credit.remaining);
        new_records.push(Allocation::applied(credit.id, charge.charge_id, amount));
        charge.outstanding = charge.outstanding.checked_sub(amount)?;
        credit.remaining = credit.remaining.checked_sub(amount)?;
        if charge.outstanding.is_zero() {
            charges.next();
        }
        if credit.remaining.is_zero() {
            credits.next();
        }
    }
    Ok(new_records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::domain::ledger_entry::NewEntry;
    use crate::shared::Currency;
    use time::macros::date;
    use time::Date;

    fn shekels(minor: i64) -> Money {
        let ils = Currency::new("ILS").unwrap();
        Money::new(minor, ils, ils).unwrap()
    }

    fn entry(id: u64, kind: EntryKind, minor: i64, date: Date) -> LedgerEntry {
        LedgerEntry::new(
            LedgerEntryId::from_raw(id),
            NewEntry::new(kind, shekels(minor), date),
        )
    }

    fn id(raw: u64) -> LedgerEntryId {
        LedgerEntryId::from_raw(raw)
    }

    #[test]
    fn opening_balance_period_is_the_month_before_tracking_start_across_a_year_end() {
        assert_eq!(
            opening_balance_period(date!(2026 - 03 - 01)),
            Ok(RentPeriod::parse("2026-02").unwrap())
        );
        assert_eq!(
            opening_balance_period(date!(2026 - 03 - 15)),
            Ok(RentPeriod::parse("2026-03").unwrap())
        );
        assert_eq!(
            opening_balance_period(date!(2027 - 01 - 01)),
            Ok(RentPeriod::parse("2026-12").unwrap())
        );
    }

    #[test]
    fn opening_balance_sorts_under_the_month_before_tracking_start() {
        let mid_month = entry(1, EntryKind::OpeningBalance, 100, date!(2025 - 03 - 15));
        let first_of_month = entry(1, EntryKind::OpeningBalance, 100, date!(2025 - 03 - 01));

        assert_eq!(
            sort_period(&mid_month),
            RentPeriod::parse("2025-03").map_err(Into::into)
        );
        assert_eq!(
            sort_period(&first_of_month),
            RentPeriod::parse("2025-02").map_err(Into::into)
        );
    }

    #[test]
    fn adjustment_sorts_under_the_month_of_its_date() {
        let adjustment = entry(1, EntryKind::Adjustment, 100, date!(2025 - 07 - 31));

        assert_eq!(
            sort_period(&adjustment),
            RentPeriod::parse("2025-07").map_err(Into::into)
        );
    }

    #[test]
    fn opening_balance_on_the_earliest_date_has_no_period_and_errors() {
        let earliest = entry(1, EntryKind::OpeningBalance, 100, Date::MIN);

        assert!(matches!(
            sort_period(&earliest),
            Err(BillingError::Period(_))
        ));
    }

    #[test]
    fn entries_are_classified_by_kind_and_sign() {
        let day = date!(2025 - 01 - 01);
        let cases = [
            (EntryKind::RentCharge, 100, Some(Side::Charge)),
            (EntryKind::Payment, -100, Some(Side::Credit)),
            (EntryKind::Adjustment, 100, Some(Side::Charge)),
            (EntryKind::Adjustment, -100, Some(Side::Credit)),
            (EntryKind::OpeningBalance, 100, Some(Side::Charge)),
            (EntryKind::OpeningBalance, -100, Some(Side::Credit)),
            (EntryKind::OpeningBalance, 0, None),
            (EntryKind::Reversal, -100, None),
            (EntryKind::WriteOff, -100, Some(Side::Credit)),
            (EntryKind::DepositTransfer, -100, Some(Side::Credit)),
        ];
        for (kind, minor, expected) in cases {
            assert_eq!(
                side_of(&entry(1, kind, minor, day)),
                expected,
                "{kind:?} {minor}"
            );
        }
    }

    #[test]
    fn inv_b4_settle_never_allocates_more_than_either_side_holds() {
        let day = date!(2025 - 01 - 01);
        let entries = [
            entry(1, EntryKind::RentCharge, 300, day),
            entry(2, EntryKind::Adjustment, 200, day),
            entry(3, EntryKind::Payment, -250, day),
            entry(4, EntryKind::Payment, -400, day),
        ];

        let records = settle(&entries, &[]).unwrap();

        assert_eq!(
            records,
            vec![
                Allocation::applied(id(3), id(1), shekels(250)),
                Allocation::applied(id(4), id(1), shekels(50)),
                Allocation::applied(id(4), id(2), shekels(200)),
            ]
        );
        assert!(records.iter().all(|record| record.amount().is_positive()));
        assert_eq!(unallocated(&entries, &records, id(4)), Ok(shekels(150)));
        assert_eq!(settle(&entries, &records), Ok(Vec::new()));
    }

    #[test]
    fn settle_skips_reversed_entries() {
        let day = date!(2025 - 01 - 01);
        let mut reversal = NewEntry::new(EntryKind::Reversal, shekels(-300), day);
        reversal.reverses_entry_id = Some(id(1));
        let entries = [
            entry(1, EntryKind::RentCharge, 300, day),
            LedgerEntry::new(id(2), reversal),
            entry(3, EntryKind::RentCharge, 100, day),
            entry(4, EntryKind::Payment, -500, day),
        ];

        let records = settle(&entries, &[]).unwrap();

        assert_eq!(
            records,
            vec![Allocation::applied(id(4), id(3), shekels(100))]
        );
    }

    #[test]
    fn release_cancels_every_live_record_of_the_entry_in_record_order() {
        let records = [
            Allocation::applied(id(3), id(1), shekels(300)),
            Allocation::applied(id(4), id(1), shekels(50)),
            Allocation::applied(id(3), id(2), shekels(200)),
            Allocation::release_of(
                2,
                &Allocation::applied(id(3), id(2), shekels(200)),
                shekels(80),
            ),
        ];

        assert_eq!(
            release(&records, id(3)),
            Ok(vec![
                Allocation::release_of(0, &records[0], shekels(300)),
                Allocation::release_of(2, &records[2], shekels(120)),
            ])
        );
        assert_eq!(
            release(&records, id(1)),
            Ok(vec![
                Allocation::release_of(0, &records[0], shekels(300)),
                Allocation::release_of(1, &records[1], shekels(50)),
            ])
        );
    }

    #[test]
    fn release_skips_fully_released_records_and_unrelated_entries() {
        let applied = Allocation::applied(id(3), id(1), shekels(300));
        let records = [applied, Allocation::release_of(0, &applied, shekels(300))];

        assert_eq!(release(&records, id(3)), Ok(Vec::new()));
        assert_eq!(release(&records, id(9)), Ok(Vec::new()));
    }

    #[test]
    fn released_amounts_no_longer_count_as_allocated() {
        let day = date!(2025 - 01 - 01);
        let entries = [
            entry(1, EntryKind::RentCharge, 300, day),
            entry(2, EntryKind::Payment, -500, day),
        ];
        let applied = Allocation::applied(id(2), id(1), shekels(300));
        let records = [applied, Allocation::release_of(0, &applied, shekels(100))];

        assert_eq!(outstanding(&entries, &records, id(1)), Ok(shekels(100)));
        assert_eq!(unallocated(&entries, &records, id(2)), Ok(shekels(300)));
        assert_eq!(
            settle(&entries, &records),
            Ok(vec![Allocation::applied(id(2), id(1), shekels(100))])
        );
    }
}
