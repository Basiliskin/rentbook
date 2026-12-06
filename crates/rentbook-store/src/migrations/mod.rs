use rentbook_vault::Migration;

static MIGRATIONS: [Migration; 1] = [Migration::new(2, include_str!("0002_leasing.sql"))];

/// The store's migrations, to pass to the vault's `*_with` setup and unlock functions.
pub fn migrations() -> &'static [Migration] {
    &MIGRATIONS
}
