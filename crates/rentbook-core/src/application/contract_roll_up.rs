//! Cases of the unit-of-work contract for how ticked records reach Expense receipts (INV-D22),
//! listed in [`unit_of_work_contract!`](crate::unit_of_work_contract).

use std::collections::BTreeSet;

use time::{Date, Month};

use crate::documents::application::{browse_documents, DocumentBrowse, DocumentQuery};
use crate::documents::domain::{DocumentLink, EntityKind};
use crate::expenses::application::{add_vendor, record_expense, set_vendor_hidden};
use crate::expenses::domain::{
    seeded_category_id, ExpenseDetails, SeededCategoryKey, VendorDetails,
};
use crate::properties::application::{add_property, add_unit, RepositoryUnitLookup};
use crate::properties::domain::{PropertyAddress, UnitSpecs};
use crate::shared::{Currency, Money, PropertyId, UnitId, VendorId};

use super::contract::{document_on, UnitOfWorkHarness};
use super::{AppError, UnitOfWorkTransaction};

fn to(kind: EntityKind, entity_id: u64) -> DocumentLink {
    DocumentLink { kind, entity_id }
}

fn property(raw: u64) -> DocumentLink {
    to(EntityKind::Property, raw)
}

fn unit(raw: u64) -> DocumentLink {
    to(EntityKind::Unit, raw)
}

fn expense(raw: u64) -> DocumentLink {
    to(EntityKind::Expense, raw)
}

fn vendor(raw: u64) -> DocumentLink {
    to(EntityKind::Vendor, raw)
}

fn paid(
    tx: &mut dyn UnitOfWorkTransaction,
    on: (Option<PropertyId>, Option<UnitId>),
    vendor: VendorId,
) -> Result<DocumentLink, AppError> {
    let ils = Currency::new("ILS").unwrap();
    let (expenses, categories, vendors, properties) = tx.expenses();
    let id = record_expense(
        expenses,
        categories,
        vendors,
        &RepositoryUnitLookup(properties),
        ExpenseDetails {
            property_id: on.0,
            unit_id: on.1,
            category: seeded_category_id(SeededCategoryKey::Repair),
            amount: Money::new(30_000, ils, ils).unwrap(),
            paid_on: Date::from_calendar_date(2026, Month::July, 2).unwrap(),
            note: None,
            vendor_id: Some(vendor),
        },
    )?;
    Ok(expense(id.raw()))
}

/// Property 1 holds units 1 and 2, property 2 holds unit 3. Invented Glazing (vendor 1) is paid
/// for expense 1 on unit 1, general expense 3 and expense 5 on unit 3; Invented Roofing (vendor
/// 2, hidden) for expense 2 on property 1 as a whole and expense 4 on unit 2. Document `n` is
/// the receipt of expense `n`; document 6 is a second receipt of expense 1 also filed under
/// property 1, and document 7 is filed under vendor 1 itself.
fn receipts<H: UnitOfWorkHarness>() -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                let address =
                    PropertyAddress::new("Invented Mews", Some("4"), "Springfield", None, "ZZ")?;
                let first = add_property(tx.properties(), address.clone())?;
                let second = add_property(tx.properties(), address)?;
                let units = [
                    add_unit(tx.properties(), first, "Flat 1", UnitSpecs::default())?,
                    add_unit(tx.properties(), first, "Flat 2", UnitSpecs::default())?,
                    add_unit(tx.properties(), second, "Flat 3", UnitSpecs::default())?,
                ];
                let mut named = |name: &str| {
                    let details = VendorDetails {
                        name: name.into(),
                        ..VendorDetails::default()
                    };
                    add_vendor(tx.expenses_and_vendors().1, details)
                };
                let (glazing, roofing) = (named("Invented Glazing")?, named("Invented Roofing")?);
                let expenses = [
                    paid(tx, (Some(first), Some(units[0])), glazing)?,
                    paid(tx, (Some(first), None), roofing)?,
                    paid(tx, (None, None), glazing)?,
                    paid(tx, (Some(first), Some(units[1])), roofing)?,
                    paid(tx, (Some(second), Some(units[2])), glazing)?,
                ];
                set_vendor_hidden(tx.expenses_and_vendors().1, roofing, true)?;
                assert_eq!(expenses.map(|e| e.entity_id), [1, 2, 3, 4, 5]);
                assert_eq!((first.raw(), glazing.raw(), roofing.raw()), (1, 1, 2));
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .expect("seeding properties, vendors and expenses");
    let stored = [
        document_on(1, vec![expense(1)]),
        document_on(2, vec![expense(2)]),
        document_on(3, vec![expense(3)]),
        document_on(4, vec![expense(4)]),
        document_on(5, vec![expense(5)]),
        document_on(6, vec![expense(1), property(1)]),
        document_on(7, vec![vendor(1)]),
    ];
    harness
        .run(
            |tx| {
                for document in &stored {
                    tx.documents().0.save(document)?;
                }
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .expect("filing receipts");
    harness
}

fn browsed<H: UnitOfWorkHarness>(harness: &mut H, ticked: &[DocumentLink]) -> DocumentBrowse {
    let query = DocumentQuery {
        records: ticked.iter().copied().collect(),
        ..DocumentQuery::default()
    };
    harness
        .run(
            |tx| {
                let (documents, properties, leases, _, expenses, _) = tx.document_linking();
                let browse = browse_documents(documents, properties, leases, expenses, query)?;
                Ok((browse, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap()
}

fn listed<H: UnitOfWorkHarness>(harness: &mut H, ticked: &[DocumentLink]) -> BTreeSet<u64> {
    let browse = browsed(harness, ticked);
    browse.documents.iter().map(|d| d.id().raw()).collect()
}

fn of(ids: &[u64]) -> BTreeSet<u64> {
    ids.iter().copied().collect()
}

pub fn inv_d22_property_and_unit_reach_the_receipts_of_expenses_on_them<H: UnitOfWorkHarness>() {
    let mut harness = receipts::<H>();
    assert_eq!(listed(&mut harness, &[property(1)]), of(&[1, 2, 4, 6]));
    assert_eq!(
        listed(&mut harness, &[unit(1)]),
        of(&[1, 6]),
        "not the sibling unit's receipt, nor the one on the whole property"
    );
    assert_eq!(listed(&mut harness, &[unit(2)]), of(&[4]));
    assert_eq!(listed(&mut harness, &[property(2)]), of(&[5]));
}

pub fn inv_d22_a_vendor_reaches_receipts_of_expenses_naming_it_hidden_or_not<
    H: UnitOfWorkHarness,
>() {
    let mut harness = receipts::<H>();
    assert_eq!(listed(&mut harness, &[vendor(1)]), of(&[1, 3, 5, 6, 7]));
    assert_eq!(
        listed(&mut harness, &[vendor(2)]),
        of(&[2, 4]),
        "vendor 2 is hidden"
    );
}

pub fn inv_d22_a_general_expense_receipt_is_reached_only_by_itself_or_its_vendor<
    H: UnitOfWorkHarness,
>() {
    let mut harness = receipts::<H>();
    for ticked in [property(1), property(2), unit(1), unit(2), unit(3)] {
        assert!(!listed(&mut harness, &[ticked]).contains(&3), "{ticked:?}");
    }
    assert_eq!(listed(&mut harness, &[expense(3)]), of(&[3]));
    assert!(listed(&mut harness, &[vendor(1)]).contains(&3));
}

pub fn inv_d22_an_expense_reaches_only_its_own_receipts<H: UnitOfWorkHarness>() {
    let mut harness = receipts::<H>();
    assert_eq!(listed(&mut harness, &[expense(1)]), of(&[1, 6]));
    assert_eq!(listed(&mut harness, &[expense(5)]), of(&[5]));
}

pub fn inv_d22_ticks_narrow_across_property_and_vendor_and_widen_across_vendors<
    H: UnitOfWorkHarness,
>() {
    let mut harness = receipts::<H>();
    assert_eq!(
        listed(&mut harness, &[property(1), vendor(1)]),
        of(&[1, 6]),
        "a receipt on property 1 naming vendor 2, or on property 2 naming vendor 1, is out"
    );
    assert_eq!(
        listed(&mut harness, &[vendor(1), vendor(2)]),
        of(&[1, 2, 3, 4, 5, 6, 7])
    );
}

pub fn inv_d22_every_count_is_what_ticking_that_record_lists<H: UnitOfWorkHarness>() {
    let mut harness = receipts::<H>();
    let counts = browsed(&mut harness, &[]).counts;
    let records = [property(1), property(2), unit(1), unit(2), unit(3)]
        .into_iter()
        .chain((1..=5).map(expense))
        .chain((1..=2).map(vendor));
    for record in records {
        let ticked = listed(&mut harness, &[record]).len();
        assert_eq!(counts.of(record), ticked, "{record:?}");
    }
    assert_eq!(counts.of(property(1)), 4, "document 6 counts once");
    assert_eq!(
        counts.of(vendor(2)),
        2,
        "nothing is filed under vendor 2 itself"
    );
}
