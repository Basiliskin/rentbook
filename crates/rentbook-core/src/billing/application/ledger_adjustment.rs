use time::Date;

use crate::application::AppError;
use crate::billing::domain::BillingError;
use crate::leasing::application::LeaseTermsQuery;
use crate::shared::{LeaseId, LedgerEntryId, Money};

use super::lease_account::open_ledger;
use super::ports::{LeaseLedgerRepository, LeaseTrackingRepository};

pub(super) const MAX_NOTE_CHARS: usize = 2000;

/// What an Adjustment does to what the tenant owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentEffect {
    OwesMore,
    OwesLess,
}

/// A correction as the landlord enters it: `amount` is always positive and `effect` says which
/// way it counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    pub date: Date,
    pub amount: Money,
    pub effect: AdjustmentEffect,
    pub note: String,
}

impl Adjustment {
    fn signed_amount(&self) -> Result<Money, BillingError> {
        if !self.amount.is_positive() {
            return Err(BillingError::NonPositiveAdjustment(self.amount));
        }
        match self.effect {
            AdjustmentEffect::OwesMore => Ok(self.amount),
            AdjustmentEffect::OwesLess => Ok(self.amount.checked_neg()?),
        }
    }
}

/// Records an Adjustment on a lease that is billed (INV-B22), dated no later than today
/// (INV-B23). A Pending opening balance is written first and its record removed, in the same
/// unit of work. These limits are not in `LeaseLedger::add_adjustment`, which also runs when a
/// stored ledger is loaded.
pub fn add_lease_adjustment(
    terms: &dyn LeaseTermsQuery,
    ledgers: &mut dyn LeaseLedgerRepository,
    tracking: &mut dyn LeaseTrackingRepository,
    lease_id: LeaseId,
    adjustment: Adjustment,
    today: Date,
) -> Result<LedgerEntryId, AppError> {
    terms
        .lease_standing(lease_id)?
        .ok_or(AppError::LeaseNotFound(lease_id))?;
    if adjustment.date > today {
        return Err(BillingError::AdjustmentInFuture.into());
    }
    let signed_amount = adjustment.signed_amount()?;
    if adjustment.note.chars().count() > MAX_NOTE_CHARS {
        return Err(BillingError::AdjustmentNoteTooLong.into());
    }
    let currency = signed_amount.currency();
    let mut ledger = open_ledger(terms, &*ledgers, tracking, lease_id, currency, today)?;
    let entry = ledger.add_adjustment(adjustment.date, signed_amount, &adjustment.note)?;
    ledgers.save(ledger)?;
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;
    use crate::billing::application::one_lease::{lease_id, shekels, OneLease, RENT_MINOR};
    use crate::billing::application::{ArrearsRow, OverdueCharge};
    use crate::billing::domain::{EntryKind, LeaseTracking};
    use crate::shared::RentPeriod;

    const TODAY: Date = date!(2026 - 01 - 10);

    fn owes(effect: AdjustmentEffect, minor: i64) -> Adjustment {
        Adjustment {
            date: TODAY,
            amount: shekels(minor),
            effect,
            note: "broken lock".into(),
        }
    }

    fn owes_more(minor: i64) -> Adjustment {
        owes(AdjustmentEffect::OwesMore, minor)
    }

    fn adjust_id(
        lease: &mut OneLease,
        id: LeaseId,
        adjustment: Adjustment,
        today: Date,
    ) -> Result<LedgerEntryId, AppError> {
        lease.run(|terms, ledgers, tracking| {
            add_lease_adjustment(terms, ledgers, tracking, id, adjustment, today)
        })
    }

    fn adjust(lease: &mut OneLease, adjustment: Adjustment) -> Result<LedgerEntryId, AppError> {
        adjust_id(lease, lease_id(), adjustment, TODAY)
    }

    fn refused(error: BillingError) -> Result<LedgerEntryId, AppError> {
        Err(error.into())
    }

    fn pending() -> LeaseTracking {
        LeaseTracking::Pending {
            tracking_start: date!(2026 - 01 - 05),
            opening_balance: shekels(80_000),
        }
    }

    fn overdue(charge: u64, month: &str, minor: i64, aging_days: i64) -> Vec<ArrearsRow> {
        vec![ArrearsRow {
            lease_id: lease_id(),
            overdue: vec![OverdueCharge {
                charge_id: Some(LedgerEntryId::from_raw(charge)),
                period: RentPeriod::parse(month).unwrap(),
                outstanding: shekels(minor),
                aging_days,
            }],
        }]
    }

    #[test]
    fn the_same_amount_is_stored_with_the_sign_of_its_effect() {
        for (effect, signed) in [
            (AdjustmentEffect::OwesMore, 20_000),
            (AdjustmentEffect::OwesLess, -20_000),
        ] {
            let mut lease = OneLease::active(1);

            let id = adjust(&mut lease, owes(effect, 20_000)).unwrap();

            let ledger = lease.ledger().unwrap();
            let [stored] = ledger.entries() else {
                panic!("expected one entry, got {:?}", ledger.entries());
            };
            assert_eq!(stored.id(), id);
            assert_eq!(stored.kind(), EntryKind::Adjustment);
            assert_eq!(stored.signed_amount(), shekels(signed));
            assert_eq!(stored.date(), TODAY);
            assert_eq!(stored.note(), Some("broken lock"));
        }
    }

    #[test]
    fn an_unknown_lease_is_not_found_even_when_the_date_is_wrong_too() {
        let unknown = LeaseId::from_raw(99);
        let mut lease = OneLease::active(1);
        let in_future = Adjustment {
            date: date!(2026 - 01 - 11),
            ..owes_more(20_000)
        };

        for adjustment in [owes_more(20_000), in_future] {
            assert_eq!(
                adjust_id(&mut lease, unknown, adjustment, TODAY),
                Err(AppError::LeaseNotFound(unknown))
            );
        }
        assert_eq!(lease.ledger(), None);
    }

    #[test]
    fn inv_b22_a_held_or_unbilled_lease_refuses_an_adjustment() {
        let mut held = OneLease::active(1);
        held.track(LeaseTracking::Held);
        assert_eq!(
            adjust(&mut held, owes_more(20_000)),
            refused(BillingError::LeaseNeedsTrackingStart)
        );
        assert_eq!(held.ledger(), None);
        assert_eq!(held.tracking(), Some(LeaseTracking::Held));

        let mut draft = OneLease::draft(1);
        draft.track(pending());
        assert_eq!(
            adjust(&mut draft, owes_more(20_000)),
            refused(BillingError::LeaseNotBilledYet)
        );
        assert_eq!(draft.ledger(), None);
        assert_eq!(draft.tracking(), Some(pending()));
    }

    #[test]
    fn inv_b22_an_ended_lease_that_was_billed_accepts_an_adjustment() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        lease.end(TODAY);

        adjust(&mut lease, owes_more(20_000)).unwrap();

        assert_eq!(
            lease.ledger().unwrap().balance(),
            shekels(RENT_MINOR + 20_000)
        );
    }

    #[test]
    fn inv_b23_an_adjustment_dated_after_today_is_refused() {
        let mut lease = OneLease::active(1);
        lease.track(pending());
        let tomorrow = Adjustment {
            date: date!(2026 - 01 - 11),
            ..owes_more(20_000)
        };

        assert_eq!(
            adjust(&mut lease, tomorrow),
            refused(BillingError::AdjustmentInFuture)
        );
        assert_eq!(lease.ledger(), None);
        assert_eq!(lease.tracking(), Some(pending()));

        assert!(adjust(&mut lease, owes_more(20_000)).is_ok());
    }

    #[test]
    fn a_zero_or_negative_amount_or_a_blank_note_is_refused_and_stores_nothing() {
        let mut lease = OneLease::active(1);
        lease.post_rent(TODAY);
        let before = lease.ledger();
        let blank = Adjustment {
            note: "  ".into(),
            ..owes_more(20_000)
        };

        for minor in [0, -20_000] {
            for effect in [AdjustmentEffect::OwesMore, AdjustmentEffect::OwesLess] {
                assert_eq!(
                    adjust(&mut lease, owes(effect, minor)),
                    refused(BillingError::NonPositiveAdjustment(shekels(minor)))
                );
            }
        }
        assert_eq!(
            adjust(&mut lease, blank),
            refused(BillingError::MissingAdjustmentNote)
        );
        assert_eq!(lease.ledger(), before);
    }

    #[test]
    fn a_note_holds_at_most_2000_characters_not_bytes() {
        let mut lease = OneLease::active(1);
        lease.track(pending());
        let with_note = |chars: usize| Adjustment {
            note: "ש".repeat(chars),
            ..owes_more(20_000)
        };

        assert_eq!(
            adjust(&mut lease, with_note(MAX_NOTE_CHARS + 1)),
            refused(BillingError::AdjustmentNoteTooLong)
        );
        assert_eq!(lease.ledger(), None);
        assert_eq!(lease.tracking(), Some(pending()));

        assert!(adjust(&mut lease, with_note(MAX_NOTE_CHARS)).is_ok());
    }

    #[test]
    fn a_pending_opening_balance_is_written_first_and_its_record_removed() {
        let mut lease = OneLease::active(1);
        lease.track(pending());

        adjust(&mut lease, owes_more(20_000)).unwrap();

        let amounts: Vec<_> = lease
            .ledger()
            .unwrap()
            .entries()
            .iter()
            .map(|entry| (entry.kind(), entry.signed_amount()))
            .collect();
        assert_eq!(
            amounts,
            [
                (EntryKind::OpeningBalance, shekels(80_000)),
                (EntryKind::Adjustment, shekels(20_000)),
            ]
        );
        assert_eq!(lease.tracking(), None);
    }

    #[test]
    fn a_date_before_the_opening_balance_is_refused_and_stores_nothing() {
        let mut lease = OneLease::active(1);
        lease.track(pending());
        let too_early = Adjustment {
            date: date!(2026 - 01 - 04),
            ..owes_more(20_000)
        };

        assert_eq!(
            adjust(&mut lease, too_early),
            refused(BillingError::DatedBeforeOpeningBalance {
                date: date!(2026 - 01 - 04),
                opening: date!(2026 - 01 - 05),
            })
        );
        assert_eq!(lease.ledger(), None);
        assert_eq!(lease.tracking(), Some(pending()));
    }

    #[test]
    fn owing_more_after_the_months_due_day_is_overdue_at_once() {
        let mut lease = OneLease::active(1);

        adjust(&mut lease, owes_more(20_000)).unwrap();

        assert_eq!(
            lease.arrears(TODAY).arrears,
            overdue(1, "2026-01", 20_000, 9)
        );
    }

    #[test]
    fn owing_more_before_the_months_due_day_is_overdue_only_after_it() {
        let mut lease = OneLease::active(20);

        adjust(&mut lease, owes_more(20_000)).unwrap();

        assert_eq!(lease.arrears(TODAY).arrears, []);
        assert_eq!(lease.arrears(date!(2026 - 01 - 20)).arrears, []);
        assert_eq!(
            lease.arrears(date!(2026 - 01 - 21)).arrears,
            overdue(1, "2026-01", 20_000, 1)
        );
    }

    #[test]
    fn owing_less_pays_the_oldest_charge_first_and_is_never_overdue() {
        let today = date!(2026 - 02 - 10);
        let mut lease = OneLease::active(1);
        assert_eq!(lease.post_rent(today), 2);
        let owes_less = Adjustment {
            date: today,
            ..owes(AdjustmentEffect::OwesLess, RENT_MINOR + 50_000)
        };

        adjust_id(&mut lease, lease_id(), owes_less, today).unwrap();

        assert_eq!(
            lease.arrears(today).arrears,
            overdue(2, "2026-02", RENT_MINOR - 50_000, 9)
        );
    }
}
