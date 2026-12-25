use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::documents::{
    attach_document_in, browse_documents_in, view_document_in, BrowseFilterInput, Upload,
};
use rentbook_app_lib::commands::expenses::{
    edit_expense_in, list_expenses_in, record_expense_in, ExpenseInput, ExpensesYearDto,
};
use rentbook_app_lib::commands::vendors::{
    add_vendor_in, delete_vendor_in, edit_vendor_in, list_vendors_in, set_vendor_hidden_in,
    vendor_choices_in, vendor_expenses_in, VendorInput, VendorRowDto,
};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::documents::domain::{DocumentLink, EntityKind};
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const PDF: &[u8] = b"%PDF-1.7 invented quote body";

struct Profile {
    _dir: TempDir,
    session: Session,
}

/// Today is 10 May 2026 for every session here.
fn open_profile() -> Profile {
    let dir = TempDir::new().unwrap();
    let session = session_on(dir.path());
    let words = session.begin_setup("ILS", PASSWORD).unwrap().join(" ");
    session.confirm_setup(&words).unwrap();
    Profile { _dir: dir, session }
}

fn session_on(dir: &Path) -> Session {
    Session::new(
        dir.to_path_buf(),
        Argon2Params::insecure_for_tests(),
        Duration::from_secs(60),
    )
    .with_date_clock(FixedClock::new(
        Date::from_calendar_date(2026, Month::May, 10).unwrap(),
    ))
}

fn named(name: &str) -> VendorInput {
    VendorInput {
        name: name.into(),
        ..VendorInput::default()
    }
}

fn add(profile: &Profile, name: &str) -> u64 {
    add_vendor_in(&profile.session, named(name)).unwrap()
}

/// Repair, the first category a new vault seeds.
const REPAIR: u64 = 1;

fn paid_to(vendor: Option<u64>, minor: i64, paid_on: &str) -> ExpenseInput {
    ExpenseInput {
        category_id: REPAIR,
        property_id: None,
        unit_id: None,
        amount_minor: minor,
        paid_on: paid_on.into(),
        note: None,
        vendor_id: vendor,
    }
}

fn record(profile: &Profile, input: ExpenseInput) -> u64 {
    record_expense_in(&profile.session, input).unwrap()
}

fn hide(profile: &Profile, vendor: u64, hidden: bool) {
    set_vendor_hidden_in(&profile.session, vendor, hidden).unwrap();
}

fn vendors(profile: &Profile, show_hidden: bool) -> Vec<VendorRowDto> {
    list_vendors_in(&profile.session, show_hidden).unwrap()
}

fn vendor_row(profile: &Profile, id: u64) -> VendorRowDto {
    vendors(profile, true)
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

fn choices(profile: &Profile, expense: Option<u64>) -> Vec<u64> {
    vendor_choices_in(&profile.session, expense)
        .unwrap()
        .iter()
        .map(|choice| choice.id)
        .collect()
}

/// A domain refusal whose message carries no digit, so no id leaks.
fn assert_redacted_refusal(outcome: Result<impl std::fmt::Debug, CommandError>) {
    let error = outcome.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Domain, "{}", error.message);
    assert!(
        !error.message.chars().any(|c| c.is_ascii_digit()),
        "{}",
        error.message
    );
}

#[test]
fn a_vendor_is_added_with_its_details_and_listed_by_name_ignoring_case() {
    let profile = open_profile();
    let roofing = add(&profile, "invented Roofing");
    let plumbing = add_vendor_in(
        &profile.session,
        VendorInput {
            phone: Some("000-0000000".into()),
            email: Some("acme@example.test".into()),
            address: Some("Invented St 1".into()),
            business_number: Some("000000000".into()),
            note: Some("invented note".into()),
            ..named("Acme Plumbing")
        },
    )
    .unwrap();

    assert_eq!(
        vendors(&profile, false),
        vec![
            VendorRowDto {
                id: plumbing,
                name: "Acme Plumbing".into(),
                phone: Some("000-0000000".into()),
                email: Some("acme@example.test".into()),
                address: Some("Invented St 1".into()),
                business_number: Some("000000000".into()),
                note: Some("invented note".into()),
                hidden: false,
                deletable: true,
            },
            VendorRowDto {
                id: roofing,
                name: "invented Roofing".into(),
                phone: None,
                email: None,
                address: None,
                business_number: None,
                note: None,
                hidden: false,
                deletable: true,
            },
        ]
    );
}

#[test]
fn a_vendor_email_that_does_not_look_right_is_refused_as_an_invalid_email() {
    let profile = open_profile();

    let error = add_vendor_in(
        &profile.session,
        VendorInput {
            email: Some("not an email".into()),
            ..named("Acme Plumbing")
        },
    )
    .unwrap_err();

    assert_eq!(error.kind, ErrorKind::InvalidEmail);
    assert!(vendors(&profile, true).is_empty());
}

#[test]
fn inv_e2_adding_or_renaming_onto_a_taken_name_is_refused_ignoring_case_and_hidden() {
    let profile = open_profile();
    let acme = add(&profile, "Acme Plumbing");
    let roofing = add(&profile, "Invented Roofing");
    hide(&profile, acme, true);

    assert_redacted_refusal(add_vendor_in(&profile.session, named(" acme PLUMBING")));
    assert_redacted_refusal(edit_vendor_in(
        &profile.session,
        roofing,
        named("ACME plumbing"),
    ));
    assert_eq!(vendors(&profile, true).len(), 2);
    assert_eq!(vendor_row(&profile, roofing).name, "Invented Roofing");

    edit_vendor_in(&profile.session, acme, named("ACME Plumbing")).unwrap();
    assert_eq!(vendor_row(&profile, acme).name, "ACME Plumbing");
}

#[test]
fn inv_e3_a_vendor_an_expense_names_is_not_deletable_and_delete_is_refused() {
    let profile = open_profile();
    let named_one = add(&profile, "Acme Plumbing");
    let unused = add(&profile, "Invented Roofing");
    record(&profile, paid_to(Some(named_one), 12_500, "2024-03-10"));

    assert!(!vendor_row(&profile, named_one).deletable);
    assert!(vendor_row(&profile, unused).deletable);
    assert_redacted_refusal(delete_vendor_in(&profile.session, named_one));
    assert_eq!(vendors(&profile, true).len(), 2);

    delete_vendor_in(&profile.session, unused).unwrap();
    let left: Vec<u64> = vendors(&profile, true).iter().map(|row| row.id).collect();
    assert_eq!(left, vec![named_one]);
}

#[test]
fn inv_e3_hiding_keeps_the_yearly_total_and_marks_the_expense_row_hidden() {
    let profile = open_profile();
    let acme = add(&profile, "Acme Plumbing");
    let expense = record(&profile, paid_to(Some(acme), 12_500, "2026-03-10"));
    record(&profile, paid_to(Some(acme), 7_500, "2026-04-01"));
    record(&profile, paid_to(None, 99_000, "2026-04-02"));
    let before = vendor_expenses_in(&profile.session, acme, None).unwrap();

    hide(&profile, acme, true);

    let after = vendor_expenses_in(&profile.session, acme, None).unwrap();
    let ids = |shown: &ExpensesYearDto| shown.expenses.iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(before.total_minor, 20_000);
    assert_eq!(after.total_minor, before.total_minor);
    assert_eq!((after.year, &after.years), (before.year, &before.years));
    assert_eq!(ids(&after), ids(&before));
    let rows = list_expenses_in(&profile.session, None).unwrap().expenses;
    let row = rows.iter().find(|row| row.id == expense).unwrap();
    assert_eq!(row.vendor_id, Some(acme));
    assert_eq!(row.vendor_name.as_deref(), Some("Acme Plumbing"));
    assert_eq!(row.vendor_hidden, Some(true));
    assert!(vendors(&profile, false).is_empty());
    assert!(vendor_row(&profile, acme).hidden);
}

#[test]
fn inv_e4_a_hidden_vendor_cannot_be_chosen_but_an_expense_may_keep_or_clear_it() {
    let profile = open_profile();
    let acme = add(&profile, "Acme Plumbing");
    let roofing = add(&profile, "Invented Roofing");
    let kept = record(&profile, paid_to(Some(acme), 12_500, "2026-03-10"));
    let other = record(&profile, paid_to(Some(roofing), 4_000, "2026-03-11"));
    hide(&profile, acme, true);

    assert_redacted_refusal(record_expense_in(
        &profile.session,
        paid_to(Some(acme), 1_000, "2026-03-12"),
    ));
    assert_redacted_refusal(edit_expense_in(
        &profile.session,
        other,
        paid_to(Some(acme), 4_000, "2026-03-11"),
    ));
    assert_eq!(
        list_expenses_in(&profile.session, None)
            .unwrap()
            .expenses
            .len(),
        2
    );

    edit_expense_in(
        &profile.session,
        kept,
        paid_to(Some(acme), 13_000, "2026-03-10"),
    )
    .unwrap();
    assert_eq!(
        vendor_expenses_in(&profile.session, acme, None)
            .unwrap()
            .total_minor,
        13_000
    );

    edit_expense_in(&profile.session, kept, paid_to(None, 13_000, "2026-03-10")).unwrap();
    assert_eq!(
        vendor_expenses_in(&profile.session, acme, None)
            .unwrap()
            .total_minor,
        0
    );
}

#[test]
fn inv_e4_vendor_choices_hold_a_hidden_vendor_only_for_the_expense_naming_it() {
    let profile = open_profile();
    let roofing = add(&profile, "Invented Roofing");
    let acme = add(&profile, "acme Plumbing");
    let naming = record(&profile, paid_to(Some(acme), 12_500, "2026-03-10"));
    let other = record(&profile, paid_to(Some(roofing), 4_000, "2026-03-11"));

    assert_eq!(choices(&profile, None), vec![acme, roofing]);

    hide(&profile, acme, true);
    assert_eq!(choices(&profile, None), vec![roofing]);
    assert_eq!(choices(&profile, Some(other)), vec![roofing]);
    assert_eq!(choices(&profile, Some(naming)), vec![acme, roofing]);
    let shown = vendor_choices_in(&profile.session, Some(naming)).unwrap();
    assert!(shown[0].hidden);
    assert_eq!(shown[0].name, "acme Plumbing");

    hide(&profile, acme, false);
    assert_eq!(choices(&profile, None), vec![acme, roofing]);
}

#[test]
fn a_vendor_s_years_come_from_the_clock_and_its_own_expenses() {
    let profile = open_profile();
    let acme = add(&profile, "Acme Plumbing");
    let roofing = add(&profile, "Invented Roofing");

    let empty = vendor_expenses_in(&profile.session, acme, None).unwrap();
    assert_eq!((empty.year, empty.years.clone()), (2026, vec![2026]));
    assert!(empty.expenses.is_empty());
    assert_eq!((empty.total_minor, empty.currency.as_str()), (0, "ILS"));

    let old = record(&profile, paid_to(Some(acme), 30_000, "2024-11-02"));
    record(&profile, paid_to(Some(roofing), 5_000, "2025-01-15"));

    let shown = vendor_expenses_in(&profile.session, acme, None).unwrap();
    assert_eq!((shown.year, shown.years.clone()), (2026, vec![2026, 2024]));
    assert!(shown.expenses.is_empty());
    let chosen = vendor_expenses_in(&profile.session, acme, Some(2024)).unwrap();
    assert_eq!(chosen.year, 2024);
    let ids: Vec<u64> = chosen.expenses.iter().map(|row| row.id).collect();
    assert_eq!(ids, vec![old]);
    assert_eq!(chosen.total_minor, 30_000);
    assert_eq!(
        chosen.expenses[0].vendor_name.as_deref(),
        Some("Acme Plumbing")
    );
}

#[test]
fn deleting_a_vendor_leaves_its_document_stored_and_unlinked() {
    let profile = open_profile();
    let gone = add(&profile, "Acme Plumbing");
    let quote = attach_document_in(
        &profile.session,
        Upload {
            link: Some(DocumentLink {
                kind: EntityKind::Vendor,
                entity_id: gone,
            }),
            file_name: "invented quote.pdf".into(),
            mime: "application/pdf".into(),
            bytes: PDF.to_vec(),
        },
    )
    .unwrap()
    .document_id;

    delete_vendor_in(&profile.session, gone).unwrap();

    assert!(vendors(&profile, true).is_empty());
    let unlinked = browse_documents_in(
        &profile.session,
        BrowseFilterInput {
            search: None,
            linked_state: "unlinked".into(),
            records: Vec::new(),
            file_types: Vec::new(),
        },
    )
    .unwrap();
    let listed: Vec<u64> = unlinked.documents.iter().map(|d| d.id).collect();
    assert_eq!(listed, vec![quote]);
    assert!(unlinked.documents[0].links.is_empty());
    assert_eq!(view_document_in(&profile.session, quote).unwrap(), PDF);
}

#[test]
fn a_vendor_or_expense_not_on_record_is_refused_without_naming_it() {
    let profile = open_profile();
    let kept = add(&profile, "Acme Plumbing");
    let missing = 4_242;

    assert_redacted_refusal(edit_vendor_in(&profile.session, missing, named("Other")));
    assert_redacted_refusal(set_vendor_hidden_in(&profile.session, missing, true));
    assert_redacted_refusal(delete_vendor_in(&profile.session, missing));
    assert_redacted_refusal(vendor_expenses_in(&profile.session, missing, None));
    assert_redacted_refusal(vendor_choices_in(&profile.session, Some(missing)));
    assert_redacted_refusal(record_expense_in(
        &profile.session,
        paid_to(Some(missing), 1_000, "2026-01-01"),
    ));
    let left: Vec<u64> = vendors(&profile, true).iter().map(|row| row.id).collect();
    assert_eq!(left, vec![kept]);
}
