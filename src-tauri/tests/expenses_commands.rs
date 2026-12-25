use std::path::Path;
use std::time::Duration;

use rentbook_app_lib::commands::documents::{
    attach_document_in, browse_documents_in, view_document_in, BrowseFilterInput, Upload,
};
use rentbook_app_lib::commands::expenses::{
    add_expense_category_in, delete_expense_category_in, delete_expense_in, edit_expense_in,
    list_expense_categories_in, list_expenses_in, record_expense_in, rename_expense_category_in,
    ExpenseCategoryRowDto, ExpenseInput, ExpenseRowDto, ExpensesYearDto,
};
use rentbook_app_lib::commands::properties::{
    add_property_in, add_unit_in, AddressInput, UnitSpecsInput,
};
use rentbook_app_lib::error::{CommandError, ErrorKind};
use rentbook_app_lib::session::Session;
use rentbook_core::documents::domain::{DocumentLink, EntityKind};
use rentbook_core::expenses::domain::SeededCategoryKey;
use rentbook_core::shared::FixedClock;
use rentbook_vault::Argon2Params;
use tempfile::TempDir;
use time::{Date, Month};

const PASSWORD: &str = "invented-correct-horse";
const PDF: &[u8] = b"%PDF-1.7 invented receipt body";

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

/// The id a new vault gives a built-in category; the seeded-list test pins these ids.
fn seeded(name: &str) -> u64 {
    let index = SeededCategoryKey::ALL
        .iter()
        .position(|key| key.seeded_name() == name)
        .unwrap();
    index as u64 + 1
}

fn general(category: &str, minor: i64, paid_on: &str) -> ExpenseInput {
    general_in(seeded(category), minor, paid_on)
}

fn general_in(category_id: u64, minor: i64, paid_on: &str) -> ExpenseInput {
    ExpenseInput {
        category_id,
        property_id: None,
        unit_id: None,
        amount_minor: minor,
        paid_on: paid_on.into(),
        note: None,
        vendor_id: None,
    }
}

fn on(property: u64, unit: Option<u64>, minor: i64, paid_on: &str) -> ExpenseInput {
    ExpenseInput {
        property_id: Some(property),
        unit_id: unit,
        ..general("Repair", minor, paid_on)
    }
}

fn record(profile: &Profile, input: ExpenseInput) -> u64 {
    record_expense_in(&profile.session, input).unwrap()
}

fn listed(profile: &Profile, year: Option<i32>) -> ExpensesYearDto {
    list_expenses_in(&profile.session, year).unwrap()
}

fn listed_rows(profile: &Profile) -> Vec<ExpenseRowDto> {
    listed(profile, Some(2026)).expenses
}

fn ids(shown: &ExpensesYearDto) -> Vec<u64> {
    shown.expenses.iter().map(|row| row.id).collect()
}

/// A property on Herzl St with flat A, and a second property with flat B.
fn two_properties(profile: &Profile) -> (u64, u64, u64, u64) {
    let add = |street: &str, label: &str| {
        let property = add_property_in(
            &profile.session,
            AddressInput {
                street: street.into(),
                house_number: Some("1".into()),
                city: "Haifa".into(),
                postal_code: None,
                country: "IL".into(),
            },
        )
        .unwrap();
        let unit =
            add_unit_in(&profile.session, property, label, UnitSpecsInput::default()).unwrap();
        (property, unit)
    };
    let (north, flat_a) = add("Herzl St", "Flat A");
    let (south, flat_b) = add("Hanassi Ave", "Flat B");
    (north, flat_a, south, flat_b)
}

fn kind(outcome: Result<impl std::fmt::Debug, CommandError>) -> ErrorKind {
    outcome.unwrap_err().kind
}

fn stored_count(profile: &Profile) -> usize {
    listed(profile, None).expenses.len()
}

#[test]
fn without_a_year_the_clock_s_year_is_shown_and_listed_even_with_no_expenses() {
    let profile = open_profile();

    let shown = listed(&profile, None);

    assert_eq!(shown.year, 2026);
    assert_eq!(shown.years, vec![2026]);
    assert!(shown.expenses.is_empty());
    assert_eq!(shown.total_minor, 0);
    assert_eq!(shown.currency, "ILS");
}

#[test]
fn a_year_lists_only_its_expenses_newest_paid_first_with_their_total() {
    let profile = open_profile();
    let january = record(&profile, general("Bank fees", 1_500, "2026-01-20"));
    let last_year = record(&profile, general("Insurance", 90_000, "2025-11-02"));
    let april = record(&profile, general("Accountant", 30_000, "2026-04-03"));

    let this_year = listed(&profile, None);
    assert_eq!(this_year.years, vec![2026, 2025]);
    assert_eq!(ids(&this_year), vec![april, january]);
    assert_eq!(this_year.total_minor, 31_500);

    let earlier = listed(&profile, Some(2025));
    assert_eq!(earlier.year, 2025);
    assert_eq!(ids(&earlier), vec![last_year]);
    assert_eq!(earlier.total_minor, 90_000);
    assert_eq!(listed(&profile, Some(2019)).total_minor, 0);
}

#[test]
fn rows_carry_labels_built_in_rust_and_none_for_a_general_expense() {
    let profile = open_profile();
    let (north, flat_a, _, _) = two_properties(&profile);
    let mut fees = general("Building fees", 4_200, "2026-02-01");
    fees.note = Some("  invented quarterly fee  ".into());
    let general_id = record(&profile, fees);
    let flat_id = record(&profile, on(north, Some(flat_a), 12_500, "2026-03-10"));
    let building_id = record(&profile, on(north, None, 8_000, "2026-03-01"));

    let rows = listed(&profile, None).expenses;
    let row = |id: u64| rows.iter().find(|row| row.id == id).unwrap();

    assert_eq!(
        row(general_id),
        &ExpenseRowDto {
            id: general_id,
            category_id: seeded("Building fees"),
            category: "Building fees".into(),
            property_id: None,
            unit_id: None,
            property_label: None,
            unit_label: None,
            amount_minor: 4_200,
            paid_on: "2026-02-01".into(),
            note: Some("invented quarterly fee".into()),
            vendor_id: None,
            vendor_name: None,
            vendor_hidden: None,
        }
    );
    let flat = row(flat_id);
    assert!(flat.property_label.as_deref().unwrap().contains("Herzl St"));
    assert_eq!(flat.unit_label.as_deref(), Some("Flat A"));
    assert_eq!(
        (flat.property_id, flat.unit_id),
        (Some(north), Some(flat_a))
    );
    let building = row(building_id);
    assert_eq!(building.property_label, flat.property_label);
    assert_eq!(building.unit_label, None);
}

#[test]
fn an_edit_replaces_the_expense_and_can_make_it_general() {
    let profile = open_profile();
    let (north, flat_a, _, _) = two_properties(&profile);
    let id = record(&profile, on(north, Some(flat_a), 12_500, "2026-03-10"));

    edit_expense_in(
        &profile.session,
        id,
        general("Mortgage interest", 60_000, "2026-03-11"),
    )
    .unwrap();

    let row = &listed(&profile, None).expenses[0];
    assert_eq!(
        (row.id, row.category_id, row.category.as_str()),
        (id, seeded("Mortgage interest"), "Mortgage interest")
    );
    assert_eq!(
        (row.property_id, row.property_label.as_deref()),
        (None, None)
    );
    assert_eq!(
        (row.amount_minor, row.paid_on.as_str()),
        (60_000, "2026-03-11")
    );
}

#[test]
fn a_new_vault_lists_the_nine_built_in_categories_in_seeded_order() {
    let profile = open_profile();

    let listed = list_expense_categories_in(&profile.session).unwrap();

    let expected: Vec<ExpenseCategoryRowDto> = (1..)
        .zip(SeededCategoryKey::ALL)
        .map(|(id, key)| ExpenseCategoryRowDto {
            id,
            name: key.seeded_name().into(),
            built_in: true,
            in_use: false,
        })
        .collect();
    assert_eq!(listed, expected);
    assert_eq!(
        listed
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        [
            "Repair",
            "Insurance",
            "Property tax",
            "Building fees",
            "Agent fees",
            "Accountant",
            "Bank fees",
            "Mortgage interest",
            "Other",
        ]
    );
}

#[test]
fn a_category_row_is_sent_with_the_keys_id_name_built_in_and_in_use_only() {
    let row = ExpenseCategoryRowDto {
        id: 4,
        name: "Building fees".into(),
        built_in: true,
        in_use: false,
    };

    assert_eq!(
        serde_json::to_value(&row).unwrap(),
        serde_json::json!({ "id": 4, "name": "Building fees", "builtIn": true, "inUse": false })
    );
}

fn category_names(profile: &Profile) -> Vec<String> {
    list_expense_categories_in(&profile.session)
        .unwrap()
        .into_iter()
        .map(|row| row.name)
        .collect()
}

fn refused_without_an_id(outcome: Result<impl std::fmt::Debug, CommandError>) -> ErrorKind {
    let error = outcome.unwrap_err();
    assert!(
        !error.message.chars().any(|c| c.is_ascii_digit()),
        "{}",
        error.message
    );
    error.kind
}

#[test]
fn an_added_category_is_listed_renamed_and_shown_on_the_expenses_in_it() {
    let profile = open_profile();

    let gardening = add_expense_category_in(&profile.session, "  Gardening ").unwrap();
    let listed = list_expense_categories_in(&profile.session).unwrap();
    assert_eq!(listed.len(), 10);
    assert_eq!(
        listed.last(),
        Some(&ExpenseCategoryRowDto {
            id: gardening,
            name: "Gardening".into(),
            built_in: false,
            in_use: false,
        })
    );
    let expense = record(&profile, general_in(gardening, 3_000, "2026-04-01"));

    rename_expense_category_in(&profile.session, gardening, "Garden upkeep").unwrap();

    let renamed = list_expense_categories_in(&profile.session).unwrap();
    assert_eq!(renamed.last().unwrap().name, "Garden upkeep");
    assert!(!renamed.last().unwrap().built_in);
    let rows = listed_rows(&profile);
    let row = rows.iter().find(|row| row.id == expense).unwrap();
    assert_eq!(
        (row.category_id, row.category.as_str()),
        (gardening, "Garden upkeep")
    );
}

#[test]
fn a_renamed_built_in_category_stays_built_in_and_its_expenses_show_the_new_name() {
    let profile = open_profile();
    let expense = record(&profile, general("Mortgage interest", 90_000, "2026-01-31"));

    rename_expense_category_in(
        &profile.session,
        seeded("Mortgage interest"),
        "Loan interest",
    )
    .unwrap();

    let listed = list_expense_categories_in(&profile.session).unwrap();
    let row = listed
        .iter()
        .find(|row| row.id == seeded("Mortgage interest"))
        .unwrap();
    assert_eq!((row.name.as_str(), row.built_in), ("Loan interest", true));
    let rows = listed_rows(&profile);
    assert_eq!(
        rows.iter().find(|row| row.id == expense).unwrap().category,
        "Loan interest"
    );
}

#[test]
fn inv_e6_a_duplicate_category_name_is_refused_as_domain_without_naming_an_id() {
    let profile = open_profile();
    let gardening = add_expense_category_in(&profile.session, "Gardening").unwrap();

    assert_eq!(
        refused_without_an_id(add_expense_category_in(&profile.session, "  repair ")),
        ErrorKind::Domain
    );
    assert_eq!(
        refused_without_an_id(rename_expense_category_in(
            &profile.session,
            gardening,
            "MORTGAGE INTEREST"
        )),
        ErrorKind::Domain
    );
    rename_expense_category_in(&profile.session, gardening, "GARDENING").unwrap();
    assert_eq!(category_names(&profile).len(), 10);
    assert_eq!(category_names(&profile).last().unwrap(), "GARDENING");
}

#[test]
fn an_empty_or_too_long_category_name_is_refused_as_validation_without_naming_an_id() {
    let profile = open_profile();

    assert_eq!(
        refused_without_an_id(add_expense_category_in(&profile.session, "   ")),
        ErrorKind::Validation
    );
    assert_eq!(
        refused_without_an_id(add_expense_category_in(&profile.session, &"a".repeat(256))),
        ErrorKind::Validation
    );
    assert_eq!(
        refused_without_an_id(rename_expense_category_in(
            &profile.session,
            seeded("Other"),
            ""
        )),
        ErrorKind::Validation
    );
    add_expense_category_in(&profile.session, &"a".repeat(255)).unwrap();
    assert_eq!(category_names(&profile).len(), 10);
}

#[test]
fn renaming_a_category_not_on_record_is_refused_without_naming_it() {
    let profile = open_profile();

    assert_eq!(
        refused_without_an_id(rename_expense_category_in(
            &profile.session,
            731,
            "Gardening"
        )),
        ErrorKind::Validation
    );
    assert_eq!(category_names(&profile).len(), 9);
}

fn names_in_use(profile: &Profile) -> Vec<String> {
    list_expense_categories_in(&profile.session)
        .unwrap()
        .into_iter()
        .filter(|row| row.in_use)
        .map(|row| row.name)
        .collect()
}

#[test]
fn an_unused_added_category_is_deleted_and_no_longer_listed() {
    let profile = open_profile();
    let gardening = add_expense_category_in(&profile.session, "Gardening").unwrap();
    record(&profile, general("Repair", 4_000, "2026-04-01"));

    delete_expense_category_in(&profile.session, gardening).unwrap();

    let listed = list_expense_categories_in(&profile.session).unwrap();
    assert_eq!(listed.len(), 9);
    assert!(listed.iter().all(|row| row.id != gardening));
}

#[test]
fn inv_e5_a_built_in_category_is_refused_as_domain_even_unused_or_renamed() {
    let profile = open_profile();
    rename_expense_category_in(&profile.session, seeded("Accountant"), "Bookkeeper").unwrap();
    let before = list_expense_categories_in(&profile.session).unwrap();

    for name in ["Insurance", "Accountant", "Other"] {
        assert_eq!(
            refused_without_an_id(delete_expense_category_in(&profile.session, seeded(name))),
            ErrorKind::Domain,
            "{name}"
        );
    }
    assert_eq!(
        list_expense_categories_in(&profile.session).unwrap(),
        before
    );
}

#[test]
fn inv_e5_a_category_in_use_is_refused_as_domain_and_the_list_is_unchanged() {
    let profile = open_profile();
    let gardening = add_expense_category_in(&profile.session, "Gardening").unwrap();
    record(&profile, general_in(gardening, 3_000, "2026-04-01"));
    let before = list_expense_categories_in(&profile.session).unwrap();

    assert_eq!(
        refused_without_an_id(delete_expense_category_in(&profile.session, gardening)),
        ErrorKind::Domain
    );
    assert_eq!(
        list_expense_categories_in(&profile.session).unwrap(),
        before
    );
}

#[test]
fn in_use_is_true_only_while_an_expense_names_the_category() {
    let profile = open_profile();
    let gardening = add_expense_category_in(&profile.session, "Gardening").unwrap();
    assert!(names_in_use(&profile).is_empty());

    let expense = record(&profile, general_in(gardening, 3_000, "2026-04-01"));
    assert_eq!(names_in_use(&profile), ["Gardening"]);

    delete_expense_in(&profile.session, expense).unwrap();
    assert!(names_in_use(&profile).is_empty());
    delete_expense_category_in(&profile.session, gardening).unwrap();
}

#[test]
fn inv_e5_an_expense_of_an_earlier_year_keeps_its_category_in_use() {
    let profile = open_profile();
    let gardening = add_expense_category_in(&profile.session, "Gardening").unwrap();
    record(&profile, general_in(gardening, 3_000, "2023-06-01"));

    assert_eq!(names_in_use(&profile), ["Gardening"]);
    assert_eq!(
        refused_without_an_id(delete_expense_category_in(&profile.session, gardening)),
        ErrorKind::Domain
    );
    assert_eq!(category_names(&profile).len(), 10);
}

#[test]
fn deleting_a_category_not_on_record_is_refused_without_naming_it() {
    let profile = open_profile();

    assert_eq!(
        refused_without_an_id(delete_expense_category_in(&profile.session, 731)),
        ErrorKind::Validation
    );
    assert_eq!(category_names(&profile).len(), 9);
}

#[test]
fn an_unknown_category_is_refused_as_validation_and_stores_nothing() {
    let profile = open_profile();

    for category_id in [0, 10, 99] {
        assert_eq!(
            kind(record_expense_in(
                &profile.session,
                general_in(category_id, 1_000, "2026-01-01")
            )),
            ErrorKind::Validation,
            "{category_id}"
        );
    }
    assert_eq!(stored_count(&profile), 0);
}

#[test]
fn a_bad_date_zero_amount_or_long_note_is_refused_and_stores_nothing() {
    let profile = open_profile();
    let mut long_note = general("Other", 1_000, "2026-01-01");
    long_note.note = Some("n".repeat(2_001));

    assert_eq!(
        kind(record_expense_in(
            &profile.session,
            general("Other", 1_000, "2026-13-01")
        )),
        ErrorKind::Validation
    );
    assert!(record_expense_in(&profile.session, general("Other", 0, "2026-01-01")).is_err());
    assert!(record_expense_in(&profile.session, general("Other", -5, "2026-01-01")).is_err());
    assert_eq!(
        kind(record_expense_in(&profile.session, long_note)),
        ErrorKind::Validation
    );
    assert_eq!(stored_count(&profile), 0);
}

#[test]
fn a_date_paid_in_the_future_is_accepted() {
    let profile = open_profile();

    let id = record(&profile, general("Insurance", 1_000, "2027-05-10"));

    assert_eq!(ids(&listed(&profile, Some(2027))), vec![id]);
    assert_eq!(listed(&profile, None).years, vec![2027, 2026]);
}

#[test]
fn inv_e1_a_unit_off_its_property_is_refused_without_naming_ids() {
    let profile = open_profile();
    let (north, _, south, flat_b) = two_properties(&profile);
    let typed = 987_654;

    let refusals = [
        record_expense_in(
            &profile.session,
            on(north, Some(flat_b), 1_000, "2026-01-01"),
        ),
        record_expense_in(
            &profile.session,
            ExpenseInput {
                property_id: None,
                ..on(south, Some(flat_b), 1_000, "2026-01-01")
            },
        ),
        record_expense_in(
            &profile.session,
            on(north, Some(typed), 1_000, "2026-01-01"),
        ),
        record_expense_in(&profile.session, on(typed, None, 1_000, "2026-01-01")),
    ];

    for refusal in refusals {
        let error = refusal.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Domain, "{}", error.message);
        assert!(
            !error.message.chars().any(|c| c.is_ascii_digit()),
            "{}",
            error.message
        );
    }
    assert_eq!(stored_count(&profile), 0);
}

#[test]
fn deleting_an_expense_leaves_its_document_stored_and_unlinked() {
    let profile = open_profile();
    let kept = record(&profile, general("Accountant", 30_000, "2026-04-03"));
    let gone = record(&profile, general("Repair", 45_000, "2026-04-02"));
    let receipt = attach_document_in(
        &profile.session,
        Upload {
            link: Some(DocumentLink {
                kind: EntityKind::Expense,
                entity_id: gone,
            }),
            file_name: "invented receipt.pdf".into(),
            mime: "application/pdf".into(),
            bytes: PDF.to_vec(),
        },
    )
    .unwrap()
    .document_id;

    delete_expense_in(&profile.session, gone).unwrap();

    assert_eq!(ids(&listed(&profile, None)), vec![kept]);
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
    let listed_ids: Vec<u64> = unlinked.documents.iter().map(|d| d.id).collect();
    assert_eq!(listed_ids, vec![receipt]);
    assert!(unlinked.documents[0].links.is_empty());
    assert_eq!(view_document_in(&profile.session, receipt).unwrap(), PDF);
}

#[test]
fn deleting_an_expense_not_on_record_is_refused_without_naming_it_and_changes_nothing() {
    let profile = open_profile();
    let kept = record(&profile, general("Accountant", 30_000, "2026-04-03"));

    let error = delete_expense_in(&profile.session, 4_242).unwrap_err();

    assert_eq!(error.kind, ErrorKind::Domain);
    assert!(!error.message.contains("4242"), "{}", error.message);
    assert_eq!(ids(&listed(&profile, None)), vec![kept]);
}
