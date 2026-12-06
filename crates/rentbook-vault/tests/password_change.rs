use std::fs;
use std::path::Path;

use rentbook_core::shared::Currency;
use rentbook_vault::keys::WRAPPED_LEN;
use rentbook_vault::{
    begin_setup, confirm_setup, unlock_with_password, unlock_with_recovery_words, Argon2Params,
    VaultError,
};
use tempfile::TempDir;

const OLD_PASSWORD: &str = "invented-old-password";
const NEW_PASSWORD: &str = "invented-new-password";

fn params() -> Argon2Params {
    Argon2Params::insecure_for_tests()
}

fn set_up(dir: &Path) -> String {
    let currency = Currency::new("ILS").unwrap();
    let pending = begin_setup(dir, currency, OLD_PASSWORD, params()).unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup(&pending, &words).unwrap();
    vault
        .connection()
        .execute_batch(
            "CREATE TABLE probe (note TEXT); INSERT INTO probe VALUES ('written before');",
        )
        .unwrap();
    words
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

fn probe_note(dir: &Path, words: &str) -> String {
    unlock_with_recovery_words(dir, words)
        .unwrap()
        .connection()
        .query_row("SELECT note FROM probe", [], |row| row.get(0))
        .unwrap()
}

fn change(dir: &Path, current: &str, new: &str) -> Result<(), VaultError> {
    let mut vault = unlock_with_password(dir, OLD_PASSWORD).unwrap();
    vault.change_password(current, new, params())
}

#[test]
fn inv_s9_password_change_keeps_database_and_recovery_wrap() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let db_before = database_bytes(dir.path());
    let keyfile_before = keyfile_bytes(dir.path());

    change(dir.path(), OLD_PASSWORD, NEW_PASSWORD).unwrap();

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
    assert_eq!(probe_note(dir.path(), &words), "written before");
}

#[test]
fn inv_s9_new_password_unlocks_old_fails_and_recovery_words_still_unlock() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());

    change(dir.path(), OLD_PASSWORD, NEW_PASSWORD).unwrap();

    let vault = unlock_with_password(dir.path(), NEW_PASSWORD).unwrap();
    let note: String = vault
        .connection()
        .query_row("SELECT note FROM probe", [], |row| row.get(0))
        .unwrap();
    assert_eq!(note, "written before");
    drop(vault);
    assert!(matches!(
        unlock_with_password(dir.path(), OLD_PASSWORD),
        Err(VaultError::WrongPassword)
    ));
    unlock_with_recovery_words(dir.path(), &words).unwrap();
}

#[test]
fn inv_s9_password_can_be_changed_again_after_unlocking_with_the_new_one() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    change(dir.path(), OLD_PASSWORD, NEW_PASSWORD).unwrap();

    let mut vault = unlock_with_password(dir.path(), NEW_PASSWORD).unwrap();
    vault
        .change_password(NEW_PASSWORD, "invented-third-password", params())
        .unwrap();
    drop(vault);

    unlock_with_password(dir.path(), "invented-third-password").unwrap();
    unlock_with_recovery_words(dir.path(), &words).unwrap();
}

#[test]
fn inv_s7_wrong_current_password_changes_no_byte() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    let keyfile_before = keyfile_bytes(dir.path());
    let db_before = database_bytes(dir.path());

    assert!(matches!(
        change(dir.path(), "invented-wrong-password", NEW_PASSWORD),
        Err(VaultError::WrongPassword)
    ));

    assert_eq!(keyfile_bytes(dir.path()), keyfile_before);
    assert_eq!(database_bytes(dir.path()), db_before);
    unlock_with_password(dir.path(), OLD_PASSWORD).unwrap();
    assert!(matches!(
        unlock_with_password(dir.path(), NEW_PASSWORD),
        Err(VaultError::WrongPassword)
    ));
}

#[test]
fn empty_new_password_is_rejected_and_changes_no_byte() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    let keyfile_before = keyfile_bytes(dir.path());

    assert!(matches!(
        change(dir.path(), OLD_PASSWORD, ""),
        Err(VaultError::EmptyPassword)
    ));

    assert_eq!(keyfile_bytes(dir.path()), keyfile_before);
    unlock_with_password(dir.path(), OLD_PASSWORD).unwrap();
}

#[test]
fn password_change_leaves_no_temporary_file_behind() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());

    change(dir.path(), OLD_PASSWORD, NEW_PASSWORD).unwrap();

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["rentbook.db", "rentbook.keyfile"]);
}
