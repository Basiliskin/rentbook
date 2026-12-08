use rentbook_vault::Migration;

static MIGRATIONS: [Migration; 4] = [
    Migration::new(2, include_str!("0002_leasing.sql")),
    Migration::new(3, include_str!("0003_billing.sql")),
    Migration::new(4, include_str!("0004_properties.sql")),
    Migration::new(5, include_str!("0005_leasing_tenant.sql")),
];

/// The store's migrations, to pass to the vault's `*_with` setup and unlock functions.
pub fn migrations() -> &'static [Migration] {
    &MIGRATIONS
}
