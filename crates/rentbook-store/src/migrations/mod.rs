use rentbook_vault::Migration;

static MIGRATIONS: [Migration; 16] = [
    Migration::new(2, include_str!("0002_leasing.sql")),
    Migration::new(3, include_str!("0003_billing.sql")),
    Migration::new(4, include_str!("0004_properties.sql")),
    Migration::new(5, include_str!("0005_leasing_tenant.sql")),
    Migration::new(6, include_str!("0006_property_address.sql")),
    Migration::new(7, include_str!("0007_billing_lease_tracking.sql")),
    Migration::new(8, include_str!("0008_documents.sql")),
    Migration::new(9, include_str!("0009_release_unstarted_holds.sql")),
    Migration::new(10, include_str!("0010_one_document_per_file.sql")),
    Migration::new(11, include_str!("0011_document_note.sql")),
    Migration::new(12, include_str!("0012_expenses.sql")),
    Migration::new(13, include_str!("0013_vendors.sql")),
    Migration::new(14, include_str!("0014_billing_deposits.sql")),
    Migration::new(15, include_str!("0015_expense_categories.sql")),
    Migration::new(16, include_str!("0016_lease_notice_days.sql")),
    Migration::new(17, include_str!("0017_billing_deposit_settlement.sql")),
];

/// The store's migrations, to pass to the vault's `*_with` setup and unlock functions.
pub fn migrations() -> &'static [Migration] {
    &MIGRATIONS
}
