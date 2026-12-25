use time::Date;

use crate::application::AppError;
use crate::billing::domain::BillingError;
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{LeaseId, LedgerEntryId};

use super::ports::LeaseLedgerRepository;

/// Undoes one ledger entry by appending its Reversal, dated today and with no note; the entry
/// itself stays. Only some kinds may be undone (INV-B21). That limit is not in
/// `LeaseLedger::reverse`, which also runs when a stored ledger is loaded.
pub fn reverse_lease_entry(
    terms: &dyn LeaseTermsQuery,
    ledgers: &mut dyn LeaseLedgerRepository,
    lease_id: LeaseId,
    entry_id: LedgerEntryId,
    today: Date,
) -> Result<LedgerEntryId, AppError> {
    terms
        .lease_standing(lease_id)?
        .ok_or(AppError::LeaseNotFound(lease_id))?;
    let unknown = BillingError::UnknownEntry(entry_id);
    let mut ledger = ledgers.get(lease_id)?.ok_or(unknown.clone())?;
    let kind = ledger
        .entries()
        .iter()
        .find(|entry| entry.id() == entry_id)
        .ok_or(unknown)?
        .kind();
    if !kind.can_be_undone() {
        return Err(BillingError::EntryCannotBeUndone(entry_id).into());
    }
    let reversal = ledger.reverse(entry_id, today, None)?;
    ledgers.save(ledger)?;
    Ok(reversal)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::billing::application::one_lease::{lease_id, shekels, OneLease, RENT_MINOR};
    use crate::billing::application::{write_off, ArrearsRow, InCreditRow, OverdueCharge};
    use crate::billing::domain::EntryKind;
    use crate::shared::{FixedClock, RentPeriod};

    const TODAY: Date = date!(2026 - 01 - 10);
    const FEBRUARY: Date = date!(2026 - 02 - 10);

    fn entry(raw: u64) -> LedgerEntryId {
        LedgerEntryId::from_raw(raw)
    }

    fn undo_on(
        lease: &mut OneLease,
        id: LeaseId,
        entry_id: LedgerEntryId,
        today: Date,
    ) -> Result<LedgerEntryId, AppError> {
        lease.run(|terms, ledgers, _| reverse_lease_entry(terms, ledgers, id, entry_id, today))
    }

    fn undo(lease: &mut OneLease, raw: u64) -> Result<LedgerEntryId, AppError> {
        undo_on(lease, lease_id(), entry(raw), TODAY)
    }

    fn refused(error: BillingError) -> Result<LedgerEntryId, AppError> {
        Err(error.into())
    }

    fn overdue_january() -> Vec<ArrearsRow> {
        vec![ArrearsRow {
            lease_id: lease_id(),
            overdue: vec![OverdueCharge {
                charge_id: Some(entry(1)),
                period: RentPeriod::parse("2026-01").unwrap(),
                outstanding: shekels(RENT_MINOR),
                aging_days: 9,
            }],
        }]
    }

    /// An Ended lease with rent posted through `today`, of which one month is written off.
    fn one_month_written_off(today: Date) -> OneLease {
        let mut lease = OneLease::active(1);
        lease.post_rent(today);
        lease.end(today);
        lease
            .run(|terms, ledgers, _| {
                write_off(
                    terms,
                    ledgers,
                    &FixedClock::new(today),
                    lease_id(),
                    shekels(RENT_MINOR),
                    "tenant left",
                )
            })
            .unwrap();
        lease
    }

    #[test]
    fn inv_b21_only_payments_rent_charges_and_adjustments_can_be_undone() {
        let expected = [
            (EntryKind::OpeningBalance, false),
            (EntryKind::RentCharge, true),
            (EntryKind::Payment, true),
            (EntryKind::Adjustment, true),
            (EntryKind::WriteOff, false),
            (EntryKind::DepositTransfer, false),
            (EntryKind::Reversal, false),
        ];
        let every_kind = || {
            let mut lease = OneLease::active(1);
            lease.store_ledger(|ledger| {
                let january = RentPeriod::parse("2026-01").unwrap();
                ledger
                    .post_opening_balance(date!(2026 - 01 - 01), shekels(80_000), None)
                    .unwrap();
                ledger
                    .post_rent_charge(january, date!(2026 - 01 - 01), shekels(RENT_MINOR))
                    .unwrap();
                ledger.record_payment(TODAY, shekels(10_000), None).unwrap();
                ledger
                    .add_adjustment(TODAY, shekels(20_000), "broken lock")
                    .unwrap();
                ledger
                    .post_write_off(true, shekels(10_000), "tenant left", TODAY)
                    .unwrap();
                ledger
                    .post_deposit_transfer(shekels(10_000), TODAY)
                    .unwrap();
                let mistake = ledger
                    .add_adjustment(TODAY, shekels(5_000), "typed twice")
                    .unwrap();
                ledger.reverse(mistake, TODAY, None).unwrap();
            });
            lease
        };

        for (kind, undoable) in expected {
            let mut lease = every_kind();
            let before = lease.ledger();
            let line = lease
                .view()
                .lines
                .into_iter()
                .find(|line| line.kind == kind)
                .unwrap();
            let id = line.entry_id.unwrap();

            let result = undo_on(&mut lease, lease_id(), id, TODAY);

            assert_eq!(line.can_undo, undoable, "{kind:?}");
            if undoable {
                assert_eq!(result, Ok(entry(9)), "{kind:?}");
            } else {
                assert_eq!(
                    result,
                    refused(BillingError::EntryCannotBeUndone(id)),
                    "{kind:?}"
                );
                assert_eq!(lease.ledger(), before, "{kind:?}");
            }
        }
    }

    #[test]
    fn undo_keeps_every_entry_and_appends_one_reversal_dated_today_without_a_note() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        lease.pay(200_000, TODAY);
        let before = lease.ledger().unwrap();
        let tomorrow = date!(2026 - 01 - 11);

        let id = undo_on(&mut lease, lease_id(), entry(2), tomorrow).unwrap();

        let after = lease.ledger().unwrap();
        let (reversal, earlier) = after.entries().split_last().unwrap();
        assert_eq!(earlier, before.entries());
        assert_eq!(reversal.id(), id);
        assert_eq!(reversal.kind(), EntryKind::Reversal);
        assert_eq!(reversal.reverses_entry_id(), Some(entry(2)));
        assert_eq!(reversal.signed_amount(), shekels(200_000));
        assert_eq!(reversal.date(), tomorrow);
        assert_eq!(reversal.note(), None);
    }

    #[test]
    fn a_second_undo_is_refused_and_stores_nothing() {
        let mut lease = OneLease::active(1);
        lease.pay(200_000, TODAY);
        undo(&mut lease, 1).unwrap();
        let before = lease.ledger();

        assert_eq!(
            undo(&mut lease, 1),
            refused(BillingError::AlreadyReversed(entry(1)))
        );
        assert_eq!(lease.ledger(), before);
    }

    #[test]
    fn an_unknown_lease_or_entry_is_refused_and_stores_nothing() {
        let unknown = LeaseId::from_raw(99);
        let mut lease = OneLease::active(1);
        assert_eq!(
            undo(&mut lease, 1),
            refused(BillingError::UnknownEntry(entry(1)))
        );
        assert_eq!(lease.ledger(), None);

        lease.post_rent(TODAY);
        let before = lease.ledger();
        assert_eq!(
            undo(&mut lease, 7),
            refused(BillingError::UnknownEntry(entry(7)))
        );
        assert_eq!(
            undo_on(&mut lease, unknown, entry(1), TODAY),
            Err(AppError::LeaseNotFound(unknown))
        );
        assert_eq!(lease.ledger(), before);
    }

    #[test]
    fn undoing_a_payment_makes_the_rent_it_paid_overdue_again() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        lease.pay(RENT_MINOR, TODAY);
        assert_eq!(lease.arrears(TODAY).arrears, []);

        undo(&mut lease, 2).unwrap();

        assert_eq!(lease.arrears(TODAY).arrears, overdue_january());
    }

    #[test]
    fn undoing_a_paid_rent_charge_leaves_credit_and_the_month_is_not_billed_again() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        lease.pay(RENT_MINOR, TODAY);

        undo(&mut lease, 1).unwrap();

        let in_credit = [InCreditRow {
            lease_id: lease_id(),
            credit: shekels(RENT_MINOR),
        }];
        assert_eq!(lease.arrears(TODAY).in_credit, in_credit);
        assert_eq!(lease.post_rent(TODAY), 0);
        assert_eq!(lease.arrears(TODAY).in_credit, in_credit);
    }

    #[test]
    fn undoing_a_written_off_charge_moves_the_money_to_another_open_charge() {
        let mut lease = one_month_written_off(FEBRUARY);
        let february = lease.arrears(FEBRUARY).arrears;
        assert_eq!(february[0].overdue[0].charge_id, Some(entry(2)));
        assert_eq!(february[0].overdue[0].outstanding, shekels(RENT_MINOR));

        undo_on(&mut lease, lease_id(), entry(1), FEBRUARY).unwrap();

        let ledger = lease.ledger().unwrap();
        assert_eq!(ledger.outstanding(entry(2)), Ok(shekels(0)));
        assert_eq!(ledger.credit(), Ok(shekels(0)));
        assert_eq!(lease.arrears(FEBRUARY).arrears, []);
    }

    #[test]
    fn undoing_the_only_written_off_charge_leaves_the_money_as_credit() {
        let mut lease = one_month_written_off(TODAY);

        undo(&mut lease, 1).unwrap();

        assert_eq!(lease.ledger().unwrap().credit(), Ok(shekels(RENT_MINOR)));
    }

    #[test]
    fn a_rent_charge_due_later_this_month_can_be_undone_today() {
        let mut lease = OneLease::active(20);
        lease.post_rent(TODAY);
        let due = lease.ledger().unwrap().entries()[0].date();
        assert_eq!(due, date!(2026 - 01 - 20));

        undo(&mut lease, 1).unwrap();

        assert_eq!(lease.ledger().unwrap().balance(), shekels(0));
        assert_eq!(lease.arrears(date!(2026 - 01 - 21)).arrears, []);
    }

    #[test]
    fn a_line_of_an_ended_lease_can_be_undone() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        lease.pay(RENT_MINOR, TODAY);
        lease.end(TODAY);

        undo(&mut lease, 2).unwrap();

        assert_eq!(lease.arrears(TODAY).arrears, overdue_january());
    }
}
