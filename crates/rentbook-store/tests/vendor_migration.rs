use rentbook_core::expenses::application::{ExpenseRepository, VendorRepository};
use rentbook_core::expenses::domain::{
    seeded_category_id, Expense, ExpenseDetails, SeededCategoryKey, Vendor, VendorDetails,
    VendorParts,
};
use rentbook_core::shared::{Currency, ExpenseId, Money, VendorId};
use rentbook_store::{migrations, SqliteExpenseRepository, SqliteVendorRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, Migration,
    UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";
const BEFORE_VENDORS_MIGRATION: usize = 11;
const VENDORS_VERSION: i64 = 13;
const LATEST_VERSION: i64 = 17;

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

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
    .unwrap()
}

/// `(not null, default)` of a column, or `None` when the table has no such column.
fn column(conn: &Connection, table: &str, name: &str) -> Option<(bool, Option<String>)> {
    conn.query_row(
        "SELECT \"notnull\", dflt_value FROM pragma_table_info(?1) WHERE name = ?2",
        [table, name],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .ok()
}

fn expense() -> Expense {
    Expense::new(
        ExpenseId::from_raw(1),
        ExpenseDetails {
            property_id: None,
            unit_id: None,
            category: seeded_category_id(SeededCategoryKey::Repair),
            amount: Money::new(45_050, ils(), ils()).unwrap(),
            paid_on: date!(2026 - 03 - 10),
            note: Some("invented boiler repair".into()),
            vendor_id: None,
        },
    )
    .unwrap()
}

fn named(raw: u64, name: &str) -> Vendor {
    Vendor::new(
        VendorId::from_raw(raw),
        VendorDetails {
            name: name.into(),
            ..VendorDetails::default()
        },
    )
    .unwrap()
}

#[test]
fn a_vault_at_migration_12_upgrades_keeps_its_expenses_and_adds_an_empty_vendor_table() {
    let profile = TempDir::new().unwrap();
    let old = new_vault(&profile, &migrations()[..BEFORE_VENDORS_MIGRATION]);
    assert_eq!(last_version(old.connection()), VENDORS_VERSION - 1);
    assert!(!has_table(old.connection(), "expenses_vendor"));
    assert_eq!(
        column(old.connection(), "expenses_expense", "vendor_id"),
        None
    );
    old.connection()
        .execute(
            "INSERT INTO expenses_expense \
             (id, category, amount_minor, currency, paid_on, note) \
             VALUES (1, 'REPAIR', 45050, 'ILS', '2026-03-10', 'invented boiler repair')",
            [],
        )
        .unwrap();

    let vault = unlock_with_password_with(old.lock().dir(), PASSWORD, migrations()).unwrap();
    let conn = vault.connection();

    assert_eq!(last_version(conn), LATEST_VERSION);
    let expenses = SqliteExpenseRepository::new(conn, ils()).list().unwrap();
    assert_eq!(expenses, [expense()]);
    assert_eq!(expenses[0].vendor_id(), None);
    assert_eq!(
        column(conn, "expenses_expense", "vendor_id"),
        Some((false, None))
    );
    let stored_vendor: Option<i64> = conn
        .query_row("SELECT vendor_id FROM expenses_expense", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(stored_vendor, None);
    assert!(SqliteVendorRepository::new(conn).list().unwrap().is_empty());
}

#[test]
fn the_vendor_table_has_no_name_index_no_foreign_keys_and_no_bank_columns() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let conn = vault.connection();

    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT COUNT(*) FROM pragma_index_list('expenses_vendor')"),
        0
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM pragma_foreign_key_list('expenses_expense')"),
        0
    );
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info('expenses_vendor') ORDER BY cid")
        .unwrap();
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        columns,
        [
            "id",
            "name",
            "phone",
            "email",
            "address",
            "business_number",
            "note",
            "hidden"
        ]
    );
    assert_eq!(
        column(conn, "expenses_vendor", "hidden"),
        Some((true, Some("0".into())))
    );
}

#[test]
fn a_hidden_vendor_with_every_field_reads_back_unchanged() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut vendors = SqliteVendorRepository::new(vault.connection());
    let saved = Vendor::restore(VendorParts {
        id: VendorId::from_raw(1),
        details: VendorDetails {
            name: "Invented Plumbing".into(),
            phone: Some("000-0000000".into()),
            email: Some("pat@example.test".into()),
            address: Some("1 Invented St".into()),
            business_number: Some("000000000".into()),
            note: Some("invented boiler service".into()),
        },
        hidden: true,
    })
    .unwrap();
    let visible = named(2, "Invented Roofing");

    vendors.save(&saved).unwrap();
    vendors.save(&visible).unwrap();

    assert_eq!(vendors.list().unwrap(), [saved.clone(), visible.clone()]);
    assert_eq!(vendors.get(saved.id()).unwrap(), Some(saved));
    assert_eq!(vendors.get(VendorId::from_raw(9)).unwrap(), None);
}

#[test]
fn a_stored_hidden_flag_other_than_0_or_1_is_an_error_not_a_guess() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    vault
        .connection()
        .execute(
            "INSERT INTO expenses_vendor (id, name, hidden) VALUES (1, 'Invented Plumbing', 2)",
            [],
        )
        .unwrap();
    let vendors = SqliteVendorRepository::new(vault.connection());

    assert!(vendors.list().is_err());
    assert!(vendors.get(VendorId::from_raw(1)).is_err());
}

#[test]
fn next_id_is_not_reused_after_the_highest_vendor_is_removed() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut vendors = SqliteVendorRepository::new(vault.connection());
    vendors.save(&named(1, "Invented Plumbing")).unwrap();
    vendors.save(&named(2, "Invented Roofing")).unwrap();

    vendors.remove(VendorId::from_raw(2)).unwrap();

    assert_eq!(vendors.next_id().unwrap(), VendorId::from_raw(3));
    assert_eq!(vendors.list().unwrap().len(), 1);
}

#[test]
fn an_expense_naming_a_vendor_keeps_it_through_save_edit_and_read() {
    let profile = TempDir::new().unwrap();
    let vault = new_vault(&profile, migrations());
    let mut expenses = SqliteExpenseRepository::new(vault.connection(), ils());
    let (plumbing, roofing) = (VendorId::from_raw(1), VendorId::from_raw(2));
    let naming = |vendor| {
        let mut parts = expense().into_parts();
        parts.details.vendor_id = vendor;
        Expense::restore(parts).unwrap()
    };

    expenses.save(&naming(Some(plumbing))).unwrap();
    assert_eq!(
        expenses.get(ExpenseId::from_raw(1)).unwrap(),
        Some(naming(Some(plumbing)))
    );
    assert!(expenses.names_vendor(plumbing).unwrap());
    assert!(!expenses.names_vendor(roofing).unwrap());

    expenses.save(&naming(Some(roofing))).unwrap();
    assert_eq!(expenses.list().unwrap(), [naming(Some(roofing))]);
    assert!(!expenses.names_vendor(plumbing).unwrap());

    expenses.save(&naming(None)).unwrap();
    assert_eq!(expenses.list().unwrap()[0].vendor_id(), None);
    assert!(!expenses.names_vendor(roofing).unwrap());
}
