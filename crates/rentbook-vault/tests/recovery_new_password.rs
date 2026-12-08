use std::fs;
use std::path::Path;
use std::time::Duration;

use rentbook_core::shared::Currency;
use rentbook_vault::keys::WRAPPED_LEN;
use rentbook_vault::{
    begin_setup, confirm_setup_with, recover_with_words_with, unlock_with_password_with,
    unlock_with_recovery_words_with, Argon2Params, FakeActivityClock, Migration,
    RecoveredLockOutcome, RecoveredVault, VaultError, LATEST_SCHEMA_VERSION,
};
use tempfile::TempDir;

const OLD_PASSWORD: &str = "invented-forgotten-password";
const NEW_PASSWORD: &str = "invented-password-after-recovery";
const TIMEOUT: Duration = Duration::from_secs(60);
const ONE_SECOND: Duration = Duration::from_secs(1);
const EXTRA: &[Migration] = &[Migration::new(
    LATEST_SCHEMA_VERSION + 1,
    "CREATE TABLE invented_extra (id INTEGER PRIMARY KEY);",
)];

fn params() -> Argon2Params {
    Argon2Params::insecure_for_tests()
}

fn set_up_with(dir: &Path, extra: &[Migration]) -> String {
    let currency = Currency::new("ILS").unwrap();
    let pending = begin_setup(dir, currency, OLD_PASSWORD, params()).unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, extra).unwrap();
    vault
        .connection()
        .execute_batch(
            "CREATE TABLE probe (note TEXT); INSERT INTO probe VALUES ('written before');",
        )
        .unwrap();
    words
}

fn set_up(dir: &Path) -> String {
    set_up_with(dir, &[])
}

fn recover(dir: &Path, words: &str) -> RecoveredVault {
    recover_with_words_with(dir, words, &[]).unwrap()
}

fn keyfile_bytes(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("rentbook.keyfile")).unwrap()
}

fn database_bytes(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("rentbook.db")).unwrap()
}

fn recovery_wrap(keyfile: &[u8]) -> &[u8] {
    &keyfile[keyfile.len() - WRAPPED_LEN..]
}

fn password_part(keyfile: &[u8]) -> &[u8] {
    &keyfile[..keyfile.len() - WRAPPED_LEN]
}

fn assert_old_password_still_unlocks(dir: &Path) {
    unlock_with_password_with(dir, OLD_PASSWORD, &[]).unwrap();
}

#[test]
fn inv_s16_old_password_stops_working_after_recovery_reset() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());

    let vault = recover(dir.path(), &words)
        .set_new_password(NEW_PASSWORD, params())
        .unwrap();
    let note: String = vault
        .connection()
        .query_row("SELECT note FROM probe", [], |row| row.get(0))
        .unwrap();
    assert_eq!(note, "written before");
    drop(vault);

    assert!(matches!(
        unlock_with_password_with(dir.path(), OLD_PASSWORD, &[]),
        Err(VaultError::WrongPassword)
    ));
}

#[test]
fn inv_s16_new_password_and_same_recovery_words_unlock() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());

    drop(
        recover(dir.path(), &words)
            .set_new_password(NEW_PASSWORD, params())
            .unwrap(),
    );

    unlock_with_password_with(dir.path(), NEW_PASSWORD, &[]).unwrap();
    unlock_with_recovery_words_with(dir.path(), &words, &[]).unwrap();
    drop(
        recover(dir.path(), &words)
            .set_new_password("invented-third-password", params())
            .unwrap(),
    );
    unlock_with_password_with(dir.path(), "invented-third-password", &[]).unwrap();
}

#[test]
fn inv_s16_recovery_wrap_and_database_bytes_unchanged() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let recovered = recover(dir.path(), &words);
    let keyfile_before = keyfile_bytes(dir.path());
    let db_before = database_bytes(dir.path());

    drop(recovered.set_new_password(NEW_PASSWORD, params()).unwrap());

    let keyfile_after = keyfile_bytes(dir.path());
    assert_eq!(database_bytes(dir.path()), db_before);
    assert_eq!(
        recovery_wrap(&keyfile_after),
        recovery_wrap(&keyfile_before)
    );
    assert_ne!(
        password_part(&keyfile_after),
        password_part(&keyfile_before)
    );
}

#[test]
fn inv_s16_empty_new_password_keeps_keyfile_unchanged() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let recovered = recover(dir.path(), &words);
    let keyfile_before = keyfile_bytes(dir.path());

    let Err((recovered, error)) = recovered.set_new_password("", params()) else {
        panic!("an empty new password was accepted");
    };

    assert!(matches!(error, VaultError::EmptyPassword));
    assert_eq!(keyfile_bytes(dir.path()), keyfile_before);
    drop(recovered.set_new_password(NEW_PASSWORD, params()).unwrap());
    unlock_with_password_with(dir.path(), NEW_PASSWORD, &[]).unwrap();
}

#[test]
fn inv_s16_locking_before_reset_keeps_old_password() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let keyfile_before = keyfile_bytes(dir.path());

    let locked = recover(dir.path(), &words).lock();

    assert_eq!(locked.dir(), dir.path());
    assert_eq!(keyfile_bytes(dir.path()), keyfile_before);
    assert_old_password_still_unlocks(dir.path());
}

#[test]
fn inv_s16_recovered_vault_auto_locks_after_timeout_without_changing_keyfile() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let keyfile_before = keyfile_bytes(dir.path());
    let clock = FakeActivityClock::new();
    let mut recovered = recover(dir.path(), &words).with_clock(clock.clone());

    clock.advance(TIMEOUT - ONE_SECOND);
    recovered.record_activity();
    clock.advance(TIMEOUT - ONE_SECOND);
    let recovered = match recovered.lock_if_inactive(TIMEOUT) {
        RecoveredLockOutcome::Recovered(recovered) => recovered,
        RecoveredLockOutcome::Locked(_) => panic!("recovered vault locked before its timeout"),
    };

    clock.advance(ONE_SECOND);
    assert!(matches!(
        recovered.lock_if_inactive(TIMEOUT),
        RecoveredLockOutcome::Locked(_)
    ));
    assert_eq!(keyfile_bytes(dir.path()), keyfile_before);
    assert_old_password_still_unlocks(dir.path());
}

#[test]
fn inv_s16_reset_works_on_a_vault_with_extra_migrations() {
    let dir = TempDir::new().unwrap();
    let words = set_up_with(dir.path(), EXTRA);

    let recovered = recover_with_words_with(dir.path(), &words, EXTRA).unwrap();
    drop(recovered.set_new_password(NEW_PASSWORD, params()).unwrap());

    let vault = unlock_with_password_with(dir.path(), NEW_PASSWORD, EXTRA).unwrap();
    let extra_tables: i64 = vault
        .connection()
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'invented_extra'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(extra_tables, 1);
}

#[test]
fn inv_s16_reset_leaves_no_temporary_file_behind() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());

    drop(
        recover(dir.path(), &words)
            .set_new_password(NEW_PASSWORD, params())
            .unwrap(),
    );

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["rentbook.db", "rentbook.keyfile"]);
}

#[test]
fn inv_s16_wrong_recovery_words_open_nothing() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let mut wrong: Vec<&str> = words.split(' ').collect();
    wrong.swap(0, 1);

    assert!(recover_with_words_with(dir.path(), &wrong.join(" "), &[]).is_err());
    assert_old_password_still_unlocks(dir.path());
}
