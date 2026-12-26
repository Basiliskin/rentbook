use rentbook_core::billing::application::{
    DepositAccountRepository, DepositAccountRepositoryError,
};
use rentbook_core::billing::domain::{
    Deduction, DeductionKind, DepositAccount, DepositAccountParts, DepositEntry, DepositEntryId,
    DepositHold,
};
use rentbook_core::shared::{Currency, DocumentId, LeaseId, LedgerEntryId, Money};
use rentbook_store::{migrations, SqliteDepositAccountRepository};
use rentbook_vault::{
    begin_setup, confirm_setup_with, unlock_with_password_with, Argon2Params, UnlockedVault,
};
use rusqlite::{params, Connection};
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
            params![entry_id, kind, amount, currency, reverses],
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

fn unpaid_rent(ledger_entry: u64) -> DeductionKind {
    DeductionKind::UnpaidRent {
        deposit_transfer: LedgerEntryId::from_raw(ledger_entry),
    }
}

/// A Hold, one Deduction of each kind, a Refund and the undo of one Deduction and the Refund.
fn settled_account() -> DepositAccount {
    let mut account = account_with_hold(900_000);
    for (kind, on, note) in [
        (unpaid_rent(5), date!(2027 - 03 - 01), Some("March rent")),
        (DeductionKind::Damage, date!(2027 - 03 - 02), None),
        (DeductionKind::Cleaning, date!(2027 - 03 - 03), Some("")),
        (DeductionKind::Other, date!(2027 - 03 - 04), Some("מפתח")),
    ] {
        account
            .record_deduction(kind, shekels(100_000), on, note.map(str::to_owned))
            .unwrap();
    }
    for note in [None, Some("bank transfer".to_owned())] {
        account
            .record_refund(shekels(50_000), date!(2027 - 03 - 05), note)
            .unwrap();
    }
    for undone in [2, 7] {
        account
            .reverse_settlement(DepositEntryId::from_raw(undone), date!(2027 - 03 - 09))
            .unwrap();
    }
    account
}

#[test]
fn inv_b6_every_deduction_kind_refund_and_reversal_survives_a_relock() {
    let (_dir, vault) = open_vault();
    let account = settled_account();
    repo(vault.connection()).save(account.clone()).unwrap();

    let vault = relock(vault);

    assert_eq!(
        repo(vault.connection()).get(lease()).unwrap(),
        Some(account)
    );
}

#[test]
fn saving_a_settled_account_again_adds_no_row() {
    let (_dir, vault) = open_vault();
    repo(vault.connection()).save(settled_account()).unwrap();
    let before = stored_rows(vault.connection());

    repo(vault.connection()).save(settled_account()).unwrap();

    assert_eq!(before.len(), 9);
    assert_eq!(stored_rows(vault.connection()), before);
}

type Change = fn(&mut Deduction);

#[test]
fn a_save_that_changes_a_stored_note_or_paired_ledger_entry_is_refused() {
    let changes: [(&str, Change); 3] = [
        ("note", |deduction| deduction.note = Some("changed".into())),
        ("note removed", |deduction| deduction.note = None),
        ("paired entry", |deduction| deduction.kind = unpaid_rent(6)),
    ];
    for (case, change) in changes {
        let (_dir, vault) = open_vault();
        let account = settled_account();
        repo(vault.connection()).save(account.clone()).unwrap();
        let mut parts = account.to_parts();
        let DepositEntry::Deduction(deduction) = &mut parts.entries[1] else {
            panic!("entry 2 is the unpaid rent Deduction");
        };
        change(deduction);

        let refused = repo(vault.connection()).save(DepositAccount::restore(parts).unwrap());

        assert!(
            matches!(refused, Err(DepositAccountRepositoryError::Storage(_))),
            "{case}"
        );
        assert_eq!(
            repo(vault.connection()).get(lease()).unwrap(),
            Some(account),
            "{case}"
        );
    }
}

/// `(kind, amount_minor, reverses_entry_id, deduction_kind, note, ledger_entry_id)` of entry 2,
/// written directly after a Hold as entry 1.
type RawSettlement<'a> = (
    &'a str,
    Option<i64>,
    Option<i64>,
    Option<&'a str>,
    Option<&'a str>,
    Option<i64>,
);

fn insert_after_a_hold(conn: &Connection, row: RawSettlement<'_>) {
    insert_raw(conn, &[(1, "DEPOSIT_HOLD", Some(300_000), "ILS", None)]);
    conn.execute(
        "INSERT INTO billing_deposit_entry (lease_id, entry_id, kind, amount_minor, currency, \
         date, reverses_entry_id, deduction_kind, note, ledger_entry_id) \
         VALUES (7, 2, ?1, ?2, 'ILS', '2026-03-02', ?3, ?4, ?5, ?6)",
        params![row.0, row.1, row.2, row.3, row.4, row.5],
    )
    .unwrap();
}

#[test]
fn stored_settlement_rows_with_the_right_columns_load() {
    let cases: [RawSettlement<'_>; 4] = [
        (
            "DEPOSIT_DEDUCTION",
            Some(1_000),
            None,
            Some("UNPAID_RENT"),
            None,
            Some(4),
        ),
        (
            "DEPOSIT_DEDUCTION",
            Some(1_000),
            None,
            Some("DAMAGE"),
            Some("door"),
            None,
        ),
        (
            "DEPOSIT_REFUND",
            Some(1_000),
            None,
            None,
            Some("paid"),
            None,
        ),
        ("DEPOSIT_HOLD_REVERSAL", None, Some(1), None, None, None),
    ];
    for row in cases {
        let (_dir, vault) = open_vault();
        insert_after_a_hold(vault.connection(), row);
        let account = repo(vault.connection()).get(lease()).unwrap().unwrap();
        assert_eq!(account.entries().len(), 2, "{row:?}");
    }
}

#[test]
fn stored_settlement_rows_that_do_not_fit_their_kind_are_refused() {
    const KEPT: &str = "DEPOSIT_DEDUCTION";
    const PAID: &str = "DEPOSIT_REFUND";
    let amount = Some(1_000);
    let rent = Some("UNPAID_RENT");
    let damage = Some("DAMAGE");
    let note = Some("stray");
    let cases: [(&str, RawSettlement<'_>); 17] = [
        (
            "unpaid rent, no pair",
            (KEPT, amount, None, rent, None, None),
        ),
        (
            "damage with a pair",
            (KEPT, amount, None, damage, None, Some(4)),
        ),
        ("no deduction kind", (KEPT, amount, None, None, None, None)),
        ("no amount", (KEPT, None, None, damage, None, None)),
        (
            "deduction reversing",
            (KEPT, amount, Some(1), damage, None, None),
        ),
        (
            "unknown deduction kind",
            (KEPT, amount, None, Some("Damage"), None, None),
        ),
        ("negative pair", (KEPT, amount, None, rent, None, Some(-4))),
        (
            "hold with a note",
            ("DEPOSIT_HOLD", amount, None, None, note, None),
        ),
        (
            "hold with a kind",
            ("DEPOSIT_HOLD", amount, None, damage, None, None),
        ),
        (
            "hold with a pair",
            ("DEPOSIT_HOLD", amount, None, None, None, Some(4)),
        ),
        (
            "refund with a kind",
            (PAID, amount, None, damage, None, None),
        ),
        (
            "refund with a pair",
            (PAID, amount, None, None, None, Some(4)),
        ),
        (
            "refund without amount",
            (PAID, None, None, None, None, None),
        ),
        (
            "reversal with a note",
            ("DEPOSIT_HOLD_REVERSAL", None, Some(1), None, note, None),
        ),
        (
            "undo of the wrong kind",
            ("DEPOSIT_REFUND_REVERSAL", None, Some(1), None, None, None),
        ),
        (
            "undo of nothing",
            ("DEPOSIT_DEDUCTION_REVERSAL", None, None, None, None, None),
        ),
        (
            "unknown entry kind",
            ("DEDUCTION", amount, None, damage, None, None),
        ),
    ];
    for (case, row) in cases {
        let (_dir, vault) = open_vault();
        insert_after_a_hold(vault.connection(), row);
        assert!(refused_on_load(vault.connection()), "{case} loaded");
    }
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

#[test]
fn inv_b7_evidence_survives_a_relock_and_adding_it_again_changes_nothing() {
    let (_dir, vault) = open_vault();
    let deduction = DepositEntryId::from_raw(3);
    let documents = [4, 2].map(DocumentId::from_raw);
    let mut deposits = repo(vault.connection());
    deposits.save(settled_account()).unwrap();
    deposits
        .add_evidence(lease(), deduction, &documents)
        .unwrap();
    deposits
        .add_evidence(lease(), deduction, &documents[..1])
        .unwrap();

    let vault = relock(vault);
    let mut deposits = repo(vault.connection());
    let stored = [2, 4].map(DocumentId::from_raw);
    assert_eq!(deposits.evidence_of(lease(), deduction).unwrap(), stored);
    assert_eq!(deposits.live_evidence().unwrap(), stored);
    assert_eq!(
        deposits.deductions_proved_by(stored[0]).unwrap(),
        [(lease(), deduction)]
    );

    deposits.remove_evidence(stored[0]).unwrap();
    assert_eq!(deposits.live_evidence().unwrap(), stored[1..]);
}
