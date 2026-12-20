use rentbook_core::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError,
};
use rentbook_core::billing::domain::{
    DepositAccount, DepositAccountParts, DepositEntry, DepositEntryId, DepositHold,
};
use rentbook_core::shared::{Currency, LeaseId, Money};
use rentbook_store::{migrations, SqliteDepositAccountRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use rusqlite::Connection;
use tempfile::TempDir;
use time::macros::date;

const PASSWORD: &str = "invented-password-for-tests";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn shekels(minor: i64) -> Money {
    Money::new(minor, ils(), ils()).unwrap()
}

fn lease() -> LeaseId {
    LeaseId::from_raw(7)
}

fn open_vault() -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        ils(),
        PASSWORD,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations()).unwrap();
    (dir, vault)
}

fn relock(vault: UnlockedVault) -> UnlockedVault {
    let locked = vault.lock();
    unlock_with_password_with(locked.dir(), PASSWORD, migrations()).unwrap()
}

fn repo(conn: &Connection) -> SqliteDepositAccountRepository<'_> {
    SqliteDepositAccountRepository::new(conn, ils())
}

fn account_with_hold(minor: i64) -> DepositAccount {
    DepositAccount::restore(DepositAccountParts {
        lease_id: lease(),
        currency: ils(),
        entries: vec![DepositEntry::DepositHold(DepositHold {
            id: DepositEntryId::from_raw(1),
            amount: shekels(minor),
            received_on: date!(2026 - 03 - 01),
        })],
    })
    .unwrap()
}

/// `(entry_id, kind, amount_minor, currency, date, reverses_entry_id)` of every stored row.
type StoredRow = (i64, String, Option<i64>, String, String, Option<i64>);

fn stored_rows(conn: &Connection) -> Vec<StoredRow> {
    conn.prepare(
        "SELECT entry_id, kind, amount_minor, currency, date, reverses_entry_id \
         FROM billing_deposit_entry WHERE lease_id = 7 ORDER BY entry_id",
    )
    .unwrap()
    .query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

/// `(entry_id, kind, amount_minor, currency, reverses_entry_id)` of a row written directly.
type RawRow<'a> = (i64, &'a str, Option<i64>, &'a str, Option<i64>);

fn insert_raw(conn: &Connection, rows: &[RawRow<'_>]) {
    for (entry_id, kind, amount, currency, reverses) in rows {
        conn.execute(
            "INSERT INTO billing_deposit_entry \
             (lease_id, entry_id, kind, amount_minor, currency, date, reverses_entry_id) \
             VALUES (7, ?1, ?2, ?3, ?4, '2026-03-01', ?5)",
            rusqlite::params![entry_id, kind, amount, currency, reverses],
        )
        .unwrap();
    }
}

fn refused_on_load(conn: &Connection) -> bool {
    matches!(
        repo(conn).get(lease()),
        Err(DepositAccountRepositoryError::Storage(_))
    )
}

#[test]
fn a_lease_with_no_deposit_rows_reads_as_none() {
    let (_dir, vault) = open_vault();
    assert_eq!(repo(vault.connection()).get(lease()).unwrap(), None);
}

#[test]
fn each_save_appends_only_its_new_entry_and_the_account_survives_a_relock() {
    let (_dir, vault) = open_vault();
    let mut account = account_with_hold(300_000);
    repo(vault.connection()).save(account.clone()).unwrap();
    account
        .reverse_hold(DepositEntryId::from_raw(1), date!(2026 - 03 - 05))
        .unwrap();
    repo(vault.connection()).save(account.clone()).unwrap();
    repo(vault.connection()).save(account.clone()).unwrap();

    assert_eq!(
        stored_rows(vault.connection()),
        [
            (
                1,
                "DEPOSIT_HOLD".into(),
                Some(300_000),
                "ILS".into(),
                "2026-03-01".into(),
                None
            ),
            (
                2,
                "DEPOSIT_HOLD_REVERSAL".into(),
                None,
                "ILS".into(),
                "2026-03-05".into(),
                Some(1)
            ),
        ]
    );
    let vault = relock(vault);
    assert_eq!(
        repo(vault.connection()).get(lease()).unwrap(),
        Some(account)
    );
}

#[test]
fn a_save_that_rewrites_a_stored_entry_is_refused_and_the_rows_stay() {
    let (_dir, vault) = open_vault();
    repo(vault.connection())
        .save(account_with_hold(300_000))
        .unwrap();
    let before = stored_rows(vault.connection());

    let refused = repo(vault.connection()).save(account_with_hold(400_000));

    assert!(matches!(
        refused,
        Err(DepositAccountRepositoryError::Storage(_))
    ));
    assert_eq!(stored_rows(vault.connection()), before);
}

#[test]
fn a_save_that_drops_a_stored_entry_is_refused() {
    let (_dir, vault) = open_vault();
    let mut account = account_with_hold(300_000);
    account
        .reverse_hold(DepositEntryId::from_raw(1), date!(2026 - 03 - 05))
        .unwrap();
    repo(vault.connection()).save(account).unwrap();

    assert!(repo(vault.connection())
        .save(account_with_hold(300_000))
        .is_err());
    assert_eq!(stored_rows(vault.connection()).len(), 2);
}

#[test]
fn inv_b6_a_stored_reversal_of_a_missing_hold_is_refused_on_load() {
    let (_dir, vault) = open_vault();
    insert_raw(
        vault.connection(),
        &[(1, "DEPOSIT_HOLD_REVERSAL", None, "ILS", Some(5))],
    );
    assert!(refused_on_load(vault.connection()));
}

#[test]
fn inv_b6_a_stored_hold_reversed_twice_is_refused_on_load() {
    let (_dir, vault) = open_vault();
    insert_raw(
        vault.connection(),
        &[
            (1, "DEPOSIT_HOLD", Some(300_000), "ILS", None),
            (2, "DEPOSIT_HOLD_REVERSAL", None, "ILS", Some(1)),
            (3, "DEPOSIT_HOLD_REVERSAL", None, "ILS", Some(1)),
        ],
    );
    assert!(refused_on_load(vault.connection()));
}

#[test]
fn stored_holds_above_the_agreed_deposit_still_load_so_they_can_be_undone() {
    let (_dir, vault) = open_vault();
    insert_raw(
        vault.connection(),
        &[
            (1, "DEPOSIT_HOLD", Some(900_000), "ILS", None),
            (2, "DEPOSIT_HOLD", Some(600_000), "ILS", None),
        ],
    );
    let account = repo(vault.connection()).get(lease()).unwrap().unwrap();
    assert_eq!(account.held().unwrap(), shekels(1_500_000));
}

#[test]
fn stored_rows_without_the_columns_their_kind_needs_are_refused() {
    let cases: [&[RawRow<'_>]; 5] = [
        &[(1, "DEPOSIT_HOLD", None, "ILS", None)],
        &[(1, "DEPOSIT_HOLD", Some(300_000), "ILS", Some(1))],
        &[
            (1, "DEPOSIT_HOLD", Some(300_000), "ILS", None),
            (2, "DEPOSIT_HOLD_REVERSAL", Some(300_000), "ILS", Some(1)),
        ],
        &[(1, "deposit_hold", Some(300_000), "ILS", None)],
        &[
            (1, "DEPOSIT_HOLD", Some(300_000), "ILS", None),
            (2, "DEPOSIT_HOLD_REVERSAL", None, "USD", Some(1)),
        ],
    ];
    for rows in cases {
        let (_dir, vault) = open_vault();
        insert_raw(vault.connection(), rows);
        assert!(refused_on_load(vault.connection()), "{rows:?} loaded");
    }
}
