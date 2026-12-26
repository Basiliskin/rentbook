use rentbook_core::documents::application::{DocumentFilter, DocumentRepository};
use rentbook_core::documents::domain::{
    BlobAddress, Document, DocumentFile, DocumentLink, DocumentParts, EntityKind,
};
use rentbook_core::expenses::application::ExpenseRepository;
use rentbook_core::expenses::domain::{
    seeded_category_id, Expense, ExpenseDetails, SeededCategoryKey,
};
use rentbook_core::shared::{
    Currency, DocumentId, ExpenseCategoryId, ExpenseId, Money, PropertyId, UnitId,
};
use rentbook_store::{migrations, SqliteDocumentRepository, SqliteExpenseRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_EXPENSES_MIGRATION: usize = 10;
const THROUGH_EXPENSES_MIGRATION: usize = 11;
const EXPENSES_VERSION: i64 = 12;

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

fn versions(conn: &Connection) -> Vec<i64> {
    let mut stmt = conn
        .prepare("SELECT version FROM schema_migrations ORDER BY version")
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
    .unwrap()
}

fn document() -> Document {
    Document::restore(DocumentParts {
        id: DocumentId::from_raw(1),
        file: DocumentFile {
            blob_address: BlobAddress::parse(&"a".repeat(64)).unwrap(),
            size: 2_048,
            mime: "application/pdf".into(),
            original_name: "invented-receipt.pdf".into(),
            viewable_kind: None,
        },
        added_at: date!(2026 - 06 - 01),
        links: vec![DocumentLink {
            kind: EntityKind::Property,
            entity_id: 3,
        }],
        note: Some("invented note".into()),
    })
}

fn expense(id: u64, category: ExpenseCategoryId, place: Option<(u64, Option<u64>)>) -> Expense {
    Expense::new(
        ExpenseId::from_raw(id),
        ExpenseDetails {
            property_id: place.map(|(property, _)| PropertyId::from_raw(property)),
            unit_id: place.and_then(|(_, unit)| unit).map(UnitId::from_raw),
            category,
            amount: Money::new(45_050, ils(), ils()).unwrap(),
            paid_on: date!(2026 - 03 - 10),
            note: Some("invented boiler repair".into()),
            vendor_id: None,
        },
    )
    .unwrap()
}

#[test]
fn a_vault_at_migration_11_upgrades_keeps_its_documents_and_stores_expenses() {
    let profile = TempDir::new().unwrap();
    let old = new_vault(&profile, &migrations()[..BEFORE_EXPENSES_MIGRATION]);
    assert_eq!(
        *versions(old.connection()).last().unwrap(),
        EXPENSES_VERSION - 1
    );
    assert!(!has_table(old.connection(), "expenses_expense"));
    SqliteDocumentRepository::new(old.connection())
        .save(&document())
        .unwrap();

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();

    assert_eq!(
        versions(vault.connection()),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]
    );
    let documents = SqliteDocumentRepository::new(vault.connection())
        .list_matching(&DocumentFilter::default())
        .unwrap();
    assert_eq!(documents, [document()]);

    let mut expenses = SqliteExpenseRepository::new(vault.connection(), ils());
    assert!(expenses.list().unwrap().is_empty());
    let saved = expense(
        1,
        seeded_category_id(SeededCategoryKey::Repair),
        Some((3, Some(30))),
    );
    expenses.save(&saved).unwrap();
    assert_eq!(expenses.get(saved.id()).unwrap(), Some(saved));
}

#[test]
fn the_expense_table_has_no_foreign_keys_and_leaves_property_unit_and_note_optional() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, &migrations()[..THROUGH_EXPENSES_MIGRATION]);
    let conn = vault.connection();

    let foreign_keys: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_foreign_key_list('expenses_expense')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(foreign_keys, 0);
    let mut stmt = conn
        .prepare("SELECT name, \"notnull\" FROM pragma_table_info('expenses_expense')")
        .unwrap();
    let columns: Vec<(String, bool)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let optional: Vec<&str> = columns
        .iter()
        .filter(|(_, not_null)| !not_null)
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(optional, ["id", "property_id", "unit_id", "note"]);
    assert!(columns.iter().all(|(name, _)| !name.contains("vendor")));
}

#[test]
fn every_category_and_a_general_expense_read_back_unchanged() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut expenses = SqliteExpenseRepository::new(vault.connection(), ils());
    let saved: Vec<Expense> = SeededCategoryKey::ALL
        .into_iter()
        .zip(1..)
        .map(|(key, id)| expense(id, seeded_category_id(key), None))
        .collect();
    for expense in &saved {
        expenses.save(expense).unwrap();
    }

    assert_eq!(expenses.list().unwrap(), saved);
    let general = expenses.get(ExpenseId::from_raw(1)).unwrap().unwrap();
    assert_eq!((general.property_id(), general.unit_id()), (None, None));
}

#[test]
fn a_stored_expense_with_no_category_is_an_error_not_a_guess() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    vault
        .connection()
        .execute(
            "INSERT INTO expenses_expense \
             (id, property_id, unit_id, category_id, amount_minor, currency, paid_on, note) \
             VALUES (1, NULL, NULL, NULL, 100, 'ILS', '2026-03-10', NULL)",
            [],
        )
        .unwrap();
    let expenses = SqliteExpenseRepository::new(vault.connection(), ils());

    assert!(expenses.list().is_err());
    assert!(expenses.get(ExpenseId::from_raw(1)).is_err());
}

#[test]
fn next_id_is_not_reused_after_the_highest_expense_is_removed() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut expenses = SqliteExpenseRepository::new(vault.connection(), ils());
    expenses
        .save(&expense(
            1,
            seeded_category_id(SeededCategoryKey::Other),
            None,
        ))
        .unwrap();
    expenses
        .save(&expense(
            2,
            seeded_category_id(SeededCategoryKey::Other),
            None,
        ))
        .unwrap();

    expenses.remove(ExpenseId::from_raw(2)).unwrap();

    assert_eq!(expenses.next_id().unwrap(), ExpenseId::from_raw(3));
    assert_eq!(expenses.list().unwrap().len(), 1);
}
