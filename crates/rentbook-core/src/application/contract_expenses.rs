//! Expense cases of the unit-of-work contract, listed in
//! [`unit_of_work_contract!`](crate::unit_of_work_contract).

use time::{Date, Month};

use crate::documents::application::{link_document, RepositoryLinkedEntities};
use crate::documents::domain::{Document, DocumentLink, EntityKind};
use crate::expenses::application::{edit_expense, record_expense};
use crate::expenses::domain::{Expense, ExpenseCategory, ExpenseDetails, ExpensesError};
use crate::properties::application::{add_property, add_unit, RepositoryUnitLookup};
use crate::properties::domain::{PropertyAddress, UnitSpecs};
use crate::shared::{Currency, DocumentId, ExpenseId, Money, PropertyId, UnitId};

use super::contract::{committed_document, document_on, UnitOfWorkHarness};
use super::{delete_expense, AppError, UnitOfWorkTransaction};

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn details(property_id: Option<PropertyId>, unit_id: Option<UnitId>, minor: i64) -> ExpenseDetails {
    ExpenseDetails {
        property_id,
        unit_id,
        category: ExpenseCategory::Repair,
        amount: Money::new(minor, ils(), ils()).unwrap(),
        paid_on: Date::from_calendar_date(2026, Month::March, 10).unwrap(),
        note: Some("invented boiler repair".into()),
        vendor_id: None,
    }
}

fn general(minor: i64) -> ExpenseDetails {
    details(None, None, minor)
}

fn record(
    tx: &mut dyn UnitOfWorkTransaction,
    details: ExpenseDetails,
) -> Result<ExpenseId, AppError> {
    let (expenses, vendors, properties) = tx.expenses_and_vendors();
    record_expense(
        expenses,
        vendors,
        &RepositoryUnitLookup(properties),
        details,
    )
}

fn edit(
    tx: &mut dyn UnitOfWorkTransaction,
    id: ExpenseId,
    details: ExpenseDetails,
) -> Result<(), AppError> {
    let (expenses, vendors, properties) = tx.expenses_and_vendors();
    edit_expense(
        expenses,
        vendors,
        &RepositoryUnitLookup(properties),
        id,
        details,
    )
}

fn listed(tx: &mut dyn UnitOfWorkTransaction) -> Result<Vec<Expense>, AppError> {
    Ok(tx.expenses().0.list()?)
}

fn committed_expenses<H: UnitOfWorkHarness>(harness: &mut H) -> Vec<Expense> {
    harness
        .run(|tx| Ok((listed(tx)?, Vec::<()>::new())), &[])
        .unwrap()
}

fn ids(expenses: &[Expense]) -> Vec<u64> {
    expenses.iter().map(|expense| expense.id().raw()).collect()
}

fn seeded_with_general_expenses<H: UnitOfWorkHarness>(amounts: &[i64]) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                for &minor in amounts {
                    record(tx, general(minor))?;
                }
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .expect("seeding expenses");
    harness
}

/// A property with one unit and a second property, staged in the caller's run.
fn two_properties(
    tx: &mut dyn UnitOfWorkTransaction,
) -> Result<(PropertyId, UnitId, PropertyId), AppError> {
    let north = add_property(
        tx.properties(),
        PropertyAddress::new("Herzl St", Some("1"), "Haifa", None, "IL")?,
    )?;
    let flat = add_unit(tx.properties(), north, "A", UnitSpecs::default())?;
    let south = add_property(
        tx.properties(),
        PropertyAddress::new("Hanassi Ave", Some("7"), "Haifa", None, "IL")?,
    )?;
    Ok((north, flat, south))
}

pub fn expenses_saved_and_removed_in_a_run_are_read_back_and_committed<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000]);

    let inside = harness
        .run(
            |tx| {
                let second = record(tx, general(20_000))?;
                let third = record(tx, general(30_000))?;
                tx.expenses().0.remove(ExpenseId::from_raw(1))?;
                let expenses = tx.expenses().0;
                let seen = (
                    expenses.get(ExpenseId::from_raw(1))?,
                    expenses.get(second)?.map(|e| e.amount().minor()),
                    ids(&expenses.list()?),
                );
                assert_eq!(third.raw(), 3);
                Ok((seen, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    assert_eq!(inside, (None, Some(20_000), vec![2, 3]));
    let committed = committed_expenses(&mut harness);
    assert_eq!(ids(&committed), vec![2, 3]);
    assert_eq!(committed[1].amount().minor(), 30_000);
}

pub fn failing_run_leaves_expenses_unchanged<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000, 20_000]);
    let before = committed_expenses(&mut harness);

    let outcome = harness.run(
        |tx| {
            record(tx, general(30_000))?;
            edit(tx, ExpenseId::from_raw(1), general(99_000))?;
            tx.expenses().0.remove(ExpenseId::from_raw(2))?;
            Err::<((), Vec<()>), _>(AppError::Storage("disk unplugged".into()))
        },
        &[],
    );

    assert!(matches!(outcome, Err(AppError::Storage(_))));
    assert_eq!(committed_expenses(&mut harness), before);
}

pub fn expense_next_id_counts_removals_staged_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000, 20_000]);

    let (after_committed_removal, after_staged_removal) = harness
        .run(
            |tx| {
                tx.expenses().0.remove(ExpenseId::from_raw(2))?;
                let after_committed_removal = record(tx, general(30_000))?;
                tx.expenses().0.remove(after_committed_removal)?;
                let after_staged_removal = record(tx, general(40_000))?;
                Ok((
                    (after_committed_removal.raw(), after_staged_removal.raw()),
                    Vec::<()>::new(),
                ))
            },
            &[],
        )
        .unwrap();

    assert_eq!((after_committed_removal, after_staged_removal), (3, 4));
    assert_eq!(ids(&committed_expenses(&mut harness)), vec![1, 4]);
}

pub fn inv_e1_a_refused_expense_saves_nothing_and_staged_properties_are_seen<
    H: UnitOfWorkHarness,
>() {
    let mut harness = H::empty();

    let (refusals, listed_after_refusals, recorded) = harness
        .run(
            |tx| {
                let (north, flat, south) = two_properties(tx)?;
                let refusals = [
                    record(tx, details(Some(south), Some(flat), 5_000)),
                    record(tx, details(None, Some(flat), 5_000)),
                    record(tx, details(Some(north), Some(UnitId::from_raw(999)), 5_000)),
                    record(tx, details(Some(PropertyId::from_raw(999)), None, 5_000)),
                ]
                .map(|outcome| match outcome {
                    Err(AppError::Expenses(refusal)) => refusal,
                    other => panic!("expected an INV-E1 refusal, got {other:?}"),
                });
                let listed_after_refusals = listed(tx)?.len();
                let recorded = record(tx, details(Some(north), Some(flat), 5_000))?;
                Ok((
                    (refusals, listed_after_refusals, recorded),
                    Vec::<()>::new(),
                ))
            },
            &[],
        )
        .unwrap();

    assert_eq!(
        refusals,
        [
            ExpensesError::UnitNotOnProperty,
            ExpensesError::UnitWithoutProperty,
            ExpensesError::UnknownUnit,
            ExpensesError::UnknownProperty,
        ]
    );
    assert_eq!(listed_after_refusals, 0);
    let committed = committed_expenses(&mut harness);
    assert_eq!(ids(&committed), vec![recorded.raw()]);
    assert!(committed[0].unit_id().is_some());
}

pub fn a_general_expense_round_trips_with_no_property<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();
    let details = ExpenseDetails {
        category: ExpenseCategory::Accountant,
        paid_on: Date::from_calendar_date(2025, Month::December, 31).unwrap(),
        ..general(123_456)
    };

    let id = harness
        .run(
            |tx| Ok((record(tx, details.clone())?, Vec::<()>::new())),
            &[],
        )
        .unwrap();

    let committed = committed_expenses(&mut harness);
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].id(), id);
    assert_eq!(committed[0].property_id(), None);
    assert_eq!(committed[0].unit_id(), None);
    assert_eq!(committed[0].clone().into_parts().details, details);
}

pub fn an_edited_expense_is_replaced_in_place<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();

    let (id, edited) = harness
        .run(
            |tx| {
                let (north, flat, _) = two_properties(tx)?;
                let id = record(tx, details(Some(north), Some(flat), 5_000))?;
                Ok(((id, general(7_500)), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
    harness
        .run(
            |tx| {
                edit(tx, id, edited.clone())?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let committed = committed_expenses(&mut harness);
    assert_eq!(ids(&committed), vec![id.raw()]);
    assert_eq!(committed[0].clone().into_parts().details, edited);
}

fn link_to_expense(
    tx: &mut dyn UnitOfWorkTransaction,
    document: DocumentId,
    expense: ExpenseId,
) -> Result<Document, AppError> {
    let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
    let linked = RepositoryLinkedEntities {
        properties,
        leases,
        tenants,
        expenses,
        vendors,
    };
    let link = DocumentLink {
        kind: EntityKind::Expense,
        entity_id: expense.raw(),
    };
    link_document(documents, &linked, document, link)
}

pub fn inv_d2_a_document_cannot_link_to_an_expense_never_recorded<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000]);
    let receipt = DocumentId::from_raw(1);
    harness
        .run(
            |tx| {
                tx.documents().0.save(&document_on(1, vec![]))?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let refused = harness.run(
        |tx| {
            link_to_expense(tx, receipt, ExpenseId::from_raw(2))?;
            Ok(((), Vec::<()>::new()))
        },
        &[],
    );

    let missing = DocumentLink {
        kind: EntityKind::Expense,
        entity_id: 2,
    };
    assert_eq!(refused, Err(AppError::UnknownLinkedEntity(missing)));
    assert_eq!(
        committed_document(&mut harness, receipt),
        (Some(document_on(1, vec![])), vec![receipt])
    );
}

pub fn a_document_links_to_an_expense_recorded_earlier_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();
    let receipt = DocumentId::from_raw(1);

    let expense = harness
        .run(
            |tx| {
                let expense = record(tx, general(10_000))?;
                tx.documents().0.save(&document_on(1, vec![]))?;
                link_to_expense(tx, receipt, expense)?;
                Ok((expense, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let link = DocumentLink {
        kind: EntityKind::Expense,
        entity_id: expense.raw(),
    };
    assert_eq!(
        committed_document(&mut harness, receipt),
        (Some(document_on(1, vec![link])), vec![])
    );
}

fn expense_link(expense: u64) -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Expense,
        entity_id: expense,
    }
}

fn deleted<H: UnitOfWorkHarness>(harness: &mut H, id: ExpenseId) -> Result<(), AppError> {
    harness.run(
        |tx| {
            delete_expense(tx, id)?;
            Ok(((), Vec::<()>::new()))
        },
        &[],
    )
}

pub fn deleting_an_expense_leaves_its_documents_unlinked<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000, 20_000]);
    let on_property_one = DocumentLink {
        kind: EntityKind::Property,
        entity_id: 1,
    };
    let (receipt, shared, other_expense) = (
        DocumentId::from_raw(1),
        DocumentId::from_raw(2),
        DocumentId::from_raw(3),
    );
    harness
        .run(
            |tx| {
                add_property(
                    tx.properties(),
                    PropertyAddress::new("Herzl St", Some("1"), "Haifa", None, "IL")?,
                )?;
                let documents = tx.documents().0;
                documents.save(&document_on(1, vec![expense_link(1)]))?;
                documents.save(&document_on(2, vec![expense_link(1), on_property_one]))?;
                documents.save(&document_on(3, vec![expense_link(2)]))?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    deleted(&mut harness, ExpenseId::from_raw(1)).unwrap();

    assert_eq!(ids(&committed_expenses(&mut harness)), vec![2]);
    assert_eq!(
        committed_document(&mut harness, receipt),
        (Some(document_on(1, vec![])), vec![receipt])
    );
    assert_eq!(
        committed_document(&mut harness, shared).0,
        Some(document_on(2, vec![on_property_one]))
    );
    assert_eq!(
        committed_document(&mut harness, other_expense).0,
        Some(document_on(3, vec![expense_link(2)]))
    );
}

pub fn deleting_an_expense_not_on_record_changes_nothing<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000]);
    let receipt = DocumentId::from_raw(1);
    harness
        .run(
            |tx| {
                tx.documents()
                    .0
                    .save(&document_on(1, vec![expense_link(1)]))?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
    let before = committed_expenses(&mut harness);

    let missing = ExpenseId::from_raw(9);
    assert_eq!(
        deleted(&mut harness, missing),
        Err(AppError::ExpenseNotFound(missing))
    );

    assert_eq!(committed_expenses(&mut harness), before);
    assert_eq!(
        committed_document(&mut harness, receipt),
        (Some(document_on(1, vec![expense_link(1)])), vec![])
    );
}

pub fn a_new_expense_reusing_a_deleted_id_inherits_no_documents<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_general_expenses::<H>(&[10_000, 20_000]);
    let newest = ExpenseId::from_raw(2);
    harness
        .run(
            |tx| {
                tx.documents()
                    .0
                    .save(&document_on(1, vec![expense_link(newest.raw())]))?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();
    deleted(&mut harness, newest).unwrap();

    let (reused, filed_under_it) = harness
        .run(
            |tx| {
                let reused = record(tx, general(30_000))?;
                let filed = tx
                    .documents()
                    .0
                    .list_for(EntityKind::Expense, reused.raw())?;
                Ok(((reused, filed), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    assert_eq!(reused, newest);
    assert!(filed_under_it.is_empty());
}
