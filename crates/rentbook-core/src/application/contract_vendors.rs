//! Vendor cases of the unit-of-work contract, listed in
//! [`unit_of_work_contract!`](crate::unit_of_work_contract).

use time::{Date, Month};

use crate::documents::application::{link_document, RepositoryLinkedEntities};
use crate::documents::domain::{Document, DocumentLink, EntityKind};
use crate::expenses::application::{
    add_vendor, edit_expense, edit_vendor, record_expense, set_vendor_hidden,
    vendor_expenses_for_year, ExpenseYear,
};
use crate::expenses::domain::{
    seeded_category_id, Expense, ExpenseDetails, ExpensesError, SeededCategoryKey, Vendor,
    VendorDetails,
};
use crate::properties::application::RepositoryUnitLookup;
use crate::shared::{Currency, DocumentId, ExpenseId, Money, VendorId};

use super::contract::{committed_document, document_on, UnitOfWorkHarness};
use super::{delete_vendor, AppError, UnitOfWorkTransaction};

fn named(name: &str) -> VendorDetails {
    VendorDetails {
        name: name.into(),
        ..VendorDetails::default()
    }
}

fn add(tx: &mut dyn UnitOfWorkTransaction, name: &str) -> Result<VendorId, AppError> {
    add_vendor(tx.expenses_and_vendors().1, named(name))
}

fn listed(tx: &mut dyn UnitOfWorkTransaction) -> Result<Vec<Vendor>, AppError> {
    Ok(tx.expenses_and_vendors().1.list()?)
}

fn committed_vendors<H: UnitOfWorkHarness>(harness: &mut H) -> Vec<Vendor> {
    harness
        .run(|tx| Ok((listed(tx)?, Vec::<()>::new())), &[])
        .unwrap()
}

fn ids(vendors: &[Vendor]) -> Vec<u64> {
    vendors.iter().map(|vendor| vendor.id().raw()).collect()
}

fn seeded_with_vendors<H: UnitOfWorkHarness>(names: &[&str]) -> H {
    let mut harness = H::empty();
    harness
        .run(
            |tx| {
                for name in names {
                    add(tx, name)?;
                }
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .expect("seeding vendors");
    harness
}

pub fn a_hidden_vendor_with_every_field_is_read_back_and_committed<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();
    let details = VendorDetails {
        name: "Invented Plumbing".into(),
        phone: Some("000-0000000".into()),
        email: Some("pat@example.test".into()),
        address: Some("1 Invented St".into()),
        business_number: Some("000000000".into()),
        note: Some("invented boiler service".into()),
    };

    let inside = harness
        .run(
            |tx| {
                let vendors = tx.expenses_and_vendors().1;
                let id = add_vendor(vendors, details.clone())?;
                set_vendor_hidden(vendors, id, true)?;
                Ok((vendors.get(id)?, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap()
        .expect("the vendor saved in the run");

    assert!(inside.is_hidden());
    assert_eq!(inside.clone().into_parts().details, details);
    assert_eq!(committed_vendors(&mut harness), [inside]);
}

pub fn failing_run_leaves_vendors_unchanged<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing", "Invented Roofing"]);
    let before = committed_vendors(&mut harness);

    let outcome = harness.run(
        |tx| {
            add(tx, "Invented Glazing")?;
            let vendors = tx.expenses_and_vendors().1;
            edit_vendor(vendors, VendorId::from_raw(1), named("Renamed Plumbing"))?;
            set_vendor_hidden(vendors, VendorId::from_raw(1), true)?;
            vendors.remove(VendorId::from_raw(2))?;
            Err::<((), Vec<()>), _>(AppError::Storage("disk unplugged".into()))
        },
        &[],
    );

    assert!(matches!(outcome, Err(AppError::Storage(_))));
    assert_eq!(committed_vendors(&mut harness), before);
}

pub fn vendor_next_id_counts_removals_staged_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing", "Invented Roofing"]);

    let (after_committed_removal, after_staged_removal) = harness
        .run(
            |tx| {
                tx.expenses_and_vendors().1.remove(VendorId::from_raw(2))?;
                let after_committed_removal = add(tx, "Invented Glazing")?;
                tx.expenses_and_vendors()
                    .1
                    .remove(after_committed_removal)?;
                let after_staged_removal = add(tx, "Invented Painting")?;
                Ok((
                    (after_committed_removal.raw(), after_staged_removal.raw()),
                    Vec::<()>::new(),
                ))
            },
            &[],
        )
        .unwrap();

    assert_eq!((after_committed_removal, after_staged_removal), (3, 4));
    assert_eq!(ids(&committed_vendors(&mut harness)), vec![1, 4]);
}

pub fn inv_e2_a_duplicate_vendor_name_is_refused_and_saves_nothing<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["ÖLTANK Service"]);
    let before = committed_vendors(&mut harness);

    let (refusals, listed_after) = harness
        .run(
            |tx| {
                let staged = add(tx, "Invented Roofing")?;
                let refusals = [
                    add(tx, "  öltank service "),
                    add(tx, "INVENTED roofing"),
                    edit_vendor(tx.expenses_and_vendors().1, staged, named("Öltank Service"))
                        .map(|()| staged),
                ];
                tx.expenses_and_vendors().1.remove(staged)?;
                Ok(((refusals, ids(&listed(tx)?)), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let duplicate = Err(AppError::Expenses(ExpensesError::DuplicateVendorName));
    assert_eq!(refusals, [duplicate.clone(), duplicate.clone(), duplicate]);
    assert_eq!(listed_after, vec![1]);
    assert_eq!(committed_vendors(&mut harness), before);
}

fn vendor_link(vendor: VendorId) -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Vendor,
        entity_id: vendor.raw(),
    }
}

fn link_to_vendor(
    tx: &mut dyn UnitOfWorkTransaction,
    document: DocumentId,
    vendor: VendorId,
) -> Result<Document, AppError> {
    let (documents, properties, leases, tenants, expenses, vendors) = tx.document_linking();
    let linked = RepositoryLinkedEntities {
        properties,
        leases,
        tenants,
        expenses,
        vendors,
    };
    link_document(documents, &linked, document, vendor_link(vendor))
}

pub fn inv_d2_a_document_cannot_link_to_a_vendor_never_added<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing"]);
    let invoice = DocumentId::from_raw(1);
    harness
        .run(
            |tx| {
                tx.documents().0.save(&document_on(1, vec![]))?;
                Ok(((), Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    let never_added = VendorId::from_raw(2);
    let refused = harness.run(
        |tx| {
            link_to_vendor(tx, invoice, never_added)?;
            Ok(((), Vec::<()>::new()))
        },
        &[],
    );

    assert_eq!(
        refused,
        Err(AppError::UnknownLinkedEntity(vendor_link(never_added)))
    );
    assert_eq!(
        committed_document(&mut harness, invoice),
        (Some(document_on(1, vec![])), vec![invoice])
    );
}

pub fn a_document_links_to_a_vendor_added_earlier_in_the_same_run<H: UnitOfWorkHarness>() {
    let mut harness = H::empty();
    let invoice = DocumentId::from_raw(1);

    let vendor = harness
        .run(
            |tx| {
                let vendor = add(tx, "Invented Plumbing")?;
                tx.documents().0.save(&document_on(1, vec![]))?;
                link_to_vendor(tx, invoice, vendor)?;
                Ok((vendor, Vec::<()>::new()))
            },
            &[],
        )
        .unwrap();

    assert_eq!(
        committed_document(&mut harness, invoice),
        (Some(document_on(1, vec![vendor_link(vendor)])), vec![])
    );
}

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn paid_to(vendor: Option<VendorId>, minor: i64) -> ExpenseDetails {
    ExpenseDetails {
        property_id: None,
        unit_id: None,
        category: seeded_category_id(SeededCategoryKey::Repair),
        amount: Money::new(minor, ils(), ils()).unwrap(),
        paid_on: Date::from_calendar_date(2026, Month::March, 10).unwrap(),
        note: Some("invented boiler repair".into()),
        vendor_id: vendor,
    }
}

fn record(
    tx: &mut dyn UnitOfWorkTransaction,
    details: ExpenseDetails,
) -> Result<ExpenseId, AppError> {
    let (expenses, categories, vendors, properties) = tx.expenses();
    record_expense(
        expenses,
        categories,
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
    let (expenses, categories, vendors, properties) = tx.expenses();
    edit_expense(
        expenses,
        categories,
        vendors,
        &RepositoryUnitLookup(properties),
        id,
        details,
    )
}

fn hide(tx: &mut dyn UnitOfWorkTransaction, id: VendorId, hidden: bool) -> Result<(), AppError> {
    set_vendor_hidden(tx.expenses_and_vendors().1, id, hidden)
}

fn in_one_run<H: UnitOfWorkHarness, T>(
    harness: &mut H,
    command: impl FnOnce(&mut dyn UnitOfWorkTransaction) -> Result<T, AppError>,
) -> Result<T, AppError> {
    harness.run(|tx| Ok((command(tx)?, Vec::<()>::new())), &[])
}

fn committed_expenses<H: UnitOfWorkHarness>(harness: &mut H) -> Vec<Expense> {
    in_one_run(harness, |tx| Ok(tx.expenses().0.list()?)).unwrap()
}

/// Vendor 1 visible, vendor 2 hidden.
fn plumbing_and_hidden_roofing<H: UnitOfWorkHarness>() -> (H, VendorId, VendorId) {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing", "Invented Roofing"]);
    let (plumbing, roofing) = (VendorId::from_raw(1), VendorId::from_raw(2));
    in_one_run(&mut harness, |tx| hide(tx, roofing, true)).unwrap();
    (harness, plumbing, roofing)
}

pub fn inv_e4_a_hidden_vendor_cannot_be_picked_until_it_is_unhidden<H: UnitOfWorkHarness>() {
    let (mut harness, _, roofing) = plumbing_and_hidden_roofing::<H>();

    let refusals = in_one_run(&mut harness, |tx| {
        Ok([
            record(tx, paid_to(Some(roofing), 5_000)),
            record(tx, paid_to(Some(VendorId::from_raw(404)), 5_000)),
        ])
    })
    .unwrap();

    assert_eq!(
        refusals,
        [
            Err(AppError::Expenses(ExpensesError::VendorHidden)),
            Err(AppError::Expenses(ExpensesError::UnknownVendor)),
        ]
    );
    assert!(committed_expenses(&mut harness).is_empty());

    let recorded = in_one_run(&mut harness, |tx| {
        hide(tx, roofing, false)?;
        record(tx, paid_to(Some(roofing), 5_000))
    })
    .unwrap();
    let committed = committed_expenses(&mut harness);
    assert_eq!(committed.len(), 1);
    assert_eq!(
        (committed[0].id(), committed[0].vendor_id()),
        (recorded, Some(roofing))
    );
}

pub fn inv_e4_an_edit_keeps_a_hidden_vendor_already_named_but_cannot_switch_to_one<
    H: UnitOfWorkHarness,
>() {
    let (mut harness, plumbing, roofing) = plumbing_and_hidden_roofing::<H>();
    let (on_plumbing, on_roofing) = in_one_run(&mut harness, |tx| {
        hide(tx, roofing, false)?;
        let on_roofing = record(tx, paid_to(Some(roofing), 5_000))?;
        hide(tx, roofing, true)?;
        Ok((record(tx, paid_to(Some(plumbing), 7_000))?, on_roofing))
    })
    .unwrap();

    in_one_run(&mut harness, |tx| {
        edit(tx, on_roofing, paid_to(Some(roofing), 6_000))
    })
    .unwrap();
    let switched = in_one_run(&mut harness, |tx| {
        edit(tx, on_plumbing, paid_to(Some(roofing), 7_000))
    });
    assert_eq!(
        switched,
        Err(AppError::Expenses(ExpensesError::VendorHidden))
    );

    let committed = committed_expenses(&mut harness);
    let vendors_and_amounts: Vec<_> = committed
        .iter()
        .map(|expense| (expense.vendor_id(), expense.amount().minor()))
        .collect();
    assert_eq!(
        vendors_and_amounts,
        [(Some(roofing), 6_000), (Some(plumbing), 7_000)]
    );

    in_one_run(&mut harness, |tx| {
        edit(tx, on_roofing, paid_to(None, 6_000))
    })
    .unwrap();
    assert_eq!(committed_expenses(&mut harness)[0].vendor_id(), None);
}

fn deleted<H: UnitOfWorkHarness>(harness: &mut H, id: VendorId) -> Result<(), AppError> {
    in_one_run(harness, |tx| delete_vendor(tx, id))
}

pub fn inv_e3_a_vendor_an_expense_names_cannot_be_deleted<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing"]);
    let plumbing = VendorId::from_raw(1);
    in_one_run(&mut harness, |tx| {
        record(tx, paid_to(Some(plumbing), 5_000))
    })
    .unwrap();
    let (vendors_before, expenses_before) = (
        committed_vendors(&mut harness),
        committed_expenses(&mut harness),
    );

    assert_eq!(
        deleted(&mut harness, plumbing),
        Err(AppError::Expenses(ExpensesError::VendorInUse))
    );
    let named_in_the_same_run = in_one_run(&mut harness, |tx| {
        let vendor = add(tx, "Invented Roofing")?;
        record(tx, paid_to(Some(vendor), 1_000))?;
        delete_vendor(tx, vendor)
    });
    assert_eq!(
        named_in_the_same_run,
        Err(AppError::Expenses(ExpensesError::VendorInUse))
    );

    assert_eq!(committed_vendors(&mut harness), vendors_before);
    assert_eq!(committed_expenses(&mut harness), expenses_before);
}

fn plumbing_year(tx: &mut dyn UnitOfWorkTransaction) -> Result<ExpenseYear, AppError> {
    let today = Date::from_calendar_date(2026, Month::June, 1).unwrap();
    let expenses = tx.expenses().0.list()?;
    vendor_expenses_for_year(expenses, VendorId::from_raw(1), None, today, ils())
}

pub fn inv_e3_hiding_a_named_vendor_keeps_its_expenses_and_yearly_total<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing"]);
    let plumbing = VendorId::from_raw(1);
    in_one_run(&mut harness, |tx| {
        record(tx, paid_to(Some(plumbing), 5_000))?;
        record(tx, paid_to(Some(plumbing), 2_500))?;
        record(tx, paid_to(None, 9_000))
    })
    .unwrap();
    let expenses_before = committed_expenses(&mut harness);
    let year_before = in_one_run(&mut harness, plumbing_year).unwrap();

    in_one_run(&mut harness, |tx| hide(tx, plumbing, true)).unwrap();

    assert_eq!(committed_expenses(&mut harness), expenses_before);
    let year_after = in_one_run(&mut harness, plumbing_year).unwrap();
    assert_eq!(year_after, year_before);
    assert_eq!(year_after.total.minor(), 7_500);
    assert!(committed_vendors(&mut harness)[0].is_hidden());
}

pub fn inv_e3_deleting_an_unused_vendor_keeps_its_documents_stored_and_unlinked<
    H: UnitOfWorkHarness,
>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing", "Invented Roofing"]);
    let (plumbing, roofing) = (VendorId::from_raw(1), VendorId::from_raw(2));
    let (invoice, shared, other) = (
        DocumentId::from_raw(1),
        DocumentId::from_raw(2),
        DocumentId::from_raw(3),
    );
    in_one_run(&mut harness, |tx| {
        let documents = tx.documents().0;
        documents.save(&document_on(1, vec![vendor_link(plumbing)]))?;
        documents.save(&document_on(
            2,
            vec![vendor_link(plumbing), vendor_link(roofing)],
        ))?;
        documents.save(&document_on(3, vec![vendor_link(roofing)]))?;
        Ok(())
    })
    .unwrap();

    deleted(&mut harness, plumbing).unwrap();

    assert_eq!(ids(&committed_vendors(&mut harness)), vec![2]);
    assert_eq!(
        committed_document(&mut harness, invoice),
        (Some(document_on(1, vec![])), vec![invoice])
    );
    assert_eq!(
        committed_document(&mut harness, shared).0,
        Some(document_on(2, vec![vendor_link(roofing)]))
    );
    assert_eq!(
        committed_document(&mut harness, other).0,
        Some(document_on(3, vec![vendor_link(roofing)]))
    );
}

pub fn deleting_a_vendor_not_on_record_changes_nothing<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing"]);
    let before = committed_vendors(&mut harness);

    let missing = VendorId::from_raw(9);
    assert_eq!(
        deleted(&mut harness, missing),
        Err(AppError::VendorNotFound(missing))
    );
    assert_eq!(committed_vendors(&mut harness), before);
}

pub fn inv_e3_a_vendor_reusing_a_deleted_id_inherits_no_documents<H: UnitOfWorkHarness>() {
    let mut harness = seeded_with_vendors::<H>(&["Invented Plumbing", "Invented Roofing"]);
    let newest = VendorId::from_raw(2);
    in_one_run(&mut harness, |tx| {
        tx.documents()
            .0
            .save(&document_on(1, vec![vendor_link(newest)]))?;
        Ok(())
    })
    .unwrap();
    deleted(&mut harness, newest).unwrap();

    let (reused, filed_under_it) = in_one_run(&mut harness, |tx| {
        let reused = add(tx, "Invented Glazing")?;
        let filed = tx
            .documents()
            .0
            .list_for(EntityKind::Vendor, reused.raw())?;
        Ok((reused, filed))
    })
    .unwrap();

    assert_eq!(reused, newest);
    assert!(filed_under_it.is_empty());
}
