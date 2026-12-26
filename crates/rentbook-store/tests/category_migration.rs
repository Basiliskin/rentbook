use std::collections::BTreeSet;

use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use rentbook_core::expenses::application::{ExpenseCategoryRepository, ExpenseRepository};
use rentbook_core::expenses::domain::{
    seeded_category_id, seeded_expense_categories, ExpenseCategory, SeededCategoryKey,
};
use rentbook_core::shared::{Currency, DocumentId, ExpenseCategoryId, ExpenseId, VendorId};
use rentbook_store::{
    migrations, SqliteDocumentRepository, SqliteExpenseCategoryRepository, SqliteExpenseRepository,
};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_CATEGORIES_MIGRATION: usize = 13;
const CATEGORIES_VERSION: i64 = 15;
const LATEST_VERSION: i64 = 17;
/// The text codes migration 0012 stored, in `SeededCategoryKey::ALL` order.
const OLD_CODES: [&str; 9] = [
    "REPAIR",
    "INSURANCE",
    "PROPERTY_TAX",
    "BUILDING_FEES",
    "AGENT_FEES",
    "ACCOUNTANT",
    "BANK_FEES",
    "MORTGAGE_INTEREST",
    "OTHER",
];
const SEEDED_NAMES: [&str; 9] = [
    "Repair",
    "Insurance",
    "Property tax",
    "Building fees",
    "Agent fees",
    "Accountant",
    "Bank fees",
    "Mortgage interest",
    "Other",
];
const LINKED_EXPENSE: u64 = 3;
const PAID_TO_VENDOR: u64 = 5;

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn new_vault(profile: &TempDir, migrations: &[Migration]) -> UnlockedVault {
    let pending = begin_setup(
        profile.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    confirm_setup_with(&pending, &words, migrations).unwrap()
}

fn last_version(conn: &Connection) -> i64 {
    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
        row.get(0)
    })
    .unwrap()
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .unwrap();
    stmt.query_map([table], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn receipt_link() -> DocumentLink {
    DocumentLink {
        kind: EntityKind::Expense,
        entity_id: LINKED_EXPENSE,
    }
}

fn receipt() -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(1),
        file: DocumentFile {
            blob_address: BlobAddress::parse(&"c".repeat(64)).unwrap(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: "invented-tax-receipt.pdf".into(),
            viewable_kind: None,
        },
        added_at: date!(2026 - 06 - 01),
        links: vec![receipt_link()],
        note: None,
    })
}

/// A schema-14 vault with one Expense per old category code, ids 1 to 9 in code order, one of
/// them paid to a vendor and one linked from a receipt.
fn vault_at_schema_14(profile: &TempDir) -> UnlockedVault {
    let old = new_vault(profile, &migrations()[..BEFORE_CATEGORIES_MIGRATION]);
    let conn = old.connection();
    assert_eq!(last_version(conn), CATEGORIES_VERSION - 1);
    assert!(columns(conn, "expenses_expense").contains(&"category".to_owned()));
    conn.execute(
        "INSERT INTO expenses_vendor (id, name) VALUES (?1, 'Invented Insurance Agency')",
        [PAID_TO_VENDOR as i64],
    )
    .unwrap();
    for (id, code) in (1_i64..).zip(OLD_CODES) {
        let vendor = (id == PAID_TO_VENDOR as i64).then_some(PAID_TO_VENDOR as i64);
        conn.execute(
            "INSERT INTO expenses_expense \
             (id, property_id, unit_id, category, amount_minor, currency, paid_on, note, \
             vendor_id) \
             VALUES (?1, NULL, NULL, ?2, ?3, 'ILS', '2026-03-10', 'invented note', ?4)",
            rusqlite::params![id, code, 1_000 * id, vendor],
        )
        .unwrap();
    }
    SqliteDocumentRepository::new(conn)
        .save(&receipt())
        .unwrap();
    old
}

#[test]
fn a_vault_at_schema_14_upgrades_and_every_expense_keeps_its_category() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_schema_14(&profile);

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    assert_eq!(last_version(conn), LATEST_VERSION);
    let categories = SqliteExpenseCategoryRepository::new(conn);
    let expenses = SqliteExpenseRepository::new(conn, ils()).list().unwrap();
    assert_eq!(expenses.len(), 9);
    for ((expense, key), name) in expenses
        .iter()
        .zip(SeededCategoryKey::ALL)
        .zip(SEEDED_NAMES)
    {
        let category = categories.get(expense.category()).unwrap().unwrap();
        assert_eq!(
            (category.seed_key(), category.name()),
            (Some(key), name),
            "expense {} changed category",
            expense.id().raw()
        );
        assert_eq!(expense.amount().minor(), 1_000 * expense.id().raw() as i64);
    }
    let ids: Vec<u64> = expenses.iter().map(|e| e.id().raw()).collect();
    assert_eq!(ids, (1..=9).collect::<Vec<_>>());
}

#[test]
fn the_upgrade_keeps_vendor_ids_receipt_links_and_the_date_index() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_schema_14(&profile);

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    let expenses = SqliteExpenseRepository::new(conn, ils());
    let paid = expenses.get(ExpenseId::from_raw(PAID_TO_VENDOR)).unwrap();
    assert_eq!(
        paid.unwrap().vendor_id(),
        Some(VendorId::from_raw(PAID_TO_VENDOR))
    );
    let unpaid = expenses.get(ExpenseId::from_raw(1)).unwrap().unwrap();
    assert_eq!(unpaid.vendor_id(), None);

    let filter = DocumentFilter {
        link_groups: vec![BTreeSet::from([receipt_link()])],
        ..DocumentFilter::default()
    };
    let linked = SqliteDocumentRepository::new(conn)
        .list_matching(&filter)
        .unwrap();
    assert_eq!(linked, [receipt()]);
    assert!(expenses
        .get(ExpenseId::from_raw(LINKED_EXPENSE))
        .unwrap()
        .is_some());

    let index: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'index' AND name = 'expenses_expense_by_paid_on'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index, 1);
}

#[test]
fn after_the_upgrade_only_category_id_remains_and_none_is_null() {
    let profile = TempDir::new().unwrap();
    let old = vault_at_schema_14(&profile);

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    let expense_columns = columns(conn, "expenses_expense");
    assert!(expense_columns.contains(&"category_id".to_owned()));
    assert!(!expense_columns.contains(&"category".to_owned()));
    assert!(expense_columns.contains(&"vendor_id".to_owned()));
    let missing: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM expenses_expense WHERE category_id IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(missing, 0);
}

#[test]
fn a_new_vault_holds_the_nine_seeded_categories_in_order() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let categories = SqliteExpenseCategoryRepository::new(vault.connection());

    let listed = categories.list().unwrap();
    let names: Vec<&str> = listed.iter().map(ExpenseCategory::name).collect();
    assert_eq!(names, SEEDED_NAMES);
    assert_eq!(listed, seeded_expense_categories());
}

#[test]
fn every_seeded_key_finds_its_category_and_mortgage_interest_keeps_its_name() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let categories = SqliteExpenseCategoryRepository::new(vault.connection());

    for key in SeededCategoryKey::ALL {
        let found = categories.find_by_key(key).unwrap().unwrap();
        assert_eq!(found.id(), seeded_category_id(key));
        assert_eq!(found.name(), key.seeded_name());
    }
    let mortgage = categories
        .find_by_key(SeededCategoryKey::MortgageInterest)
        .unwrap()
        .unwrap();
    assert_eq!(mortgage.name(), "Mortgage interest");
}

#[test]
fn a_stored_seed_key_that_is_not_known_is_an_error_not_a_guess() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    vault
        .connection()
        .execute(
            "INSERT INTO expenses_category (id, seed_key, name) \
             VALUES (10, 'PLUMBING', 'Plumbing')",
            [],
        )
        .unwrap();
    let categories = SqliteExpenseCategoryRepository::new(vault.connection());

    assert!(categories.list().is_err());
    assert!(categories.get(ExpenseCategoryId::from_raw(10)).is_err());
    assert!(categories
        .get(seeded_category_id(SeededCategoryKey::Repair))
        .unwrap()
        .is_some());
}

#[test]
fn a_category_name_has_no_unique_or_nocase_index() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let indexes: i64 = vault
        .connection()
        .query_row(
            "SELECT COUNT(*) FROM pragma_index_list('expenses_category')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 0);
}
