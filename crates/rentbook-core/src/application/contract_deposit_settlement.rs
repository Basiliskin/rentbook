//! Deposit settlement cases of the unit-of-work contract, listed in
//! [`unit_of_work_contract!`](crate::unit_of_work_contract).

use time::{Date, Month};

use crate::billing::application::{
    record_deduction, record_refund, reverse_settlement, DepositView, NewDeduction,
    NewDeductionKind, NewRefund, SettlementStores,
};
use crate::billing::domain::{
    Deduction, DeductionKind, DeductionReversal, DepositAccount, DepositEntry, DepositEntryId,
    DepositError, DepositHold, EntryKind, LeaseLedger, LeaseTracking, Refund, RefundReversal,
};
use crate::documents::application::{
    browse_documents, bulk_link_documents, unlink_document, DocumentBrowse, DocumentFilter,
    DocumentQuery, LinkChange, LinkedState, RepositoryLinkedEntities,
};
use crate::documents::domain::{
    Document, DocumentLink, DocumentsError, EntityKind, FileType, ViewableKind,
};
use crate::leasing::application::RepositoryLeaseTerms;
use crate::leasing::domain::{Lease, NewLease};
use crate::shared::{
    Currency, DateRange, DocumentId, LeaseId, LedgerEntryId, Money, RentPeriod, TenantId, UnitId,
};

use super::contract::{document_on, typed_document, UnitOfWorkHarness};
use super::{
    browse_stored_documents, delete_stored_document, delete_stored_documents, AppError,
    StoredDocumentBrowse, UnitOfWorkTransaction,
};

/// Ended with two months of rent unpaid.
const OWING: u64 = 1;
/// Ended with an opening balance still Pending and no ledger yet.
const PENDING: u64 = 2;
const HELD: i64 = 600_000;
const RENT: i64 = 450_000;
const OPENING: i64 = 300_000;

fn shekels(minor: i64) -> Money {
    let ils = Currency::new("ILS").unwrap();
    Money::new(minor, ils, ils).unwrap()
}

fn on(month: Month, day: u8) -> Date {
    Date::from_calendar_date(2026, month, day).unwrap()
}

fn december(day: u8) -> Date {
    on(Month::December, day)
}

fn today() -> Date {
    december(10)
}

fn lease_id(raw: u64) -> LeaseId {
    LeaseId::from_raw(raw)
}

fn entry(raw: u64) -> DepositEntryId {
    DepositEntryId::from_raw(raw)
}

fn documents(raws: &[u64]) -> Vec<DocumentId> {
    raws.iter().copied().map(DocumentId::from_raw).collect()
}

fn lease_link() -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Lease,
        entity_id: OWING,
    }
}

fn ended_lease(raw: u64) -> Lease {
    let start = on(Month::January, 1);
    let mut lease = Lease::draft(NewLease {
        id: lease_id(raw),
        unit_id: UnitId::from_raw(10 * raw),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(start, december(31)).unwrap(),
        rent: shekels(RENT),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    })
    .unwrap();
    lease.sign().unwrap();
    lease.activate(start).unwrap();
    lease.end(december(1)).unwrap();
    lease
}

fn unpaid_ledger() -> LeaseLedger {
    let mut ledger = LeaseLedger::new(lease_id(OWING), shekels(0).currency());
    for month in ["2026-10", "2026-11"] {
        let period = RentPeriod::parse(month).unwrap();
        ledger
            .post_rent_charge(period, period.first_day(), shekels(RENT))
            .unwrap();
    }
    ledger
}

fn change<H: UnitOfWorkHarness, T>(
    harness: &mut H,
    command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
) -> Result<T, AppError> {
    harness.run(|tx| Ok((command(tx)?, Vec::<()>::new())), &[])
}

/// Both leases with a Hold as entry 1, and Documents 1 to 4, each linked to the first lease.
fn moved_out<H: UnitOfWorkHarness>() -> H {
    let mut harness = H::seeded(
        vec![ended_lease(OWING), ended_lease(PENDING)],
        vec![unpaid_ledger()],
    );
    change(&mut harness, |tx| {
        for raw in [OWING, PENDING] {
            let mut account = DepositAccount::new(lease_id(raw), shekels(0).currency());
            account.record_hold(
                shekels(900_000),
                false,
                shekels(HELD),
                on(Month::January, 5),
                today(),
            )?;
            tx.deposits().0.save(account)?;
        }
        for raw in 1..=4 {
            tx.documents()
                .0
                .save(&document_on(raw, vec![lease_link()]))?;
        }
        tx.rent_posting().2.put(
            lease_id(PENDING),
            LeaseTracking::Pending {
                tracking_start: on(Month::November, 1),
                opening_balance: shekels(OPENING),
            },
        )?;
        Ok(())
    })
    .expect("seeding two ended leases");
    harness
}

fn settle<T>(
    tx: &mut dyn UnitOfWorkTransaction,
    use_case: impl FnOnce(SettlementStores<'_>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let (deposits, ledgers, tracking, leases, documents) = tx.deposit_settlement();
    use_case(SettlementStores {
        terms: &RepositoryLeaseTerms(leases),
        deposits,
        ledgers,
        tracking,
        documents,
    })
}

fn deduction(kind: NewDeductionKind, minor: i64, day: u8, evidence: &[u64]) -> NewDeduction {
    NewDeduction {
        kind,
        amount: shekels(minor),
        on: december(day),
        note: None,
        evidence: documents(evidence),
    }
}

fn deduct(
    tx: &mut dyn UnitOfWorkTransaction,
    lease: u64,
    new: NewDeduction,
) -> Result<DepositView, AppError> {
    settle(tx, |stores| {
        record_deduction(stores, lease_id(lease), new, today())
    })
}

fn deduct_in_a_run<H: UnitOfWorkHarness>(harness: &mut H, lease: u64, new: NewDeduction) {
    change(harness, |tx| deduct(tx, lease, new)).unwrap();
}

/// A Damage Deduction of 1,000 minor units, in its own run.
fn damage<H: UnitOfWorkHarness>(harness: &mut H, lease: u64, evidence: &[u64]) {
    deduct_in_a_run(
        harness,
        lease,
        deduction(NewDeductionKind::Damage, 1_000, 3, evidence),
    );
}

fn undo<H: UnitOfWorkHarness>(harness: &mut H, lease: u64, raw: u64) {
    change(harness, |tx| {
        settle(tx, |stores| {
            reverse_settlement(stores, lease_id(lease), entry(raw), today())
        })
    })
    .unwrap();
}

fn account<H: UnitOfWorkHarness>(harness: &mut H, lease: u64) -> DepositAccount {
    change(harness, |tx| Ok(tx.deposits().0.get(lease_id(lease))?))
        .unwrap()
        .unwrap()
}

fn live_evidence<H: UnitOfWorkHarness>(harness: &mut H) -> Vec<DocumentId> {
    change(harness, |tx| Ok(tx.deposits().0.live_evidence()?)).unwrap()
}

fn evidence_of<H: UnitOfWorkHarness>(harness: &mut H, lease: u64, raw: u64) -> Vec<DocumentId> {
    change(harness, |tx| {
        Ok(tx.deposits().0.evidence_of(lease_id(lease), entry(raw))?)
    })
    .unwrap()
}

/// Everything a settlement or a deletion can change, as committed.
#[derive(Debug, PartialEq)]
struct Stored {
    accounts: Vec<DepositAccount>,
    ledgers: Vec<LeaseLedger>,
    tracking: Vec<(LeaseId, LeaseTracking)>,
    evidence: Vec<(DocumentId, Vec<(LeaseId, DepositEntryId)>)>,
    documents: Vec<Document>,
}

fn stored<H: UnitOfWorkHarness>(harness: &mut H) -> Stored {
    let accounts = vec![account(harness, OWING), account(harness, PENDING)];
    let (evidence, documents) = change(harness, |tx| {
        let mut evidence = Vec::new();
        for id in documents(&[1, 2, 3, 4]) {
            evidence.push((id, tx.deposits().0.deductions_proved_by(id)?));
        }
        let documents = tx.documents().0.list_matching(&DocumentFilter::default())?;
        Ok((evidence, documents))
    })
    .unwrap();
    Stored {
        accounts,
        ledgers: harness.committed_ledgers(),
        tracking: harness.committed_tracking(),
        evidence,
        documents,
    }
}

fn delete<H: UnitOfWorkHarness>(harness: &mut H, raw: u64) -> Result<(), AppError> {
    change(harness, |tx| {
        delete_stored_document(tx, DocumentId::from_raw(raw)).map(|_| ())
    })
}

fn delete_all<H: UnitOfWorkHarness>(harness: &mut H, raws: &[u64]) -> Result<(), AppError> {
    change(harness, |tx| {
        delete_stored_documents(tx, &documents(raws)).map(|_| ())
    })
}

pub fn inv_b27_every_deduction_kind_and_a_refund_keep_their_typed_dates<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();

    for (kind, day, note, evidence) in [
        (NewDeductionKind::UnpaidRent, 2, None, &[][..]),
        (NewDeductionKind::Damage, 3, Some("broken door"), &[2, 1]),
        (NewDeductionKind::Cleaning, 4, None, &[3]),
        (NewDeductionKind::Other, 5, Some("lost keys"), &[1]),
    ] {
        let new = NewDeduction {
            note: note.map(str::to_owned),
            ..deduction(kind, 50_000, day, evidence)
        };
        deduct_in_a_run(&mut harness, OWING, new);
    }
    change(&mut harness, |tx| {
        settle(tx, |stores| {
            let refund = NewRefund {
                amount: shekels(70_000),
                paid_on: december(6),
                note: Some("bank transfer".into()),
            };
            record_refund(stores, lease_id(OWING), refund, today())
        })
    })
    .unwrap();
    undo(&mut harness, OWING, 6);

    let kept = |raw: u64, kind: DeductionKind, day: u8, note: Option<&str>| {
        DepositEntry::Deduction(Deduction {
            id: entry(raw),
            kind,
            amount: shekels(50_000),
            on: december(day),
            note: note.map(str::to_owned),
        })
    };
    let deposit_transfer = LedgerEntryId::from_raw(3);
    assert_eq!(
        account(&mut harness, OWING).entries(),
        [
            DepositEntry::DepositHold(DepositHold {
                id: entry(1),
                amount: shekels(HELD),
                received_on: on(Month::January, 5),
            }),
            kept(2, DeductionKind::UnpaidRent { deposit_transfer }, 2, None),
            kept(3, DeductionKind::Damage, 3, Some("broken door")),
            kept(4, DeductionKind::Cleaning, 4, None),
            kept(5, DeductionKind::Other, 5, Some("lost keys")),
            DepositEntry::Refund(Refund {
                id: entry(6),
                amount: shekels(70_000),
                paid_on: december(6),
                note: Some("bank transfer".into()),
            }),
            DepositEntry::RefundReversal(RefundReversal {
                id: entry(7),
                reverses: entry(6),
                on: today(),
            }),
        ]
    );
    let ledger = harness.committed_ledgers().remove(0);
    let transfer = &ledger.entries()[2];
    assert_eq!(transfer.kind(), EntryKind::DepositTransfer);
    assert_eq!(transfer.date(), december(2));
}

pub fn inv_b7_each_deduction_reads_back_its_own_evidence<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    damage(&mut harness, OWING, &[3, 1, 3]);
    damage(&mut harness, OWING, &[2]);

    assert_eq!(evidence_of(&mut harness, OWING, 2), documents(&[1, 3]));
    assert_eq!(evidence_of(&mut harness, OWING, 3), documents(&[2]));
    assert_eq!(evidence_of(&mut harness, PENDING, 2), documents(&[]));
}

pub fn inv_b8_an_unpaid_rent_deduction_and_its_undo_are_saved_with_the_ledger<
    H: UnitOfWorkHarness,
>() {
    let mut harness = moved_out::<H>();
    let outstanding = |harness: &H| {
        let ledger = harness.committed_ledgers().remove(0);
        [1, 2].map(|charge| {
            ledger
                .outstanding(LedgerEntryId::from_raw(charge))
                .unwrap()
                .minor()
        })
    };
    assert_eq!(outstanding(&harness), [RENT, RENT]);

    deduct_in_a_run(
        &mut harness,
        OWING,
        deduction(NewDeductionKind::UnpaidRent, 500_000, 3, &[]),
    );

    assert_eq!(
        account(&mut harness, OWING).held(),
        Ok(shekels(HELD - 500_000))
    );
    assert_eq!(outstanding(&harness), [0, 2 * RENT - 500_000]);

    undo(&mut harness, OWING, 2);

    let account = account(&mut harness, OWING);
    assert_eq!(account.held(), Ok(shekels(HELD)));
    assert_eq!(
        account.entries()[2],
        DepositEntry::DeductionReversal(DeductionReversal {
            id: entry(3),
            reverses: entry(2),
            on: today(),
        })
    );
    assert_eq!(outstanding(&harness), [RENT, RENT]);
    let ledger = harness.committed_ledgers().remove(0);
    assert_eq!(ledger.entries()[2].date(), december(3));
    assert_eq!(ledger.entries()[3].kind(), EntryKind::Reversal);
    assert_eq!(ledger.entries()[3].date(), today());
}

pub fn inv_b8_a_run_that_fails_after_settling_changes_no_store<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    let before = stored(&mut harness);
    let failure = AppError::LeaseNotFound(lease_id(99));

    let outcome: Result<(), AppError> = change(&mut harness, |tx| {
        let rent = deduction(NewDeductionKind::UnpaidRent, OPENING, 3, &[]);
        deduct(tx, PENDING, rent)?;
        deduct(
            tx,
            OWING,
            deduction(NewDeductionKind::Damage, 1_000, 3, &[1]),
        )?;
        let (deposits, ledgers, tracking, ..) = tx.deposit_settlement();
        assert_eq!(ledgers.get(lease_id(PENDING))?.unwrap().entries().len(), 2);
        assert_eq!(tracking.get(lease_id(PENDING))?, None);
        assert_eq!(deposits.live_evidence()?, documents(&[1]));
        Err(failure.clone())
    });

    assert_eq!(outcome, Err(failure));
    assert_eq!(stored(&mut harness), before);
}

pub fn inv_b8_a_deposit_save_refused_after_the_ledger_was_saved_changes_neither<
    H: UnitOfWorkHarness,
>() {
    let mut harness = moved_out::<H>();
    let before = stored(&mut harness);

    let outcome = change(&mut harness, |tx| {
        let (deposits, ledgers, ..) = tx.deposit_settlement();
        let mut ledger = ledgers.get(lease_id(OWING))?.unwrap();
        ledger.post_deposit_transfer(shekels(1_000), december(3))?;
        ledgers.save(ledger)?;
        let mut rewritten = DepositAccount::new(lease_id(OWING), shekels(0).currency());
        rewritten.record_hold(
            shekels(900_000),
            false,
            shekels(HELD + 1),
            on(Month::January, 5),
            today(),
        )?;
        Ok(deposits.save(rewritten)?)
    });

    assert!(matches!(outcome, Err(AppError::Storage(_))));
    assert_eq!(stored(&mut harness), before);
}

pub fn inv_b6_a_settlement_over_what_is_held_saves_nothing<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    deduct_in_a_run(
        &mut harness,
        OWING,
        deduction(NewDeductionKind::Damage, HELD - 1_000, 3, &[1]),
    );
    let before = stored(&mut harness);

    for kind in [NewDeductionKind::UnpaidRent, NewDeductionKind::Damage] {
        let evidence: &[u64] = match kind {
            NewDeductionKind::UnpaidRent => &[],
            _ => &[2],
        };
        let outcome = change(&mut harness, |tx| {
            deduct(tx, OWING, deduction(kind, 1_001, 4, evidence))
        });
        assert_eq!(outcome, Err(DepositError::SettlementExceedsHeld.into()));
    }

    assert_eq!(stored(&mut harness), before);
}

pub fn inv_b28_the_last_evidence_of_a_live_deduction_goes_only_after_its_undo<
    H: UnitOfWorkHarness,
>() {
    for in_bulk in [false, true] {
        let mut harness = moved_out::<H>();
        damage(&mut harness, OWING, &[1]);
        let before = stored(&mut harness);
        let remove = |harness: &mut H| {
            if in_bulk {
                delete_all(harness, &[4, 1])
            } else {
                delete(harness, 1)
            }
        };

        assert_eq!(remove(&mut harness), Err(DepositError::LastEvidence.into()));
        assert_eq!(stored(&mut harness), before, "in bulk: {in_bulk}");

        undo(&mut harness, OWING, 2);
        assert_eq!(remove(&mut harness), Ok(()), "in bulk: {in_bulk}");

        assert_eq!(evidence_of(&mut harness, OWING, 2), documents(&[]));
        let account = account(&mut harness, OWING);
        assert_eq!(account.entries().len(), 3);
        assert!(account.is_reversed(entry(2)));
    }
}

pub fn inv_b28_a_new_document_reusing_a_deleted_id_proves_nothing<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    damage(&mut harness, OWING, &[1, 4]);
    damage(&mut harness, PENDING, &[4]);
    undo(&mut harness, PENDING, 2);
    assert_eq!(live_evidence(&mut harness), documents(&[1, 4]));

    assert_eq!(delete(&mut harness, 4), Ok(()));
    change(&mut harness, |tx| {
        let store = tx.documents().0;
        assert_eq!(store.next_id()?, DocumentId::from_raw(4));
        Ok(store.save(&document_on(4, Vec::new()))?)
    })
    .unwrap();

    assert_eq!(live_evidence(&mut harness), documents(&[1]));
    assert_eq!(evidence_of(&mut harness, OWING, 2), documents(&[1]));
    assert_eq!(evidence_of(&mut harness, PENDING, 2), documents(&[]));
}

pub fn inv_b28_unlinking_a_document_leaves_its_evidence<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    damage(&mut harness, OWING, &[1, 2]);

    change(&mut harness, |tx| {
        unlink_document(tx.documents().0, DocumentId::from_raw(1), lease_link())
    })
    .unwrap();
    change(&mut harness, |tx| {
        let (store, properties, leases, tenants, expenses, vendors) = tx.document_linking();
        let linked = RepositoryLinkedEntities {
            properties,
            leases,
            tenants,
            expenses,
            vendors,
        };
        let unlink = LinkChange {
            link: lease_link(),
            linked: false,
        };
        bulk_link_documents(store, &linked, &documents(&[2, 3]), &[unlink])
    })
    .unwrap();

    let stored = stored(&mut harness);
    let without_links: Vec<u64> = stored
        .documents
        .iter()
        .filter(|document| document.links().is_empty())
        .map(|document| document.id().raw())
        .collect();
    assert_eq!(without_links, [1, 2, 3]);
    assert_eq!(evidence_of(&mut harness, OWING, 2), documents(&[1, 2]));
    assert_eq!(live_evidence(&mut harness), documents(&[1, 2]));
}

pub fn live_evidence_lists_a_shared_document_once_until_both_deductions_are_undone<
    H: UnitOfWorkHarness,
>() {
    let mut harness = moved_out::<H>();
    damage(&mut harness, OWING, &[3, 2]);
    damage(&mut harness, OWING, &[2]);
    damage(&mut harness, PENDING, &[1]);
    assert_eq!(live_evidence(&mut harness), documents(&[1, 2, 3]));

    undo(&mut harness, OWING, 2);
    assert_eq!(live_evidence(&mut harness), documents(&[1, 2]));

    undo(&mut harness, OWING, 3);
    assert_eq!(live_evidence(&mut harness), documents(&[1]));
}

pub fn undoing_a_deduction_keeps_the_evidence_of_the_same_entry_on_another_lease<
    H: UnitOfWorkHarness,
>() {
    for (undone, live, left) in [(OWING, PENDING, 2), (PENDING, OWING, 1)] {
        let mut harness = moved_out::<H>();
        damage(&mut harness, OWING, &[1]);
        damage(&mut harness, PENDING, &[2]);

        undo(&mut harness, undone, 2);

        assert_eq!(live_evidence(&mut harness), documents(&[left]));
        assert_eq!(evidence_of(&mut harness, live, 2), documents(&[left]));
        assert_eq!(
            delete(&mut harness, left),
            Err(DepositError::LastEvidence.into())
        );
    }
}

pub fn live_evidence_includes_what_was_staged_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = moved_out::<H>();
    damage(&mut harness, PENDING, &[4]);

    let seen = change(&mut harness, |tx| {
        let new = deduction(NewDeductionKind::Cleaning, 1_000, 3, &[2]);
        deduct(tx, OWING, new)?;
        let deposits = tx.deposits().0;
        deposits.add_evidence(lease_id(OWING), entry(2), &documents(&[2, 3]))?;
        let added = deposits.live_evidence()?;
        settle(tx, |stores| {
            reverse_settlement(stores, lease_id(OWING), entry(2), today())
        })?;
        Ok((added, tx.deposits().0.live_evidence()?))
    })
    .unwrap();

    assert_eq!(seen, (documents(&[2, 3, 4]), documents(&[4])));
}

const LINKS_ONLY: u64 = 1;
const EVIDENCE_ONLY: u64 = 2;
const LINKS_AND_EVIDENCE: u64 = 3;
const NEITHER: u64 = 4;

/// One Document of each sort, the evidence proving entry 2 of the lease the links name.
fn sorted_documents<H: UnitOfWorkHarness>() -> H {
    let mut harness = moved_out::<H>();
    let (png, pdf) = (Some(ViewableKind::Png), Some(ViewableKind::Pdf));
    change(&mut harness, |tx| {
        for document in [
            typed_document(LINKS_ONLY, "front door.png", png, vec![lease_link()]),
            typed_document(EVIDENCE_ONLY, "broken door.png", png, Vec::new()),
            typed_document(
                LINKS_AND_EVIDENCE,
                "broken oven.pdf",
                pdf,
                vec![lease_link()],
            ),
            typed_document(NEITHER, "spare key.pdf", pdf, Vec::new()),
        ] {
            tx.documents().0.save(&document)?;
        }
        Ok(())
    })
    .unwrap();
    damage(&mut harness, OWING, &[EVIDENCE_ONLY, LINKS_AND_EVIDENCE]);
    harness
}

fn showing(linked: LinkedState) -> DocumentQuery {
    DocumentQuery {
        linked,
        ..DocumentQuery::default()
    }
}

fn browsed<H: UnitOfWorkHarness>(harness: &mut H, query: DocumentQuery) -> StoredDocumentBrowse {
    change(harness, |tx| browse_stored_documents(tx, query)).unwrap()
}

fn browsed_without_evidence<H: UnitOfWorkHarness>(
    harness: &mut H,
    query: DocumentQuery,
) -> DocumentBrowse {
    change(harness, |tx| {
        let (documents, properties, leases, _, expenses, _) = tx.document_linking();
        browse_documents(documents, properties, leases, expenses, query)
    })
    .unwrap()
}

/// The ids listed and, of those, the ids marked as evidence, both in the order returned.
fn listed<H: UnitOfWorkHarness>(harness: &mut H, query: DocumentQuery) -> (Vec<u64>, Vec<u64>) {
    let found = browsed(harness, query);
    let raw = |ids: Vec<DocumentId>| ids.iter().map(|id| id.raw()).collect();
    (
        raw(found.browse.documents.iter().map(Document::id).collect()),
        raw(found.evidence),
    )
}

pub fn inv_d23_linked_and_unlinked_split_the_documents_with_evidence_in_linked<
    H: UnitOfWorkHarness,
>() {
    let mut harness = sorted_documents::<H>();
    let evidence = vec![EVIDENCE_ONLY, LINKS_AND_EVIDENCE];

    assert_eq!(
        listed(&mut harness, showing(LinkedState::All)),
        (
            vec![LINKS_ONLY, EVIDENCE_ONLY, LINKS_AND_EVIDENCE, NEITHER],
            evidence.clone()
        )
    );
    assert_eq!(
        listed(&mut harness, showing(LinkedState::Linked)),
        (
            vec![LINKS_ONLY, EVIDENCE_ONLY, LINKS_AND_EVIDENCE],
            evidence
        )
    );
    assert_eq!(
        listed(&mut harness, showing(LinkedState::Unlinked)),
        (vec![NEITHER], vec![])
    );
}

pub fn inv_d23_search_type_and_ticked_records_still_narrow_evidence<H: UnitOfWorkHarness>() {
    let mut harness = sorted_documents::<H>();
    let searched = |text: &str, linked| DocumentQuery {
        search: Some(text.into()),
        ..showing(linked)
    };
    let of_type = |file_type, linked| DocumentQuery {
        file_types: [file_type].into(),
        ..showing(linked)
    };
    let on_the_lease = |linked| DocumentQuery {
        records: [lease_link()].into(),
        ..showing(linked)
    };

    for (query, expected) in [
        (
            searched("door", LinkedState::Linked),
            (vec![LINKS_ONLY, EVIDENCE_ONLY], vec![EVIDENCE_ONLY]),
        ),
        (
            searched("front", LinkedState::Linked),
            (vec![LINKS_ONLY], vec![]),
        ),
        (searched("door", LinkedState::Unlinked), (vec![], vec![])),
        (
            of_type(FileType::Image, LinkedState::Linked),
            (vec![LINKS_ONLY, EVIDENCE_ONLY], vec![EVIDENCE_ONLY]),
        ),
        (
            of_type(FileType::Pdf, LinkedState::Linked),
            (vec![LINKS_AND_EVIDENCE], vec![LINKS_AND_EVIDENCE]),
        ),
        (
            of_type(FileType::Pdf, LinkedState::Unlinked),
            (vec![NEITHER], vec![]),
        ),
        (
            on_the_lease(LinkedState::All),
            (
                vec![LINKS_ONLY, LINKS_AND_EVIDENCE],
                vec![LINKS_AND_EVIDENCE],
            ),
        ),
        (
            on_the_lease(LinkedState::Linked),
            (
                vec![LINKS_ONLY, LINKS_AND_EVIDENCE],
                vec![LINKS_AND_EVIDENCE],
            ),
        ),
    ] {
        assert_eq!(listed(&mut harness, query.clone()), expected, "{query:?}");
    }
    assert_eq!(
        change(&mut harness, |tx| browse_stored_documents(
            tx,
            on_the_lease(LinkedState::Unlinked)
        )),
        Err(DocumentsError::UnlinkedWithRecord.into())
    );
}

pub fn inv_d23_the_unlinked_count_is_what_unlinked_lists_whatever_is_filtered<
    H: UnitOfWorkHarness,
>() {
    let mut harness = sorted_documents::<H>();
    damage(&mut harness, PENDING, &[EVIDENCE_ONLY]);
    let unlinked = listed(&mut harness, showing(LinkedState::Unlinked)).0;
    assert_eq!(unlinked, [NEITHER]);

    for query in [
        showing(LinkedState::All),
        showing(LinkedState::Linked),
        showing(LinkedState::Unlinked),
        DocumentQuery {
            search: Some("broken".into()),
            ..DocumentQuery::default()
        },
        DocumentQuery {
            file_types: [FileType::Image].into(),
            ..DocumentQuery::default()
        },
        DocumentQuery {
            records: [lease_link()].into(),
            ..DocumentQuery::default()
        },
    ] {
        let counts = browsed(&mut harness, query.clone()).browse.counts;
        let mut expected = browsed_without_evidence(&mut harness, query.clone()).counts;
        assert_eq!(expected.unlinked, 2);
        expected.unlinked = unlinked.len();
        assert_eq!(counts, expected, "{query:?}");
    }
}

pub fn inv_d23_a_document_proving_two_deductions_is_evidence_until_both_are_undone<
    H: UnitOfWorkHarness,
>() {
    let mut harness = sorted_documents::<H>();
    damage(&mut harness, PENDING, &[EVIDENCE_ONLY]);
    let now = |harness: &mut H| {
        let evidence = listed(harness, showing(LinkedState::All)).1;
        let unlinked = listed(harness, showing(LinkedState::Unlinked)).0;
        let counts = browsed(harness, DocumentQuery::default()).browse.counts;
        assert_eq!(counts.unlinked, unlinked.len());
        (evidence, unlinked)
    };
    assert_eq!(
        now(&mut harness),
        (vec![EVIDENCE_ONLY, LINKS_AND_EVIDENCE], vec![NEITHER])
    );

    undo(&mut harness, OWING, 2);
    assert_eq!(now(&mut harness), (vec![EVIDENCE_ONLY], vec![NEITHER]));

    undo(&mut harness, PENDING, 2);
    assert_eq!(now(&mut harness), (vec![], vec![EVIDENCE_ONLY, NEITHER]));
}
