use time::macros::date;
use time::Date;

use crate::application::AppError;
use crate::billing::domain::{
    BillingError, DeductionKind, DepositAccount, DepositEntry, DepositEntryId, DepositError,
    EntryKind, LeaseTracking,
};
use crate::shared::{DocumentId, LeaseId, LedgerEntryId, RentPeriod};

use super::ports::{DepositAccountRepository, DepositAccountRepositoryError};
use super::settled_lease::{
    active_lease, cancelled_lease, deduction, document, draft_lease, ended_lease, entry, lease_id,
    renewed_lease, shekels, signed_lease, SettledLease, HELD, MOVE_OUT, RENT, TODAY,
};
use super::NewDeductionKind::{Cleaning, Damage, Other, UnpaidRent};
use super::{
    record_deduction, record_refund, reverse_settlement, DepositLine, DepositView, NewDeduction,
    NewRefund, SettlementStores,
};

const TOMORROW: Date = date!(2026 - 12 - 11);
const YESTERDAY: Date = date!(2026 - 12 - 09);

fn refused<T>(error: DepositError) -> Result<T, AppError> {
    Err(AppError::Deposit(error))
}

fn ledger_entry(raw: u64) -> LedgerEntryId {
    LedgerEntryId::from_raw(raw)
}

/// Deducts and refunds on `on`, checking that both answer alike and that a refusal stores nothing.
fn settle_both_ways(world: &mut SettledLease, on: Date) -> Result<(), AppError> {
    let before = world.stored();
    let deducted = world.deduct(Damage, 1_000, on, &[1]).map(|_| ());
    if deducted.is_err() {
        assert_eq!(world.stored(), before);
    }
    let before = world.stored();
    let refunded = world.refund(1_000, on).map(|_| ());
    if refunded.is_err() {
        assert_eq!(world.stored(), before);
    }
    assert_eq!(deducted, refunded);
    deducted
}

/// Fails only when the deposit account is saved, after the ledger was.
struct SaveFails<'a>(&'a mut dyn DepositAccountRepository);

fn disk_full() -> DepositAccountRepositoryError {
    DepositAccountRepositoryError::Storage("disk full".into())
}

impl DepositAccountRepository for SaveFails<'_> {
    fn get(
        &self,
        lease_id: LeaseId,
    ) -> Result<Option<DepositAccount>, DepositAccountRepositoryError> {
        self.0.get(lease_id)
    }
    fn save(&mut self, _: DepositAccount) -> Result<(), DepositAccountRepositoryError> {
        Err(disk_full())
    }
    fn add_evidence(
        &mut self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
        documents: &[DocumentId],
    ) -> Result<(), DepositAccountRepositoryError> {
        self.0.add_evidence(lease_id, deduction, documents)
    }
    fn evidence_of(
        &self,
        lease_id: LeaseId,
        deduction: DepositEntryId,
    ) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        self.0.evidence_of(lease_id, deduction)
    }
    fn deductions_proved_by(
        &self,
        document: DocumentId,
    ) -> Result<Vec<(LeaseId, DepositEntryId)>, DepositAccountRepositoryError> {
        self.0.deductions_proved_by(document)
    }
    fn live_evidence(&self) -> Result<Vec<DocumentId>, DepositAccountRepositoryError> {
        self.0.live_evidence()
    }
    fn remove_evidence(
        &mut self,
        document: DocumentId,
    ) -> Result<(), DepositAccountRepositoryError> {
        self.0.remove_evidence(document)
    }
}

fn settle_with_failing_save(
    world: &mut SettledLease,
    use_case: impl FnOnce(SettlementStores<'_>) -> Result<DepositView, AppError>,
) {
    let outcome = world.settle(|stores| {
        let mut deposits = SaveFails(stores.deposits);
        use_case(SettlementStores {
            terms: stores.terms,
            deposits: &mut deposits,
            ledgers: stores.ledgers,
            tracking: stores.tracking,
            documents: stores.documents,
        })
    });
    assert_eq!(outcome, Err(disk_full().into()));
}

#[test]
fn inv_b26_no_settlement_before_the_move_out_date_or_on_a_lease_still_running() {
    let (start, end) = (date!(2026 - 01 - 01), date!(2026 - 12 - 31));
    let leases = [
        ("draft", draft_lease(start, end)),
        ("signed", signed_lease(start, end)),
        ("active", active_lease(start, end)),
        ("holdover", active_lease(start, date!(2026 - 09 - 30))),
        ("renewed", renewed_lease()),
        ("moving out tomorrow", ended_lease(TOMORROW)),
    ];

    for (name, lease) in leases {
        let mut world = SettledLease::holding(lease);
        assert_eq!(
            settle_both_ways(&mut world, TODAY),
            refused(DepositError::SettlementNotAllowedYet),
            "{name}"
        );
        assert!(!view(&mut world).can_settle, "{name}");
    }
}

#[test]
fn inv_b26_settlement_is_allowed_from_the_move_out_date_and_at_once_when_cancelled() {
    let leases = [
        ("moved out yesterday", ended_lease(YESTERDAY)),
        ("moved out today", ended_lease(TODAY)),
        ("cancelled", cancelled_lease()),
    ];

    for (name, lease) in leases {
        let mut world = SettledLease::holding(lease);
        assert!(view(&mut world).can_settle, "{name}");
        assert_eq!(settle_both_ways(&mut world, TODAY), Ok(()), "{name}");
    }
}

fn view(world: &mut SettledLease) -> DepositView {
    world
        .settle(|stores| super::deposit_view(stores.terms, &*stores.deposits, lease_id(), TODAY))
        .unwrap()
}

#[test]
fn inv_b27_a_settlement_is_dated_from_the_move_out_date_through_today() {
    let mut world = SettledLease::ended();

    assert_eq!(settle_both_ways(&mut world, MOVE_OUT), Ok(()));
    assert_eq!(settle_both_ways(&mut world, TODAY), Ok(()));
    assert_eq!(
        settle_both_ways(&mut world, date!(2026 - 11 - 30)),
        refused(DepositError::SettlementBeforeMoveOut)
    );
    assert_eq!(
        settle_both_ways(&mut world, TOMORROW),
        refused(DepositError::SettlementInFuture)
    );
}

#[test]
fn inv_b27_a_cancelled_lease_takes_any_date_up_to_today() {
    let mut world = SettledLease::holding(cancelled_lease());

    assert_eq!(settle_both_ways(&mut world, date!(2020 - 02 - 29)), Ok(()));
    assert_eq!(settle_both_ways(&mut world, TODAY), Ok(()));
    assert_eq!(
        settle_both_ways(&mut world, TOMORROW),
        refused(DepositError::SettlementInFuture)
    );
}

#[test]
fn inv_b27_a_december_date_entered_in_january_is_kept_on_the_deduction_the_transfer_and_a_refund() {
    let (january, december) = (date!(2027 - 01 - 04), date!(2026 - 12 - 20));
    let mut world = SettledLease::owing(&["2026-11"]);

    world
        .settle(|stores| {
            let kept = deduction(UnpaidRent, 100_000, december, &[]);
            record_deduction(stores, lease_id(), kept, january)
        })
        .unwrap();
    world
        .settle(|stores| {
            let refund = NewRefund {
                amount: shekels(100_000),
                paid_on: december,
                note: None,
            };
            record_refund(stores, lease_id(), refund, january)
        })
        .unwrap();

    let stored = world.stored();
    let entries = stored.deposit.entries();
    assert!(matches!(&entries[1], DepositEntry::Deduction(kept) if kept.on == december));
    assert!(matches!(&entries[2], DepositEntry::Refund(refund) if refund.paid_on == december));
    assert_eq!(stored.ledger.unwrap().entries()[1].date(), december);
}

#[test]
fn inv_b8_an_unpaid_rent_deduction_pays_the_oldest_charge_first_with_its_own_date() {
    let mut world = SettledLease::owing(&["2026-10", "2026-11"]);

    let recorded = world.deduct(UnpaidRent, 500_000, MOVE_OUT, &[]).unwrap();

    assert_eq!(recorded.held, shekels(HELD - 500_000));
    let ledger = world.ledger();
    assert_eq!(ledger.entries().len(), 3);
    let transfer = &ledger.entries()[2];
    assert_eq!(transfer.kind(), EntryKind::DepositTransfer);
    assert_eq!(transfer.signed_amount(), shekels(-500_000));
    assert_eq!(transfer.date(), MOVE_OUT);
    assert_eq!(ledger.outstanding(ledger_entry(1)), Ok(shekels(0)));
    assert_eq!(
        ledger.outstanding(ledger_entry(2)),
        Ok(shekels(2 * RENT - 500_000))
    );
    assert_eq!(
        recorded.lines[1],
        DepositLine::Deduction {
            entry_id: entry(2),
            kind: DeductionKind::UnpaidRent {
                deposit_transfer: transfer.id()
            },
            amount: shekels(500_000),
            on: MOVE_OUT,
            note: None,
            evidence: Vec::new(),
            reversed: false,
            can_undo: true,
        }
    );
    assert_eq!(world.live_evidence(), Vec::new());
}

fn pending(tracking_start: Date) -> LeaseTracking {
    LeaseTracking::Pending {
        tracking_start,
        opening_balance: shekels(300_000),
    }
}

#[test]
fn inv_b8_a_pending_opening_balance_is_written_first_and_paid_in_the_same_run() {
    let mut world = SettledLease::ended();
    world.track(pending(date!(2026 - 11 - 01)));

    world.deduct(UnpaidRent, 200_000, TODAY, &[]).unwrap();

    let stored = world.stored();
    let ledger = stored.ledger.unwrap();
    let kinds: Vec<EntryKind> = ledger.entries().iter().map(|entry| entry.kind()).collect();
    assert_eq!(
        kinds,
        [EntryKind::OpeningBalance, EntryKind::DepositTransfer]
    );
    assert_eq!(ledger.total_outstanding(), Ok(shekels(100_000)));
    assert_eq!(stored.tracking, None);
}

#[test]
fn inv_b8_a_refused_unpaid_rent_deduction_stores_nothing() {
    let owing = || SettledLease::owing(&["2026-11"]);
    let mut opened_after_move_out = SettledLease::ended();
    opened_after_move_out.track(pending(date!(2026 - 12 - 05)));
    let mut pending_and_too_much = SettledLease::ended();
    pending_and_too_much.track(pending(date!(2026 - 11 - 01)));
    let cases = [
        (
            owing(),
            deduction(UnpaidRent, RENT + 1, TODAY, &[]),
            BillingError::ExceedsOutstanding {
                amount: shekels(RENT + 1),
                outstanding: shekels(RENT),
            }
            .into(),
        ),
        (
            pending_and_too_much,
            deduction(UnpaidRent, 300_001, TODAY, &[]),
            BillingError::ExceedsOutstanding {
                amount: shekels(300_001),
                outstanding: shekels(300_000),
            }
            .into(),
        ),
        (
            SettledLease::ended(),
            deduction(UnpaidRent, 1_000, TODAY, &[]),
            BillingError::NoOpenCharge.into(),
        ),
        (
            opened_after_move_out,
            deduction(UnpaidRent, 1_000, date!(2026 - 12 - 04), &[]),
            BillingError::DatedBeforeOpeningBalance {
                date: date!(2026 - 12 - 04),
                opening: date!(2026 - 12 - 05),
            }
            .into(),
        ),
        (
            SettledLease::holding(cancelled_lease()),
            deduction(UnpaidRent, 1_000, TODAY, &[]),
            BillingError::LeaseNotBilledYet.into(),
        ),
        (
            owing(),
            deduction(UnpaidRent, 1_000, TODAY, &[1]),
            DepositError::EvidenceOnUnpaidRent.into(),
        ),
    ];

    for (mut world, asked, error) in cases {
        let before = world.stored();
        let outcome = world.settle(|stores| record_deduction(stores, lease_id(), asked, TODAY));
        assert_eq!(outcome, Err(error));
        assert_eq!(world.stored(), before);
    }
}

#[test]
fn inv_b8_when_the_deposit_cannot_be_saved_the_transfer_is_not_stored_either() {
    let mut world = SettledLease::ended();
    world.track(pending(date!(2026 - 11 - 01)));
    let before = world.stored();

    settle_with_failing_save(&mut world, |stores| {
        let kept = deduction(UnpaidRent, 200_000, TODAY, &[]);
        record_deduction(stores, lease_id(), kept, TODAY)
    });

    assert_eq!(world.stored(), before);
    assert_eq!(before.ledger, None);
    assert_eq!(before.tracking, Some(pending(date!(2026 - 11 - 01))));
}

#[test]
fn inv_b8_damage_cleaning_and_other_leave_the_ledger_and_arrears_alone() {
    let mut world = SettledLease::owing(&["2026-10", "2026-11"]);
    let (ledger, arrears) = (world.ledger(), world.arrears());
    assert!(!arrears.arrears.is_empty());

    for kind in [Damage, Cleaning, Other] {
        world.deduct(kind, 1_000, TODAY, &[1]).unwrap();
    }

    assert_eq!(world.ledger(), ledger);
    assert_eq!(world.arrears(), arrears);
    assert_eq!(view(&mut world).held, shekels(HELD - 3_000));
}

#[test]
fn undoing_unpaid_rent_after_a_payment_was_undone_leaves_both_months_owed() {
    let mut world = SettledLease::owing(&["2026-10", "2026-11"]);
    world.change_ledger(|ledger| {
        ledger
            .record_payment(MOVE_OUT, shekels(RENT), None)
            .unwrap();
    });
    world.deduct(UnpaidRent, 300_000, TODAY, &[]).unwrap();
    world.change_ledger(|ledger| {
        ledger.reverse(ledger_entry(3), TODAY, None).unwrap();
    });
    assert_eq!(
        world.owed(),
        [("2026-10", RENT), ("2026-11", RENT - 300_000)]
    );

    let undone = world.undo(2).unwrap();

    assert_eq!(world.owed(), [("2026-10", RENT), ("2026-11", RENT)]);
    assert_eq!(world.ledger().credit(), Ok(shekels(0)));
    assert_eq!(undone.held, shekels(HELD));
}

#[test]
fn undoing_unpaid_rent_after_the_rent_it_paid_was_undone_takes_back_the_moved_money() {
    let mut world = SettledLease::owing(&["2026-10", "2026-11"]);
    world.deduct(UnpaidRent, 300_000, TODAY, &[]).unwrap();
    world.change_ledger(|ledger| {
        ledger.reverse(ledger_entry(1), TODAY, None).unwrap();
    });
    assert_eq!(world.owed(), [("2026-11", RENT - 300_000)]);

    let undone = world.undo(2).unwrap();

    assert_eq!(world.owed(), [("2026-11", RENT)]);
    assert_eq!(world.ledger().credit(), Ok(shekels(0)));
    assert_eq!(undone.held, shekels(HELD));
}

#[test]
fn undoing_unpaid_rent_whose_money_became_credit_takes_the_credit_away() {
    let mut world = SettledLease::owing(&["2026-10"]);
    world.deduct(UnpaidRent, 300_000, TODAY, &[]).unwrap();
    world.change_ledger(|ledger| {
        ledger.reverse(ledger_entry(1), TODAY, None).unwrap();
    });
    assert_eq!(world.ledger().credit(), Ok(shekels(300_000)));

    let undone = world.undo(2).unwrap();

    assert_eq!(world.owed(), []);
    assert_eq!(world.ledger().credit(), Ok(shekels(0)));
    assert_eq!(undone.held, shekels(HELD));
}

#[test]
fn undoing_one_of_two_equal_deductions_reverses_its_own_transfer() {
    let mut world = SettledLease::owing(&["2026-10"]);
    world.deduct(UnpaidRent, 100_000, TODAY, &[]).unwrap();
    world.deduct(UnpaidRent, 100_000, TODAY, &[]).unwrap();

    world.undo(2).unwrap();

    let ledger = world.ledger();
    assert!(ledger.is_reversed(ledger_entry(2)));
    assert!(!ledger.is_reversed(ledger_entry(3)));
    assert_eq!(world.owed(), [("2026-10", RENT - 100_000)]);
}

#[test]
fn inv_b25_only_a_deduction_or_refund_not_yet_undone_can_be_undone() {
    let mut world = SettledLease::owing(&["2026-10"]);
    world.deduct(UnpaidRent, 100_000, TODAY, &[]).unwrap();
    world.refund(50_000, TODAY).unwrap();
    world.undo(2).unwrap();
    let refunded_back = world.undo(3).unwrap();
    assert_eq!(refunded_back.held, shekels(HELD));
    let before = world.stored();

    let cases = [
        (2, DepositError::SettlementAlreadyReversed),
        (3, DepositError::SettlementAlreadyReversed),
        (1, DepositError::NotADeductionOrRefund),
        (4, DepositError::CannotReverseDepositReversal),
        (5, DepositError::CannotReverseDepositReversal),
        (9, DepositError::UnknownDepositEntry),
    ];
    for (raw, error) in cases {
        assert_eq!(world.undo(raw), refused(error));
        assert_eq!(world.stored(), before);
    }
    assert!(!EntryKind::DepositTransfer.can_be_undone());
}

#[test]
fn an_undo_is_dated_today_on_both_sides_and_stores_neither_when_one_fails() {
    let mut world = SettledLease::owing(&["2026-10"]);
    world.deduct(UnpaidRent, 100_000, MOVE_OUT, &[]).unwrap();
    let before = world.stored();

    settle_with_failing_save(&mut world, |stores| {
        reverse_settlement(stores, lease_id(), entry(2), TODAY)
    });
    assert_eq!(world.stored(), before);

    let undone = world.undo(2).unwrap();
    assert_eq!(
        undone.lines[2],
        DepositLine::DeductionReversal {
            entry_id: entry(3),
            reverses: entry(2),
            on: TODAY,
        }
    );
    let ledger = world.ledger();
    let reversal = ledger.entries().last().unwrap();
    assert_eq!(reversal.kind(), EntryKind::Reversal);
    assert_eq!(reversal.date(), TODAY);
}

#[test]
fn inv_b7_damage_cleaning_and_other_need_stored_evidence() {
    let mut world = SettledLease::ended();
    let before = world.stored();

    for kind in [Damage, Cleaning, Other] {
        assert_eq!(
            world.deduct(kind, 1_000, TODAY, &[]),
            refused(DepositError::MissingEvidence)
        );
        assert_eq!(
            world.deduct(kind, 1_000, TODAY, &[1, 42]),
            Err(AppError::DocumentNotFound(document(42)))
        );
        assert_eq!(world.stored(), before);
    }
}

#[test]
fn inv_b7_the_same_document_given_twice_is_one_piece_of_evidence() {
    let mut world = SettledLease::ended();

    let recorded = world.deduct(Damage, 1_000, TODAY, &[2, 1, 2]).unwrap();

    let shown = &recorded.lines[1];
    assert!(
        matches!(shown, DepositLine::Deduction { evidence, .. }
            if *evidence == [document(1), document(2)]),
        "{shown:?}"
    );
    assert_eq!(world.live_evidence(), [document(1), document(2)]);
}

#[test]
fn a_settlement_over_what_is_held_or_with_too_long_a_note_stores_nothing() {
    let mut world = SettledLease::owing(&["2026-10", "2026-11"]);
    let before = world.stored();
    let with_note = |chars: usize| NewDeduction {
        note: Some("é".repeat(chars)),
        ..deduction(Damage, 1_000, TODAY, &[1])
    };

    let cases = [
        (
            world.deduct(UnpaidRent, HELD + 1, TODAY, &[]).map(|_| ()),
            DepositError::SettlementExceedsHeld,
        ),
        (
            world.refund(HELD + 1, TODAY).map(|_| ()),
            DepositError::SettlementExceedsHeld,
        ),
        (
            world.refund(0, TODAY).map(|_| ()),
            DepositError::NonPositiveSettlement,
        ),
        (
            world
                .settle(|stores| record_deduction(stores, lease_id(), with_note(2_001), TODAY))
                .map(|_| ()),
            DepositError::SettlementNoteTooLong,
        ),
    ];
    for (outcome, error) in cases {
        assert_eq!(outcome, refused(error));
    }
    assert_eq!(world.stored(), before);

    assert!(world
        .settle(|stores| record_deduction(stores, lease_id(), with_note(2_000), TODAY))
        .is_ok());
}

#[test]
fn an_unknown_lease_is_not_found_by_every_settlement_use_case() {
    let mut world = SettledLease::ended();
    let unknown = LeaseId::from_raw(42);
    let missing = Err(AppError::LeaseNotFound(unknown));
    let refund = NewRefund {
        amount: shekels(1),
        paid_on: TODAY,
        note: None,
    };

    assert_eq!(
        world.settle(|stores| {
            record_deduction(stores, unknown, deduction(Damage, 1, TODAY, &[1]), TODAY)
        }),
        missing
    );
    assert_eq!(
        world.settle(|stores| record_refund(stores, unknown, refund, TODAY)),
        missing
    );
    assert_eq!(
        world.settle(|stores| reverse_settlement(stores, unknown, entry(1), TODAY)),
        missing
    );
}

#[test]
fn the_view_says_which_lines_can_be_undone() {
    let mut world = SettledLease::ended();
    assert_eq!(undoable(&view(&mut world)), [(1, true)]);

    let recorded = world.deduct(Damage, 1_000, TODAY, &[1]).unwrap();
    assert_eq!(undoable(&recorded), [(1, false), (2, true)]);

    let undone = world.undo(2).unwrap();
    assert_eq!(undoable(&undone), [(1, true), (2, false)]);
    assert_eq!(world.live_evidence(), Vec::new());
}

/// Entry id and can-undo flag of every line that is not a reversal.
fn undoable(view: &DepositView) -> Vec<(u64, bool)> {
    view.lines
        .iter()
        .filter_map(|line| match line {
            DepositLine::Hold {
                entry_id, can_undo, ..
            }
            | DepositLine::Deduction {
                entry_id, can_undo, ..
            }
            | DepositLine::Refund {
                entry_id, can_undo, ..
            } => Some((entry_id.raw(), *can_undo)),
            _ => None,
        })
        .collect()
}

impl SettledLease {
    /// Each month still owed and how much of it.
    fn owed(&mut self) -> Vec<(&'static str, i64)> {
        let ledger = self.ledger();
        ["2026-10", "2026-11"]
            .into_iter()
            .filter_map(|month| {
                let period = RentPeriod::parse(month).unwrap();
                let charge = ledger
                    .open_charges()
                    .unwrap()
                    .into_iter()
                    .find(|charge| charge.period() == period)?;
                Some((month, charge.outstanding().minor()))
            })
            .collect()
    }
}
