//! Run-semantics checks every unit of work must pass. Implement [`UnitOfWorkHarness`] for a unit
//! of work and invoke [`unit_of_work_contract!`](crate::unit_of_work_contract) to get one `#[test]`
//! per case.

use time::{Date, Month};

use crate::billing::application::LeaseLedgerRepository;
use crate::billing::domain::{LeaseLedger, LeaseTracking};
use std::collections::BTreeMap;

use crate::documents::application::{
    browse_documents, bulk_delete_documents, bulk_link_documents, rename_document,
    set_document_note, unlink_document, DocumentBrowse, DocumentFilter, DocumentQuery,
    DocumentRepositoryError, LinkChange, LinkedState, RepositoryLinkedEntities,
};
use crate::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, DocumentsError, EntityKind,
    FileType, ViewableKind,
};
use crate::leasing::application::{
    add_tenant, draft_lease, LeaseRepository, LeaseRepositoryError, TenantRepository,
    TenantRepositoryError,
};
use crate::leasing::domain::{Lease, LeaseStatus, NewLease, Tenant, TenantDetails};
use crate::properties::application::{
    add_property, add_unit, PropertyRepositoryError, RepositoryUnitLookup, UnitLookup,
    UnitLookupError,
};
use crate::properties::domain::{
    Property, PropertyAddress, PropertyAddressParts, PropertyParts, UnitParts, UnitSpecs,
};
use crate::shared::{
    Currency, DateRange, DocumentId, LeaseId, Money, PropertyId, RentPeriod, TenantId, UnitId,
};

use super::{AppError, EventHandler, UnitOfWorkTransaction};

pub use super::contract_deposit_settlement::*;
pub use super::contract_deposits::*;
pub use super::contract_expenses::*;
pub use super::contract_roll_up::*;
pub use super::contract_vendors::*;

/// A fresh unit of work plus read access to what it has committed.
pub trait UnitOfWorkHarness: Sized {
    fn empty() -> Self;

    fn run<T, E, C>(
        &mut self,
        command: C,
        handlers: &[&EventHandler<'_, E>],
    ) -> Result<T, AppError>
    where
        C: FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<(T, Vec<E>), AppError>;

    /// Every committed lease, in `LeaseId` order.
    fn committed_leases(&self) -> Vec<Lease>;

    /// Every committed ledger, in `LeaseId` order.
    fn committed_ledgers(&self) -> Vec<LeaseLedger>;

    /// Every committed lease tracking record, in `LeaseId` order.
    fn committed_tracking(&self) -> Vec<(LeaseId, LeaseTracking)>;

    /// Every committed property, in `PropertyId` order.
    fn committed_properties(&self) -> Vec<Property>;

    /// Every committed tenant, in `TenantId` order.
    fn committed_tenants(&self) -> Vec<Tenant>;

    fn seeded(leases: Vec<Lease>, ledgers: Vec<LeaseLedger>) -> Self {
        let mut harness = Self::empty();
        harness
            .run(
                |tx| {
                    let (lease_repo, ledger_repo) = tx.parts();
                    for lease in leases {
                        lease_repo.insert(lease)?;
                    }
                    for ledger in ledgers {
                        ledger_repo.save(ledger)?;
                    }
                    Ok(((), Vec::<()>::new()))
                },
                &[],
            )
            .expect("seeding a fresh unit of work");
        harness
    }
}

/// Expands to one `#[test]` per contract case, run against the given harness type.
#[macro_export]
macro_rules! unit_of_work_contract {
    ($harness:ty) => {
        $crate::unit_of_work_contract!(@cases $harness;
            commit_stores_lease_and_ledger_written_through_parts,
            failing_command_leaves_both_stores_unchanged_including_a_staged_remove,
            handler_failure_discards_the_command_and_earlier_handler_writes,
            successful_handler_write_is_committed_with_the_command,
            handler_reads_the_ledger_the_command_saved,
            inserting_a_committed_id_is_rejected_and_changes_nothing,
            inserting_an_id_staged_in_the_same_command_is_rejected,
            reads_inside_a_command_see_staged_writes_and_removals,
            removing_a_lease_inserted_in_the_same_run_leaves_no_trace,
            leases_on_unit_includes_staged_leases_and_excludes_staged_removals,
            all_ledgers_include_staged_saves_in_lease_id_order,
            all_ledgers_exclude_saves_from_a_failed_command,
            staged_properties_and_tenants_are_read_inside_the_run_and_committed_with_it,
            failing_command_leaves_properties_and_tenants_unchanged,
            inserting_an_existing_property_or_tenant_id_is_rejected_and_changes_nothing,
            saving_a_property_or_tenant_never_inserted_is_not_found,
            next_ids_count_committed_and_staged_rows_including_staged_removals,
            draft_lease_sees_a_unit_and_tenant_added_earlier_in_the_same_run,
            tracking_put_is_read_back_in_the_same_run_and_committed_with_it,
            failing_run_leaves_committed_tracking_unchanged,
            removing_tracking_hides_a_committed_record,
            pending_opening_balances_list_only_pending_in_lease_id_order,
            inv_d11_unlinking_removes_only_the_chosen_link,
            inv_d12_linking_again_leaves_one_link_per_record,
            inv_d13_a_second_document_at_one_address_is_refused,
            inv_d14_ticks_widen_within_a_kind_and_narrow_across_kinds,
            inv_d15_file_type_filter_and_counts_follow_the_sniffed_kind,
            inv_d16_linked_state_combines_with_records_and_types,
            inv_d17_bulk_linking_applies_every_change_in_one_run,
            inv_d17_a_failure_inside_the_batch_changes_no_document,
            inv_d18_bulk_delete_removes_every_selected_document_and_its_links,
            inv_d18_a_missing_id_deletes_nothing,
            inv_d20_search_matches_name_or_note_ignoring_case,
            inv_d21_rename_and_note_are_checked_on_save_and_persist,
            inv_d22_property_and_unit_reach_the_receipts_of_expenses_on_them,
            inv_d22_a_vendor_reaches_receipts_of_expenses_naming_it_hidden_or_not,
            inv_d22_a_general_expense_receipt_is_reached_only_by_itself_or_its_vendor,
            inv_d22_an_expense_reaches_only_its_own_receipts,
            inv_d22_ticks_narrow_across_property_and_vendor_and_widen_across_vendors,
            inv_d22_every_count_is_what_ticking_that_record_lists,
            expenses_saved_and_removed_in_a_run_are_read_back_and_committed,
            failing_run_leaves_expenses_unchanged,
            expense_next_id_counts_removals_staged_in_the_same_run,
            inv_e1_a_refused_expense_saves_nothing_and_staged_properties_are_seen,
            a_general_expense_round_trips_with_no_property,
            an_edited_expense_is_replaced_in_place,
            a_category_not_on_record_is_refused_on_record_and_edit_and_saves_nothing,
            every_seeded_category_is_listed_in_order_and_found_by_its_key,
            an_added_category_is_listed_after_the_built_in_ones_with_no_seed_key,
            inv_e6_a_name_added_earlier_in_the_same_run_is_taken,
            a_renamed_built_in_category_keeps_its_id_and_seed_key,
            a_rename_shows_on_an_expense_already_in_the_category,
            a_failing_run_adds_and_renames_no_category,
            inv_e5_a_category_an_expense_of_an_earlier_year_names_is_not_deleted,
            inv_e5_an_expense_recorded_earlier_in_the_same_run_keeps_its_category,
            an_unused_added_category_is_deleted_and_a_failing_run_deletes_none,
            inv_d2_a_document_cannot_link_to_an_expense_never_recorded,
            a_document_links_to_an_expense_recorded_earlier_in_the_same_run,
            deleting_an_expense_leaves_its_documents_unlinked,
            deleting_an_expense_not_on_record_changes_nothing,
            a_new_expense_reusing_a_deleted_id_inherits_no_documents,
            a_hidden_vendor_with_every_field_is_read_back_and_committed,
            failing_run_leaves_vendors_unchanged,
            vendor_next_id_counts_removals_staged_in_the_same_run,
            inv_e2_a_duplicate_vendor_name_is_refused_and_saves_nothing,
            inv_d2_a_document_cannot_link_to_a_vendor_never_added,
            a_document_links_to_a_vendor_added_earlier_in_the_same_run,
            inv_e4_a_hidden_vendor_cannot_be_picked_until_it_is_unhidden,
            inv_e4_an_edit_keeps_a_hidden_vendor_already_named_but_cannot_switch_to_one,
            inv_e3_a_vendor_an_expense_names_cannot_be_deleted,
            inv_e3_hiding_a_named_vendor_keeps_its_expenses_and_yearly_total,
            inv_e3_deleting_an_unused_vendor_keeps_its_documents_stored_and_unlinked,
            deleting_a_vendor_not_on_record_changes_nothing,
            inv_e3_a_vendor_reusing_a_deleted_id_inherits_no_documents,
            a_deposit_hold_is_read_in_its_run_and_committed_with_it,
            a_failing_run_leaves_the_deposit_account_unchanged,
            a_hold_reversal_is_appended_after_the_hold_it_undoes,
            a_deposit_account_with_a_rewritten_entry_is_refused,
            a_deposit_account_with_no_entries_saves_nothing,
            inv_b27_every_deduction_kind_and_a_refund_keep_their_typed_dates,
            inv_b7_each_deduction_reads_back_its_own_evidence,
            inv_b8_an_unpaid_rent_deduction_and_its_undo_are_saved_with_the_ledger,
            inv_b8_a_run_that_fails_after_settling_changes_no_store,
            inv_b8_a_deposit_save_refused_after_the_ledger_was_saved_changes_neither,
            inv_b6_a_settlement_over_what_is_held_saves_nothing,
            inv_b28_the_last_evidence_of_a_live_deduction_goes_only_after_its_undo,
            inv_b28_a_new_document_reusing_a_deleted_id_proves_nothing,
            inv_b28_unlinking_a_document_leaves_its_evidence,
            live_evidence_lists_a_shared_document_once_until_both_deductions_are_undone,
            undoing_a_deduction_keeps_the_evidence_of_the_same_entry_on_another_lease,
            live_evidence_includes_what_was_staged_in_the_same_run,
            inv_d23_linked_and_unlinked_split_the_documents_with_evidence_in_linked,
            inv_d23_search_type_and_ticked_records_still_narrow_evidence,
            inv_d23_the_unlinked_count_is_what_unlinked_lists_whatever_is_filtered,
            inv_d23_a_document_proving_two_deductions_is_evidence_until_both_are_undone,
        );
    };
    (@cases $harness:ty; $($case:ident),+ $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::application::contract::$case::<$harness>();
            }
        )+
    };
}

struct Touched(LeaseId);

const UNIT: u64 = 10;
const OTHER_UNIT: u64 = 20;

type Snapshot = (Vec<Lease>, Vec<LeaseLedger>);

fn snapshot<H: UnitOfWorkHarness>(harness: &H) -> Snapshot {
    (harness.committed_leases(), harness.committed_ledgers())
}

fn committed_lease<H: UnitOfWorkHarness>(harness: &H, lease_id: LeaseId) -> Option<Lease> {
    harness
        .committed_leases()
        .into_iter()
        .find(|lease| lease.id() == lease_id)
}

fn id(raw: u64) -> LeaseId {
    LeaseId::from_raw(raw)
}

fn day(year: i32, month: Month, day: u8) -> Date {
    Date::from_calendar_date(year, month, day).unwrap()
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn lease(raw: u64, unit: u64) -> Lease {
    Lease::draft(NewLease {
        id: id(raw),
        unit_id: UnitId::from_raw(unit),
        tenant_ids: vec![TenantId::from_raw(100)],
        term: DateRange::new(day(2026, Month::March, 15), day(2027, Month::March, 14)).unwrap(),
        rent: shekels(450_000),
        due_day: 1,
        deposit: shekels(900_000),
        notice_days: None,
    })
    .unwrap()
}

fn with_rent_for(mut ledger: LeaseLedger, period: &str, due: Date) -> LeaseLedger {
    ledger
        .post_rent_charge(RentPeriod::parse(period).unwrap(), due, shekels(450_000))
        .unwrap();
    ledger
}

fn ledger_with_rent(raw: u64) -> LeaseLedger {
    with_rent_for(
        LeaseLedger::new(id(raw), ils()),
        "2026-04",
        day(2026, Month::April, 1),
    )
}

fn with_may_rent(ledger: LeaseLedger) -> LeaseLedger {
    with_rent_for(ledger, "2026-05", day(2026, Month::May, 1))
}

fn no_events() -> Vec<Touched> {
    Vec::new()
}

fn no_handlers<'h>() -> &'h [&'h EventHandler<'h, Touched>] {
    &[]
}

fn sign_lease(tx: &mut dyn UnitOfWorkTransaction, lease_id: LeaseId) -> Result<(), AppError> {
    let mut signed =
        LeaseRepository::get(tx, lease_id)?.ok_or(AppError::LeaseNotFound(lease_id))?;
    signed.sign()?;
    LeaseRepository::save(tx, signed)?;
    Ok(())
}

pub fn commit_stores_lease_and_ledger_written_through_parts<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    harness
        .run(
            |tx| {
                let (leases, ledgers) = tx.parts();
                leases.insert(lease(1, UNIT))?;
                ledgers.save(ledger_with_rent(1))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        snapshot(&harness),
        (vec![lease(1, UNIT)], vec![ledger_with_rent(1)])
    );
}

pub fn failing_command_leaves_both_stores_unchanged_including_a_staged_remove<
    H: UnitOfWorkHarness,
>() {
    let mut harness = H::seeded(
        vec![lease(1, UNIT), lease(2, UNIT)],
        vec![ledger_with_rent(1)],
    );
    let before = snapshot(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            sign_lease(tx, id(1))?;
            LeaseLedgerRepository::save(tx, with_may_rent(ledger_with_rent(1)))?;
            LeaseRepository::remove(tx, id(2))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(snapshot(&harness), before);
    assert_eq!(
        committed_lease(&harness, id(1)).unwrap().status(),
        LeaseStatus::Draft
    );
}

pub fn handler_failure_discards_the_command_and_earlier_handler_writes<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![ledger_with_rent(3)]);
    let before = snapshot(&harness);
    let open_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
        Ok(())
    };
    let fail = |_: &Touched, _: &mut dyn UnitOfWorkTransaction| {
        Err(AppError::HandlerFailed("boom".into()))
    };

    let result = harness.run(
        |tx| {
            sign_lease(tx, id(1))?;
            LeaseRepository::insert(tx, lease(2, UNIT))?;
            Ok(((), vec![Touched(id(1))]))
        },
        &[&open_ledger, &fail],
    );

    assert_eq!(result, Err(AppError::HandlerFailed("boom".into())));
    assert_eq!(snapshot(&harness), before);
}

pub fn successful_handler_write_is_committed_with_the_command<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let open_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        let staged = LeaseRepository::get(tx, event.0)?.ok_or(AppError::LeaseNotFound(event.0))?;
        if staged.status() != LeaseStatus::Signed {
            return Err(AppError::HandlerFailed(
                "handler saw the committed lease".into(),
            ));
        }
        LeaseLedgerRepository::save(tx, ledger_with_rent(event.0.raw()))?;
        Ok(())
    };

    harness
        .run(
            |tx| {
                sign_lease(tx, id(1))?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&open_ledger],
        )
        .unwrap();

    assert_eq!(
        committed_lease(&harness, id(1)).unwrap().status(),
        LeaseStatus::Signed
    );
    assert_eq!(harness.committed_ledgers(), vec![ledger_with_rent(1)]);
}

pub fn handler_reads_the_ledger_the_command_saved<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let extend_ledger = |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| {
        let staged = LeaseLedgerRepository::get(tx, event.0)?
            .ok_or_else(|| AppError::HandlerFailed("staged ledger not visible".into()))?;
        LeaseLedgerRepository::save(tx, with_may_rent(staged))?;
        Ok(())
    };

    harness
        .run(
            |tx| {
                LeaseLedgerRepository::save(tx, ledger_with_rent(1))?;
                Ok(((), vec![Touched(id(1))]))
            },
            &[&extend_ledger],
        )
        .unwrap();

    assert_eq!(
        harness.committed_ledgers(),
        vec![with_may_rent(ledger_with_rent(1))]
    );
}

pub fn inserting_a_committed_id_is_rejected_and_changes_nothing<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![ledger_with_rent(1)]);
    let before = snapshot(&harness);

    let result = harness.run(
        |tx| {
            let stored = LeaseLedgerRepository::get(tx, id(1))?.unwrap();
            LeaseLedgerRepository::save(tx, with_may_rent(stored))?;
            LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
    assert_eq!(snapshot(&harness), before);
}

pub fn inserting_an_id_staged_in_the_same_command_is_rejected<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    let result = harness.run(
        |tx| {
            LeaseRepository::insert(tx, lease(1, UNIT))?;
            assert_eq!(
                LeaseRepository::insert(tx, lease(1, OTHER_UNIT)),
                Err(LeaseRepositoryError::AlreadyExists(id(1)))
            );
            LeaseRepository::insert(tx, lease(1, OTHER_UNIT))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseAlreadyExists(id(1))));
    assert_eq!(snapshot(&harness), (vec![], vec![]));
}

pub fn reads_inside_a_command_see_staged_writes_and_removals<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT), lease(2, UNIT)], vec![]);

    harness
        .run(
            |tx| {
                let mut signed = LeaseRepository::get(tx, id(1))?.unwrap();
                signed.sign()?;
                LeaseRepository::save(tx, signed.clone())?;
                assert_eq!(LeaseRepository::get(tx, id(1)), Ok(Some(signed)));

                LeaseRepository::remove(tx, id(2))?;
                assert_eq!(LeaseRepository::get(tx, id(2)), Ok(None));

                LeaseLedgerRepository::save(tx, ledger_with_rent(1))?;
                assert_eq!(
                    LeaseLedgerRepository::get(tx, id(1)),
                    Ok(Some(ledger_with_rent(1)))
                );
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    let leases = harness.committed_leases();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].id(), id(1));
    assert_eq!(leases[0].status(), LeaseStatus::Signed);
}

pub fn removing_a_lease_inserted_in_the_same_run_leaves_no_trace<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![lease(1, UNIT)], vec![]);
    let before = snapshot(&harness);
    let still_gone =
        |event: &Touched, tx: &mut dyn UnitOfWorkTransaction| match LeaseRepository::get(
            tx, event.0,
        )? {
            Some(_) => Err(AppError::HandlerFailed("removed lease came back".into())),
            None => Ok(()),
        };

    harness
        .run(
            |tx| {
                LeaseRepository::insert(tx, lease(2, UNIT))?;
                LeaseRepository::remove(tx, id(2))?;
                assert_eq!(LeaseRepository::get(tx, id(2)), Ok(None));
                let on_unit: Vec<LeaseId> = tx
                    .leases_on_unit(UnitId::from_raw(UNIT))?
                    .iter()
                    .map(Lease::id)
                    .collect();
                assert_eq!(on_unit, vec![id(1)]);
                Ok(((), vec![Touched(id(2))]))
            },
            &[&still_gone],
        )
        .unwrap();

    assert_eq!(snapshot(&harness), before);
}

pub fn leases_on_unit_includes_staged_leases_and_excludes_staged_removals<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(
        vec![lease(1, UNIT), lease(2, UNIT), lease(3, OTHER_UNIT)],
        vec![],
    );

    harness
        .run(
            |tx| {
                LeaseRepository::insert(tx, lease(4, UNIT))?;
                LeaseRepository::remove(tx, id(2))?;

                let on_unit: Vec<LeaseId> = tx
                    .leases_on_unit(UnitId::from_raw(UNIT))?
                    .iter()
                    .map(Lease::id)
                    .collect();
                assert_eq!(on_unit, vec![id(1), id(4)]);

                let all: Vec<LeaseId> = LeaseRepository::all(tx)?.iter().map(Lease::id).collect();
                assert_eq!(all, vec![id(1), id(3), id(4)]);
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

pub fn all_ledgers_include_staged_saves_in_lease_id_order<H: UnitOfWorkHarness>() {
    let committed_three = LeaseLedger::new(id(3), ils());
    let mut harness = H::seeded(
        vec![],
        vec![LeaseLedger::new(id(1), ils()), committed_three.clone()],
    );

    harness
        .run(
            |tx| {
                LeaseLedgerRepository::save(tx, ledger_with_rent(2))?;
                LeaseLedgerRepository::save(tx, ledger_with_rent(3))?;

                let all = LeaseLedgerRepository::all(tx)?;
                let ids: Vec<LeaseId> = all.iter().map(LeaseLedger::lease_id).collect();
                assert_eq!(ids, vec![id(1), id(2), id(3)]);
                assert_eq!(all[2], ledger_with_rent(3));
                assert_ne!(all[2].entries().len(), committed_three.entries().len());
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

pub fn all_ledgers_exclude_saves_from_a_failed_command<H: UnitOfWorkHarness>() {
    let mut harness = H::seeded(vec![], vec![LeaseLedger::new(id(1), ils())]);
    let before = snapshot(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            LeaseLedgerRepository::save(tx, ledger_with_rent(2))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );
    assert!(result.is_err());
    assert_eq!(snapshot(&harness), before);

    harness
        .run(
            |tx| {
                let ids: Vec<LeaseId> = LeaseLedgerRepository::all(tx)?
                    .iter()
                    .map(LeaseLedger::lease_id)
                    .collect();
                assert_eq!(ids, vec![id(1)]);
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

/// Odd ids carry an address awaiting review with old lines kept; even ids a complete one.
fn property(raw: u64, units: &[(u64, &str)]) -> Property {
    let address = if raw % 2 == 1 {
        PropertyAddressParts {
            street: format!("{raw} Herzl St"),
            house_number: None,
            city: String::new(),
            postal_code: None,
            country: String::new(),
            needs_review: true,
            preserved_lines: vec!["Flat 4".into(), "Haifa".into()],
        }
    } else {
        PropertyAddressParts {
            street: "Herzl St".into(),
            house_number: Some(raw.to_string()),
            city: "Haifa".into(),
            postal_code: Some("3100000".into()),
            country: "IL".into(),
            needs_review: false,
            preserved_lines: Vec::new(),
        }
    };
    Property::restore(PropertyParts {
        id: PropertyId::from_raw(raw),
        address,
        units: units
            .iter()
            .map(|&(unit, label)| UnitParts {
                id: UnitId::from_raw(unit),
                label: label.into(),
                specs: UnitSpecs::default(),
            })
            .collect(),
    })
    .unwrap()
}

fn tenant(raw: u64, name: &str) -> Tenant {
    let details = TenantDetails {
        display_name: name.into(),
        ..TenantDetails::default()
    };
    Tenant::new(TenantId::from_raw(raw), details).unwrap()
}

type PeopleSnapshot = (Vec<Property>, Vec<Tenant>);

fn people<H: UnitOfWorkHarness>(harness: &H) -> PeopleSnapshot {
    (harness.committed_properties(), harness.committed_tenants())
}

fn seeded_with_people<H: UnitOfWorkHarness>(properties: Vec<Property>, tenants: Vec<Tenant>) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                for property in properties {
                    tx.properties().insert(property)?;
                }
                for tenant in tenants {
                    tx.tenants().insert(tenant)?;
                }
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .expect("seeding properties and tenants");
    harness
}

pub fn staged_properties_and_tenants_are_read_inside_the_run_and_committed_with_it<
    H: UnitOfWorkHarness,
>() {
    let mut harness: H = seeded_with_people(vec![property(1, &[(10, "A")])], vec![]);

    harness
        .run(
            |tx| {
                tx.properties().insert(property(2, &[(20, "Ground")]))?;
                tx.tenants().insert(tenant(5, "Dana"))?;

                assert_eq!(
                    tx.properties().get(PropertyId::from_raw(2)),
                    Ok(Some(property(2, &[(20, "Ground")])))
                );
                assert_eq!(
                    tx.properties().property_with_unit(UnitId::from_raw(20)),
                    Ok(Some(property(2, &[(20, "Ground")])))
                );
                let ids: Vec<PropertyId> =
                    tx.properties().all()?.iter().map(Property::id).collect();
                assert_eq!(ids, vec![PropertyId::from_raw(1), PropertyId::from_raw(2)]);
                assert_eq!(
                    tx.tenants().get(TenantId::from_raw(5)),
                    Ok(Some(tenant(5, "Dana")))
                );
                assert_eq!(tx.tenants().all(), Ok(vec![tenant(5, "Dana")]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        people(&harness),
        (
            vec![property(1, &[(10, "A")]), property(2, &[(20, "Ground")])],
            vec![tenant(5, "Dana")]
        )
    );
}

pub fn failing_command_leaves_properties_and_tenants_unchanged<H: UnitOfWorkHarness>() {
    let mut harness: H =
        seeded_with_people(vec![property(1, &[(10, "A")])], vec![tenant(5, "Dana")]);
    let before = people(&harness);

    let result: Result<(), AppError> = harness.run(
        |tx| {
            add_unit(
                tx.properties(),
                PropertyId::from_raw(1),
                "B",
                UnitSpecs::default(),
            )?;
            tx.properties().insert(property(2, &[(20, "Ground")]))?;
            tx.tenants().save(tenant(5, "Dana Levi"))?;
            tx.tenants().insert(tenant(6, "Yossi"))?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(people(&harness), before);
}

pub fn inserting_an_existing_property_or_tenant_id_is_rejected_and_changes_nothing<
    H: UnitOfWorkHarness,
>() {
    let mut harness: H =
        seeded_with_people(vec![property(1, &[(10, "A")])], vec![tenant(5, "Dana")]);
    let before = people(&harness);

    let committed_property = harness.run(
        |tx| {
            tx.tenants().insert(tenant(6, "Yossi"))?;
            tx.properties().insert(property(1, &[(30, "C")]))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        committed_property,
        Err(AppError::PropertyAlreadyExists(PropertyId::from_raw(1)))
    );

    let committed_tenant = harness.run(
        |tx| {
            tx.tenants().insert(tenant(5, "Other Dana"))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        committed_tenant,
        Err(AppError::TenantAlreadyExists(TenantId::from_raw(5)))
    );

    let staged = harness.run(
        |tx| {
            tx.properties().insert(property(2, &[(20, "Ground")]))?;
            assert_eq!(
                tx.properties().insert(property(2, &[(21, "First")])),
                Err(PropertyRepositoryError::AlreadyExists(
                    PropertyId::from_raw(2)
                ))
            );
            tx.tenants().insert(tenant(7, "Noa"))?;
            assert_eq!(
                tx.tenants().insert(tenant(7, "Noa")),
                Err(TenantRepositoryError::AlreadyExists(TenantId::from_raw(7)))
            );
            tx.tenants().insert(tenant(7, "Noa"))?;
            Ok(((), no_events()))
        },
        no_handlers(),
    );
    assert_eq!(
        staged,
        Err(AppError::TenantAlreadyExists(TenantId::from_raw(7)))
    );
    assert_eq!(people(&harness), before);
}

pub fn saving_a_property_or_tenant_never_inserted_is_not_found<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    harness
        .run(
            |tx| {
                assert_eq!(
                    tx.properties().save(property(3, &[])),
                    Err(PropertyRepositoryError::NotFound(PropertyId::from_raw(3)))
                );
                assert_eq!(
                    tx.tenants().save(tenant(4, "Dana")),
                    Err(TenantRepositoryError::NotFound(TenantId::from_raw(4)))
                );
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(people(&harness), (vec![], vec![]));
}

pub fn next_ids_count_committed_and_staged_rows_including_staged_removals<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_people(
        vec![property(2, &[(7, "A")]), property(1, &[(3, "B")])],
        vec![tenant(4, "Dana")],
    );
    harness
        .run(
            |tx| {
                LeaseRepository::insert(tx, lease(3, 7))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    harness
        .run(
            |tx| {
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(4)));
                assert_eq!(
                    tx.properties().next_property_id(),
                    Ok(PropertyId::from_raw(3))
                );
                assert_eq!(tx.properties().next_unit_id(), Ok(UnitId::from_raw(8)));
                assert_eq!(TenantRepository::next_id(tx), Ok(TenantId::from_raw(5)));

                LeaseRepository::insert(tx, lease(4, 7))?;
                tx.properties().insert(property(3, &[(8, "C")]))?;
                tx.tenants().insert(tenant(5, "Yossi"))?;
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(5)));
                assert_eq!(
                    tx.properties().next_property_id(),
                    Ok(PropertyId::from_raw(4))
                );
                assert_eq!(tx.properties().next_unit_id(), Ok(UnitId::from_raw(9)));
                assert_eq!(TenantRepository::next_id(tx), Ok(TenantId::from_raw(6)));

                LeaseRepository::insert(tx, lease(5, 7))?;
                LeaseRepository::remove(tx, id(5))?;
                assert_eq!(LeaseRepository::next_id(tx), Ok(id(6)));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

pub fn draft_lease_sees_a_unit_and_tenant_added_earlier_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    let lease_id = harness
        .run(
            |tx| {
                let address = PropertyAddress::new("Herzl St", Some("1"), "Haifa", None, "IL")?;
                let property_id = add_property(tx.properties(), address)?;
                let unit_id = add_unit(tx.properties(), property_id, "A", UnitSpecs::default())?;
                let details = TenantDetails {
                    display_name: "Dana".into(),
                    ..TenantDetails::default()
                };
                let tenant_id = add_tenant(tx.tenants(), details)?;
                let lease_id = LeaseRepository::next_id(tx)?;

                let (leases, properties, tenants) = tx.lease_drafting();
                let events = draft_lease(
                    leases,
                    &RepositoryUnitLookup(properties),
                    tenants,
                    NewLease {
                        id: lease_id,
                        unit_id,
                        tenant_ids: vec![tenant_id],
                        term: DateRange::new(
                            day(2026, Month::March, 15),
                            day(2027, Month::March, 14),
                        )
                        .unwrap(),
                        rent: shekels(450_000),
                        due_day: 1,
                        deposit: shekels(900_000),
                        notice_days: None,
                    },
                )?;
                Ok((lease_id, events))
            },
            &[],
        )
        .unwrap();

    let leases = harness.committed_leases();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].id(), lease_id);
    assert_eq!(leases[0].status(), LeaseStatus::Draft);
    assert_eq!(harness.committed_properties().len(), 1);
    assert_eq!(harness.committed_tenants().len(), 1);
}

fn pending(start: Date, opening_minor: i64) -> LeaseTracking {
    LeaseTracking::Pending {
        tracking_start: start,
        opening_balance: shekels(opening_minor),
    }
}

fn seeded_with_tracking<H: UnitOfWorkHarness>(records: Vec<(LeaseId, LeaseTracking)>) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                for (lease_id, record) in records {
                    tracking.put(lease_id, record)?;
                }
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .expect("seeding tracking records");
    harness
}

pub fn tracking_put_is_read_back_in_the_same_run_and_committed_with_it<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_tracking(vec![(id(1), LeaseTracking::Held)]);
    let april = pending(day(2026, Month::April, 1), -50_000);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                tracking.put(id(1), april)?;
                tracking.put(id(2), LeaseTracking::Held)?;
                assert_eq!(tracking.get(id(1)), Ok(Some(april)));
                assert_eq!(tracking.held_lease_ids(), Ok(vec![id(2)]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(
        harness.committed_tracking(),
        vec![(id(1), april), (id(2), LeaseTracking::Held)]
    );
}

pub fn failing_run_leaves_committed_tracking_unchanged<H: UnitOfWorkHarness>() {
    let mut harness: H = seeded_with_tracking(vec![
        (id(1), LeaseTracking::Held),
        (id(2), pending(day(2026, Month::April, 1), 120_000)),
    ]);
    let before = harness.committed_tracking();

    let result: Result<(), AppError> = harness.run(
        |tx| {
            let (_, _, tracking) = tx.rent_posting();
            tracking.put(id(1), pending(day(2026, Month::May, 1), 0))?;
            tracking.remove(id(2))?;
            tracking.put(id(3), LeaseTracking::Held)?;
            Err(AppError::LeaseNotFound(id(99)))
        },
        no_handlers(),
    );

    assert_eq!(result, Err(AppError::LeaseNotFound(id(99))));
    assert_eq!(harness.committed_tracking(), before);
}

pub fn removing_tracking_hides_a_committed_record<H: UnitOfWorkHarness>() {
    let may = pending(day(2026, Month::May, 1), 0);
    let mut harness: H = seeded_with_tracking(vec![(id(1), LeaseTracking::Held), (id(2), may)]);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                tracking.remove(id(1))?;
                assert_eq!(tracking.get(id(1)), Ok(None));
                assert_eq!(tracking.held_lease_ids(), Ok(vec![]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert_eq!(harness.committed_tracking(), vec![(id(2), may)]);
}

pub fn pending_opening_balances_list_only_pending_in_lease_id_order<H: UnitOfWorkHarness>() {
    let april = day(2026, Month::April, 1);
    let may = day(2026, Month::May, 1);
    let mut harness: H = seeded_with_tracking(vec![
        (id(7), pending(april, 120_000)),
        (id(2), LeaseTracking::Held),
        (id(5), pending(may, -30_000)),
    ]);

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(5), may, shekels(-30_000)),
                        (id(7), april, shekels(120_000)),
                    ])
                );
                tracking.put(id(3), pending(may, 0))?;
                tracking.put(id(9), pending(april, 45_000))?;
                tracking.put(id(1), pending(april, 10_000))?;
                tracking.remove(id(7))?;
                tracking.put(id(5), LeaseTracking::Held)?;
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(1), april, shekels(10_000)),
                        (id(3), may, shekels(0)),
                        (id(9), april, shekels(45_000)),
                    ])
                );
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    harness
        .run(
            |tx| {
                let (_, _, tracking) = tx.rent_posting();
                assert_eq!(
                    tracking.pending_opening_balances(),
                    Ok(vec![
                        (id(1), april, shekels(10_000)),
                        (id(3), may, shekels(0)),
                        (id(9), april, shekels(45_000)),
                    ])
                );
                tracking.remove(id(1))?;
                tracking.remove(id(3))?;
                tracking.put(id(9), LeaseTracking::Held)?;
                assert_eq!(tracking.pending_opening_balances(), Ok(vec![]));
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

/// A unit lookup that knows exactly the given units, each on its property.
pub struct KnownUnits(BTreeMap<UnitId, PropertyId>);

impl KnownUnits {
    /// The property `new` puts every unit on.
    pub const PROPERTY: PropertyId = PropertyId::from_raw(1);

    pub fn new(ids: impl IntoIterator<Item = UnitId>) -> Self {
        Self::on_properties(ids.into_iter().map(|id| (id, Self::PROPERTY)))
    }

    pub fn on_properties(units: impl IntoIterator<Item = (UnitId, PropertyId)>) -> Self {
        Self(units.into_iter().collect())
    }
}

impl UnitLookup for KnownUnits {
    fn unit_exists(&self, unit_id: UnitId) -> Result<bool, UnitLookupError> {
        Ok(self.0.contains_key(&unit_id))
    }

    fn unit_property(&self, unit_id: UnitId) -> Result<Option<PropertyId>, UnitLookupError> {
        Ok(self.0.get(&unit_id).copied())
    }

    fn property_exists(&self, property_id: PropertyId) -> Result<bool, UnitLookupError> {
        Ok(self.0.values().any(|owner| *owner == property_id))
    }
}

/// A tenant repository held in memory, without a unit of work.
#[derive(Default)]
pub struct InMemoryTenants(BTreeMap<TenantId, Tenant>);

impl InMemoryTenants {
    /// Holds one tenant per id, each named after its id.
    pub fn with_ids(ids: impl IntoIterator<Item = TenantId>) -> Self {
        Self(
            ids.into_iter()
                .map(|id| {
                    let details = TenantDetails {
                        display_name: format!("Tenant {}", id.raw()),
                        ..TenantDetails::default()
                    };
                    (id, Tenant::new(id, details).expect("a non-blank name"))
                })
                .collect(),
        )
    }
}

impl TenantRepository for InMemoryTenants {
    fn get(&self, id: TenantId) -> Result<Option<Tenant>, TenantRepositoryError> {
        Ok(self.0.get(&id).cloned())
    }

    fn insert(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        if self.0.contains_key(&tenant.id()) {
            return Err(TenantRepositoryError::AlreadyExists(tenant.id()));
        }
        self.0.insert(tenant.id(), tenant);
        Ok(())
    }

    fn save(&mut self, tenant: Tenant) -> Result<(), TenantRepositoryError> {
        match self.0.get_mut(&tenant.id()) {
            Some(stored) => {
                *stored = tenant;
                Ok(())
            }
            None => Err(TenantRepositoryError::NotFound(tenant.id())),
        }
    }

    fn all(&self) -> Result<Vec<Tenant>, TenantRepositoryError> {
        Ok(self.0.values().cloned().collect())
    }

    fn next_id(&self) -> Result<TenantId, TenantRepositoryError> {
        let highest = self.0.keys().map(|id| id.raw()).max();
        Ok(TenantId::from_raw(highest.unwrap_or(0) + 1))
    }
}

pub(crate) fn document_on(raw: u64, links: Vec<DocumentLink>) -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(raw),
        file: DocumentFile {
            blob_address: BlobAddress::parse(&format!("{raw:064x}")).unwrap(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: "invented contract.pdf".into(),
            viewable_kind: None,
        },
        added_at: day(2026, Month::March, 15),
        links,
        note: None,
    })
}

fn unlinked_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: DocumentId,
    link: DocumentLink,
) {
    harness
        .run(
            |tx| {
                unlink_document(tx.documents().0, document, link)?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
}

/// The document as committed, and the ids of every Unlinked document.
pub(super) fn committed_document<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: DocumentId,
) -> (Option<Document>, Vec<DocumentId>) {
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                let unlinked = documents
                    .list_matching(&DocumentFilter {
                        linked: LinkedState::Unlinked,
                        ..DocumentFilter::default()
                    })?
                    .iter()
                    .map(Document::id)
                    .collect();
                Ok(((documents.get(document)?, unlinked), no_events()))
            },
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d11_unlinking_removes_only_the_chosen_link<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let shared = DocumentId::from_raw(1);
    let bystander = document_on(2, vec![unit]);
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                documents.save(&document_on(1, vec![unit, tenant]))?;
                documents.save(&bystander)?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    unlinked_in_a_run(&mut harness, shared, unit);
    assert_eq!(
        committed_document(&mut harness, shared),
        (Some(document_on(1, vec![tenant])), vec![])
    );

    unlinked_in_a_run(&mut harness, shared, tenant);
    assert_eq!(
        committed_document(&mut harness, shared),
        (Some(document_on(1, vec![])), vec![shared])
    );
    assert_eq!(
        committed_document(&mut harness, bystander.id()).0,
        Some(bystander)
    );
}

fn linked_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    id: DocumentId,
    link: DocumentLink,
) -> bool {
    harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                let mut document = documents.get(id)?.ok_or(AppError::DocumentNotFound(id))?;
                let changed = document.link_to(link);
                documents.save(&document)?;
                Ok((changed, no_events()))
            },
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d12_linking_again_leaves_one_link_per_record<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let filed = DocumentId::from_raw(1);
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                tx.documents().0.save(&document_on(1, vec![]))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();

    assert!(linked_in_a_run(&mut harness, filed, unit));
    assert!(!linked_in_a_run(&mut harness, filed, unit));
    assert!(linked_in_a_run(&mut harness, filed, tenant));
    assert!(!linked_in_a_run(&mut harness, filed, tenant));
    assert_eq!(
        committed_document(&mut harness, filed),
        (Some(document_on(1, vec![unit, tenant])), vec![])
    );
}

fn saved_in_a_run<H: UnitOfWorkHarness>(
    harness: &mut H,
    document: &Document,
) -> Result<(), DocumentRepositoryError> {
    harness
        .run(
            |tx| Ok((tx.documents().0.save(document), no_events())),
            no_handlers(),
        )
        .unwrap()
}

pub fn inv_d13_a_second_document_at_one_address_is_refused<H: UnitOfWorkHarness>() {
    let unit = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 7,
    };
    let tenant = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 7,
    };
    let first = document_on(1, vec![unit]);
    let mut parts = document_on(1, vec![tenant]).into_parts();
    parts.id = DocumentId::from_raw(2);
    let second = Document::restore(parts);
    let refused = |result: &Result<(), DocumentRepositoryError>| {
        matches!(result, Err(DocumentRepositoryError::Storage(_)))
    };
    let mut harness = H::empty();

    let staged = harness
        .run(
            |tx| {
                let documents = tx.documents().0;
                documents.save(&first)?;
                Ok((documents.save(&second), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    assert!(refused(&staged), "{staged:?}");

    let committed = saved_in_a_run(&mut harness, &second);
    assert!(refused(&committed), "{committed:?}");
    assert_eq!(
        committed_document(&mut harness, first.id()).0,
        Some(first.clone())
    );
    assert_eq!(committed_document(&mut harness, second.id()).0, None);

    let relinked = document_on(1, vec![tenant]);
    assert_eq!(saved_in_a_run(&mut harness, &relinked), Ok(()));
    assert_eq!(
        committed_document(&mut harness, first.id()).0,
        Some(relinked)
    );

    harness
        .run(
            |tx| {
                tx.documents().0.delete(first.id())?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    assert_eq!(saved_in_a_run(&mut harness, &second), Ok(()));
    assert_eq!(
        committed_document(&mut harness, second.id()).0,
        Some(second)
    );
}

/// Property 1 holds units 1 and 2, property 2 holds unit 3; draft lease 1 (tenant 1) is on unit
/// 1. Each document is named for where it is filed, and only "lease-only" has no sniffed kind.
struct Filed {
    on_property: DocumentId,
    on_unit: DocumentId,
    lease_only: DocumentId,
    on_lease_and_tenant: DocumentId,
    tenant_only: DocumentId,
    on_other_property: DocumentId,
    unlinked: DocumentId,
    on_sibling_unit: DocumentId,
}

struct FiledTree<H> {
    harness: H,
    property: [DocumentLink; 2],
    unit: [DocumentLink; 3],
    tenant: DocumentLink,
    documents: Filed,
}

pub(crate) fn typed_document(
    raw: u64,
    name: &str,
    kind: Option<ViewableKind>,
    links: Vec<DocumentLink>,
) -> Document {
    let mut parts = document_on(raw, links).into_parts();
    parts.file.original_name = name.into();
    parts.file.viewable_kind = kind;
    Document::restore(parts)
}

fn filed_tree<H: UnitOfWorkHarness>() -> FiledTree<H> {
    let mut harness = H::empty();
    let (property, unit, lease, tenant) = harness
        .run(
            |tx| {
                let address =
                    PropertyAddress::new("Invented Lane", Some("9"), "Springfield", None, "ZZ")?;
                let first = add_property(tx.properties(), address.clone())?;
                let second = add_property(tx.properties(), address)?;
                let units = [
                    add_unit(tx.properties(), first, "Flat 1", UnitSpecs::default())?,
                    add_unit(tx.properties(), first, "Flat 2", UnitSpecs::default())?,
                    add_unit(tx.properties(), second, "Flat 3", UnitSpecs::default())?,
                ];
                let details = TenantDetails {
                    display_name: "Invented Tenant".into(),
                    ..TenantDetails::default()
                };
                let tenant = add_tenant(tx.tenants(), details)?;
                let lease = Lease::draft(NewLease {
                    id: LeaseRepository::next_id(tx)?,
                    unit_id: units[0],
                    tenant_ids: vec![tenant],
                    term: DateRange::new(day(2026, Month::June, 1), day(2027, Month::May, 31))
                        .unwrap(),
                    rent: shekels(450_000),
                    due_day: 1,
                    deposit: shekels(0),
                    notice_days: None,
                })?;
                let lease_id = lease.id();
                LeaseRepository::insert(tx, lease)?;
                Ok(((first, second, units, lease_id, tenant), no_events()))
            },
            no_handlers(),
        )
        .map(|(first, second, units, lease, tenant)| {
            let to = |kind, entity_id| DocumentLink { kind, entity_id };
            (
                [first, second].map(|id| to(EntityKind::Property, id.raw())),
                units.map(|id| to(EntityKind::Unit, id.raw())),
                to(EntityKind::Lease, lease.raw()),
                to(EntityKind::Tenant, tenant.raw()),
            )
        })
        .unwrap();

    let stored = [
        typed_document(1, "deed.pdf", Some(ViewableKind::Pdf), vec![property[0]]),
        typed_document(2, "keys.png", Some(ViewableKind::Png), vec![unit[0]]),
        typed_document(3, "lease-only.pdf", None, vec![lease]),
        typed_document(
            4,
            "signed.jpg",
            Some(ViewableKind::Jpeg),
            vec![lease, tenant],
        ),
        typed_document(5, "id-card.pdf", Some(ViewableKind::Pdf), vec![tenant]),
        typed_document(6, "meter.pdf", Some(ViewableKind::Pdf), vec![unit[2]]),
        typed_document(7, "receipt.gif", Some(ViewableKind::Gif), vec![]),
        typed_document(8, "hall.webp", Some(ViewableKind::Webp), vec![unit[1]]),
    ];
    harness
        .run(
            |tx| {
                for document in &stored {
                    tx.documents().0.save(document)?;
                }
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    let id = DocumentId::from_raw;
    FiledTree {
        harness,
        property,
        unit,
        tenant,
        documents: Filed {
            on_property: id(1),
            on_unit: id(2),
            lease_only: id(3),
            on_lease_and_tenant: id(4),
            tenant_only: id(5),
            on_other_property: id(6),
            unlinked: id(7),
            on_sibling_unit: id(8),
        },
    }
}

fn browsed<H: UnitOfWorkHarness>(
    harness: &mut H,
    query: DocumentQuery,
) -> Result<DocumentBrowse, AppError> {
    harness.run(
        |tx| {
            let (documents, properties, leases, _, expenses, _) = tx.document_linking();
            Ok((
                browse_documents(documents, properties, leases, expenses, query)?,
                no_events(),
            ))
        },
        no_handlers(),
    )
}

fn listed_by<H: UnitOfWorkHarness>(harness: &mut H, query: DocumentQuery) -> Vec<DocumentId> {
    let mut ids: Vec<_> = browsed(harness, query)
        .unwrap()
        .documents
        .iter()
        .map(Document::id)
        .collect();
    ids.sort();
    ids
}

fn ticked(records: &[DocumentLink]) -> DocumentQuery {
    DocumentQuery {
        records: records.iter().copied().collect(),
        ..DocumentQuery::default()
    }
}

fn sorted(mut ids: Vec<DocumentId>) -> Vec<DocumentId> {
    ids.sort();
    ids
}

pub fn inv_d14_ticks_widen_within_a_kind_and_narrow_across_kinds<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        property,
        unit,
        tenant,
        documents: d,
    } = filed_tree::<H>();
    let mut listed = |records: &[DocumentLink]| listed_by(&mut harness, ticked(records));

    assert_eq!(
        listed(&[property[0]]),
        vec![
            d.on_property,
            d.on_unit,
            d.lease_only,
            d.on_lease_and_tenant,
            d.on_sibling_unit
        ]
    );
    assert_eq!(
        listed(&[unit[0]]),
        vec![d.on_unit, d.lease_only, d.on_lease_and_tenant]
    );
    assert_eq!(
        listed(&[tenant]),
        vec![d.on_lease_and_tenant, d.tenant_only],
        "a tenant covers only what is linked to it directly"
    );
    assert_eq!(
        listed(&[property[0], tenant]),
        vec![d.on_lease_and_tenant],
        "kinds narrow, each through its own link"
    );
    assert_eq!(
        listed(&[property[0], property[1]]),
        vec![
            d.on_property,
            d.on_unit,
            d.lease_only,
            d.on_lease_and_tenant,
            d.on_other_property,
            d.on_sibling_unit
        ]
    );
    assert_eq!(
        listed(&[unit[0], unit[2]]),
        vec![
            d.on_unit,
            d.lease_only,
            d.on_lease_and_tenant,
            d.on_other_property
        ]
    );
    assert_eq!(
        listed(&[unit[1], tenant]),
        Vec::<DocumentId>::new(),
        "no document is on both"
    );
    assert_eq!(listed(&[]).len(), 8);

    let every = harness
        .run(
            |tx| {
                Ok((
                    tx.documents().0.list_matching(&DocumentFilter::default())?,
                    no_events(),
                ))
            },
            no_handlers(),
        )
        .unwrap();
    assert_eq!(every.len(), 8);
}

pub fn inv_d15_file_type_filter_and_counts_follow_the_sniffed_kind<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        unit,
        documents: d,
        ..
    } = filed_tree::<H>();
    let mut of_types = |types: &[FileType]| {
        listed_by(
            &mut harness,
            DocumentQuery {
                file_types: types.iter().copied().collect(),
                ..DocumentQuery::default()
            },
        )
    };

    assert_eq!(
        of_types(&[FileType::Other]),
        vec![d.lease_only],
        "a file claimed as a PDF but not sniffed as one is Other"
    );
    assert_eq!(
        of_types(&[FileType::Image]),
        vec![
            d.on_unit,
            d.on_lease_and_tenant,
            d.unlinked,
            d.on_sibling_unit
        ]
    );
    assert_eq!(
        of_types(&[FileType::Pdf]),
        vec![d.on_property, d.tenant_only, d.on_other_property]
    );
    assert_eq!(
        of_types(&[FileType::Image, FileType::Pdf]),
        sorted(vec![
            d.on_property,
            d.on_unit,
            d.on_lease_and_tenant,
            d.tenant_only,
            d.on_other_property,
            d.unlinked,
            d.on_sibling_unit
        ])
    );
    assert_eq!(
        of_types(&[FileType::Pdf, FileType::Other]),
        vec![
            d.on_property,
            d.lease_only,
            d.tenant_only,
            d.on_other_property
        ]
    );

    let counts = browsed(&mut harness, DocumentQuery::default())
        .unwrap()
        .counts;
    assert_eq!(counts.of_type(FileType::Image), 4);
    assert_eq!(counts.of_type(FileType::Pdf), 3);
    assert_eq!(counts.of_type(FileType::Other), 1);
    let narrowed = browsed(
        &mut harness,
        DocumentQuery {
            search: Some("pdf".into()),
            records: [unit[0]].into(),
            file_types: [FileType::Pdf].into(),
            linked: LinkedState::Linked,
        },
    )
    .unwrap();
    assert_eq!(narrowed.documents.len(), 0);
    assert_eq!(narrowed.counts, counts);
}

pub fn inv_d16_linked_state_combines_with_records_and_types<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        unit,
        tenant,
        documents: d,
        ..
    } = filed_tree::<H>();
    let in_state = |linked: LinkedState, query: DocumentQuery| DocumentQuery { linked, ..query };

    let linked = listed_by(
        &mut harness,
        in_state(LinkedState::Linked, DocumentQuery::default()),
    );
    assert_eq!(linked.len(), 7);
    assert!(!linked.contains(&d.unlinked));
    assert_eq!(
        listed_by(
            &mut harness,
            in_state(LinkedState::Unlinked, DocumentQuery::default())
        ),
        vec![d.unlinked]
    );
    assert_eq!(
        listed_by(
            &mut harness,
            in_state(LinkedState::All, DocumentQuery::default())
        )
        .len(),
        8
    );
    assert_eq!(
        listed_by(
            &mut harness,
            in_state(LinkedState::Linked, ticked(&[unit[0]]))
        ),
        listed_by(&mut harness, ticked(&[unit[0]]))
    );

    let unlinked_of = |types: &[FileType]| DocumentQuery {
        linked: LinkedState::Unlinked,
        file_types: types.iter().copied().collect(),
        ..DocumentQuery::default()
    };
    assert_eq!(
        listed_by(&mut harness, unlinked_of(&[FileType::Image])),
        vec![d.unlinked]
    );
    assert!(listed_by(&mut harness, unlinked_of(&[FileType::Pdf])).is_empty());

    for record in [tenant, unit[0]] {
        assert_eq!(
            browsed(
                &mut harness,
                in_state(LinkedState::Unlinked, ticked(&[record]))
            ),
            Err(AppError::Documents(DocumentsError::UnlinkedWithRecord)),
            "{record:?}"
        );
    }
}

fn bulk_linked<H: UnitOfWorkHarness>(
    harness: &mut H,
    ids: &[u64],
    changes: &[LinkChange],
) -> Result<(), AppError> {
    let ids: Vec<_> = ids.iter().copied().map(DocumentId::from_raw).collect();
    harness.run(
        |tx| {
            let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
            let linked = RepositoryLinkedEntities {
                properties,
                leases,
                tenants,
                expenses,
                vendors,
            };
            bulk_link_documents(documents, &linked, &ids, changes)?;
            Ok(((), no_events()))
        },
        no_handlers(),
    )
}

fn every_document<H: UnitOfWorkHarness>(harness: &mut H) -> Vec<Document> {
    let mut all = harness
        .run(
            |tx| {
                let all = tx.documents().0.list_matching(&DocumentFilter::default())?;
                Ok((all, no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    all.sort_by_key(Document::id);
    all
}

fn links_of<H: UnitOfWorkHarness>(harness: &mut H, raw: u64) -> Vec<DocumentLink> {
    committed_document(harness, DocumentId::from_raw(raw))
        .0
        .unwrap()
        .links()
        .to_vec()
}

fn link(link: DocumentLink) -> LinkChange {
    LinkChange { link, linked: true }
}

fn unlink(link: DocumentLink) -> LinkChange {
    LinkChange {
        link,
        linked: false,
    }
}

pub fn inv_d17_bulk_linking_applies_every_change_in_one_run<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        property,
        unit,
        tenant,
        ..
    } = filed_tree::<H>();
    let gone = DocumentLink {
        kind: EntityKind::Unit,
        entity_id: 999,
    };
    harness
        .run(
            |tx| {
                tx.documents().0.save(&document_on(9, vec![gone, tenant]))?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    let before = every_document(&mut harness);

    bulk_linked(
        &mut harness,
        &[1, 2, 7],
        &[link(tenant), unlink(unit[0]), link(property[0])],
    )
    .unwrap();
    assert_eq!(links_of(&mut harness, 1), vec![property[0], tenant]);
    assert_eq!(links_of(&mut harness, 2), vec![tenant, property[0]]);
    assert_eq!(links_of(&mut harness, 7), vec![tenant, property[0]]);
    let untouched = |all: Vec<Document>| -> Vec<Document> {
        all.into_iter()
            .filter(|document| ![1, 2, 7].contains(&document.id().raw()))
            .collect()
    };
    assert_eq!(
        untouched(every_document(&mut harness)),
        untouched(before.clone())
    );

    bulk_linked(&mut harness, &[5], &[link(unit[1]), unlink(unit[1])]).unwrap();
    assert_eq!(links_of(&mut harness, 5), vec![tenant]);

    bulk_linked(&mut harness, &[9], &[unlink(gone)]).unwrap();
    assert_eq!(links_of(&mut harness, 9), vec![tenant]);

    let settled = every_document(&mut harness);
    bulk_linked(&mut harness, &[1, 2, 7], &[]).unwrap();
    bulk_linked(&mut harness, &[1, 7], &[link(tenant), unlink(unit[2])]).unwrap();
    assert_eq!(every_document(&mut harness), settled);
}

pub fn inv_d17_a_failure_inside_the_batch_changes_no_document<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        unit,
        tenant,
        ..
    } = filed_tree::<H>();
    let before = every_document(&mut harness);
    let changes = [link(tenant), unlink(unit[0])];
    let missing = DocumentId::from_raw(99);

    for ids in [[1, 99, 2], [1, 2, 99]] {
        assert_eq!(
            bulk_linked(&mut harness, &ids, &changes),
            Err(AppError::DocumentNotFound(missing)),
            "{ids:?}"
        );
        assert_eq!(every_document(&mut harness), before, "{ids:?}");
    }

    let unknown = DocumentLink {
        kind: EntityKind::Tenant,
        entity_id: 999,
    };
    assert_eq!(
        bulk_linked(&mut harness, &[1, 2], &[link(tenant), link(unknown)]),
        Err(AppError::UnknownLinkedEntity(unknown))
    );
    assert_eq!(every_document(&mut harness), before);
}

fn bulk_deleted<H: UnitOfWorkHarness>(
    harness: &mut H,
    ids: &[u64],
) -> Result<Vec<BlobAddress>, AppError> {
    let ids: Vec<_> = ids.iter().copied().map(DocumentId::from_raw).collect();
    harness.run(
        |tx| {
            let released = bulk_delete_documents(tx.documents().0, &ids)?;
            Ok((released, no_events()))
        },
        no_handlers(),
    )
}

fn listed_for<H: UnitOfWorkHarness>(harness: &mut H, link: DocumentLink) -> Vec<u64> {
    harness
        .run(
            |tx| {
                let listed = tx.documents().0.list_for(link.kind, link.entity_id)?;
                Ok((listed, no_events()))
            },
            no_handlers(),
        )
        .unwrap()
        .iter()
        .map(|document| document.id().raw())
        .collect()
}

pub fn inv_d18_bulk_delete_removes_every_selected_document_and_its_links<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        property,
        unit,
        tenant,
        ..
    } = filed_tree::<H>();
    let before = every_document(&mut harness);
    let addresses: Vec<BlobAddress> = before
        .iter()
        .filter(|document| [1, 4, 7].contains(&document.id().raw()))
        .map(|document| document.blob_address().clone())
        .collect();

    let released = bulk_deleted(&mut harness, &[1, 4, 1, 7, 4]).unwrap();

    assert_eq!(released, addresses);
    let remaining: Vec<u64> = every_document(&mut harness)
        .iter()
        .map(|document| document.id().raw())
        .collect();
    assert_eq!(remaining, vec![2, 3, 5, 6, 8]);
    assert_eq!(
        every_document(&mut harness),
        before
            .into_iter()
            .filter(|document| ![1, 4, 7].contains(&document.id().raw()))
            .collect::<Vec<_>>()
    );
    assert_eq!(listed_for(&mut harness, property[0]), Vec::<u64>::new());
    assert_eq!(listed_for(&mut harness, tenant), vec![5]);
    assert_eq!(listed_for(&mut harness, unit[0]), vec![2]);

    assert_eq!(bulk_deleted(&mut harness, &[]), Ok(Vec::new()));
}

pub fn inv_d18_a_missing_id_deletes_nothing<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        property,
        tenant,
        ..
    } = filed_tree::<H>();
    let before = every_document(&mut harness);
    let missing = DocumentId::from_raw(99);

    for ids in [[1, 99, 4], [1, 4, 99]] {
        assert_eq!(
            bulk_deleted(&mut harness, &ids),
            Err(AppError::DocumentNotFound(missing)),
            "{ids:?}"
        );
        assert_eq!(every_document(&mut harness), before, "{ids:?}");
        assert_eq!(listed_for(&mut harness, property[0]), vec![1], "{ids:?}");
        assert_eq!(listed_for(&mut harness, tenant), vec![4, 5], "{ids:?}");
    }
}

fn renamed<H: UnitOfWorkHarness>(harness: &mut H, raw: u64, name: &str) -> Result<(), AppError> {
    harness.run(
        |tx| {
            rename_document(tx.documents().0, DocumentId::from_raw(raw), name)?;
            Ok(((), no_events()))
        },
        no_handlers(),
    )
}

fn noted<H: UnitOfWorkHarness>(
    harness: &mut H,
    raw: u64,
    note: Option<&str>,
) -> Result<(), AppError> {
    harness.run(
        |tx| {
            set_document_note(tx.documents().0, DocumentId::from_raw(raw), note)?;
            Ok(((), no_events()))
        },
        no_handlers(),
    )
}

fn stored<H: UnitOfWorkHarness>(harness: &mut H, raw: u64) -> Document {
    every_document(harness)
        .into_iter()
        .find(|document| document.id().raw() == raw)
        .expect("the document is stored")
}

fn searched(search: &str, linked: LinkedState) -> DocumentQuery {
    DocumentQuery {
        search: Some(search.into()),
        linked,
        ..DocumentQuery::default()
    }
}

pub fn inv_d20_search_matches_name_or_note_ignoring_case<H: UnitOfWorkHarness>() {
    let FiledTree {
        mut harness,
        documents: d,
        ..
    } = filed_tree::<H>();
    for (raw, note) in [
        (2, "boiler serviced"),
        (7, "Boiler manual"),
        (3, "1000 paid"),
        (6, "100% paid"),
        (5, "rent_due"),
        (8, "rent due"),
    ] {
        noted(&mut harness, raw, Some(note)).unwrap();
    }
    let mut listed = |search: &str, linked| listed_by(&mut harness, searched(search, linked));

    assert_eq!(
        listed("BOILER", LinkedState::All),
        vec![d.on_unit, d.unlinked]
    );
    assert_eq!(listed("DEED", LinkedState::All), vec![d.on_property]);
    assert_eq!(listed("boiler", LinkedState::Unlinked), vec![d.unlinked]);
    assert_eq!(listed("boiler", LinkedState::Linked), vec![d.on_unit]);
    assert_eq!(
        listed("deed", LinkedState::Unlinked),
        Vec::<DocumentId>::new(),
        "the name-or-note match still narrows with the linked state"
    );
    assert_eq!(listed("0%", LinkedState::All), vec![d.on_other_property]);
    assert_eq!(listed("t_d", LinkedState::All), vec![d.tenant_only]);
    assert_eq!(
        listed("PDF", LinkedState::All),
        vec![
            d.on_property,
            d.lease_only,
            d.tenant_only,
            d.on_other_property
        ]
    );

    let all = browsed(&mut harness, DocumentQuery::default()).unwrap();
    let narrowed = browsed(&mut harness, searched("boiler", LinkedState::All)).unwrap();
    assert_eq!(narrowed.counts, all.counts, "counts stay absolute");
}

pub fn inv_d21_rename_and_note_are_checked_on_save_and_persist<H: UnitOfWorkHarness>() {
    let FiledTree { mut harness, .. } = filed_tree::<H>();
    let name_of = |harness: &mut H, raw| stored(harness, raw).original_name().to_owned();
    let note_of = |harness: &mut H, raw| stored(harness, raw).note().map(str::to_owned);
    let refused = |error| Err(AppError::Documents(error));

    renamed(&mut harness, 1, "  lease.pdf  ").unwrap();
    assert_eq!(name_of(&mut harness, 1), "lease.pdf");
    renamed(&mut harness, 2, "lease.pdf").unwrap();
    assert_eq!(
        name_of(&mut harness, 2),
        "lease.pdf",
        "duplicates are allowed"
    );
    assert_eq!(name_of(&mut harness, 1), "lease.pdf");

    assert_eq!(
        renamed(&mut harness, 1, "   "),
        refused(DocumentsError::EmptyName)
    );
    let longest = "n".repeat(255);
    renamed(&mut harness, 1, &format!(" {longest} ")).unwrap();
    assert_eq!(name_of(&mut harness, 1), longest);
    assert_eq!(
        renamed(&mut harness, 1, &"n".repeat(256)),
        refused(DocumentsError::NameTooLong)
    );
    assert_eq!(name_of(&mut harness, 1), longest);
    let hebrew = "א".repeat(255);
    renamed(&mut harness, 3, &hebrew).unwrap();
    assert_eq!(name_of(&mut harness, 3), hebrew);

    noted(&mut harness, 4, Some("  boiler serviced  ")).unwrap();
    assert_eq!(note_of(&mut harness, 4).as_deref(), Some("boiler serviced"));
    let longest_note = "é".repeat(2000);
    noted(&mut harness, 4, Some(&longest_note)).unwrap();
    assert_eq!(note_of(&mut harness, 4), Some(longest_note.clone()));
    assert_eq!(
        noted(&mut harness, 4, Some(&"é".repeat(2001))),
        refused(DocumentsError::NoteTooLong)
    );
    assert_eq!(note_of(&mut harness, 4), Some(longest_note));
    noted(&mut harness, 4, Some("   ")).unwrap();
    assert_eq!(note_of(&mut harness, 4), None);

    let missing = DocumentId::from_raw(99);
    assert_eq!(
        renamed(&mut harness, 99, "x.pdf"),
        Err(AppError::DocumentNotFound(missing))
    );
    assert_eq!(
        noted(&mut harness, 99, None),
        Err(AppError::DocumentNotFound(missing))
    );

    let long_stored = typed_document(9, &"s".repeat(300), None, vec![]);
    harness
        .run(
            |tx| {
                tx.documents().0.save(&long_stored)?;
                Ok(((), no_events()))
            },
            no_handlers(),
        )
        .unwrap();
    assert_eq!(
        stored(&mut harness, 9),
        long_stored,
        "restore applies no checks"
    );
}
