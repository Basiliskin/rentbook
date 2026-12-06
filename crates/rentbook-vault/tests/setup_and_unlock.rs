use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup, unlock_with_password, unlock_with_recovery_words, Argon2Params,
    PendingSetup, RecoveryKey, UnlockedVault, VaultError,
};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";

fn ils() -> Currency {
    Currency::new("ILS").unwrap()
}

fn begin(dir: &Path) -> PendingSetup {
    begin_setup(dir, ils(), PASSWORD, Argon2Params::insecure_for_tests()).unwrap()
}

fn typed(pending: &PendingSetup) -> String {
    pending.recovery_words().join(" ")
}

fn set_up(dir: &Path) -> String {
    let pending = begin(dir);
    let words = typed(&pending);
    confirm_setup(&pending, &words).unwrap();
    words
}

fn entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    entry_names(dir)
        .into_iter()
        .map(|name| {
            let bytes = fs::read(dir.join(&name)).unwrap();
            (name, bytes)
        })
        .collect()
}

fn other_vault_words() -> String {
    RecoveryKey::generate().to_words().join(" ")
}

fn stored_currency_text(vault: &UnlockedVault) -> String {
    vault
        .connection()
        .query_row(
            "SELECT value FROM settings WHERE key = 'installation_currency'",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn inv_s6_begin_setup_shows_24_words_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let pending = begin(dir.path());
    assert_eq!(pending.recovery_words().len(), 24);
    assert!(entry_names(dir.path()).is_empty());
    assert!(!format!("{pending:?}").contains(&pending.recovery_words()[0]));
}

#[test]
fn inv_s6_no_unlock_before_confirmation_and_no_files_exist() {
    let dir = TempDir::new().unwrap();
    let pending = begin(dir.path());
    let words = typed(&pending);

    assert!(matches!(
        unlock_with_password(dir.path(), PASSWORD),
        Err(VaultError::NotSetUp)
    ));
    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &words),
        Err(VaultError::NotSetUp)
    ));
    assert!(entry_names(dir.path()).is_empty());
}

#[test]
fn inv_s6_one_wrong_word_is_not_confirmed_and_can_be_retried() {
    let dir = TempDir::new().unwrap();
    let pending = begin(dir.path());
    let mut words: Vec<String> = pending.recovery_words().to_vec();
    let correct_last = words[23].clone();
    words[23] = if correct_last == "zoo" {
        "abandon"
    } else {
        "zoo"
    }
    .to_owned();

    assert!(matches!(
        confirm_setup(&pending, &words.join(" ")),
        Err(VaultError::NotConfirmed)
    ));
    assert!(entry_names(dir.path()).is_empty());

    assert!(matches!(
        confirm_setup(&pending, &words[..23].join(" ")),
        Err(VaultError::NotConfirmed)
    ));
    assert!(entry_names(dir.path()).is_empty());

    words[23] = correct_last;
    let shouted = format!("  {}  ", words.join("   ").to_uppercase());
    let vault = confirm_setup(&pending, &shouted).unwrap();
    assert_eq!(vault.installation_currency(), ils());
}

#[test]
fn inv_s6_confirmed_setup_leaves_only_keyfile_and_database() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    assert_eq!(entry_names(dir.path()), ["rentbook.db", "rentbook.keyfile"]);
}

#[test]
fn inv_s6_leftover_database_is_refused_and_kept() {
    let dir = TempDir::new().unwrap();
    let pending = begin(dir.path());
    let leftover = dir.path().join("rentbook.db");
    fs::write(&leftover, b"from an interrupted setup").unwrap();

    assert!(matches!(
        confirm_setup(&pending, &typed(&pending)),
        Err(VaultError::LeftoverDatabase)
    ));
    assert!(matches!(
        begin_setup(
            dir.path(),
            ils(),
            PASSWORD,
            Argon2Params::insecure_for_tests()
        ),
        Err(VaultError::LeftoverDatabase)
    ));
    assert_eq!(fs::read(&leftover).unwrap(), b"from an interrupted setup");
    assert_eq!(entry_names(dir.path()), ["rentbook.db"]);
}

#[test]
fn inv_s6_stray_temporary_file_does_not_block_setup() {
    let dir = TempDir::new().unwrap();
    let stray = dir.path().join(".rentbook.db.setup-tmp-0000000000000000");
    fs::write(&stray, b"half-built").unwrap();
    set_up(dir.path());
    assert!(dir.path().join("rentbook.keyfile").exists());
    assert_eq!(fs::read(&stray).unwrap(), b"half-built");
}

#[test]
fn inv_s6_setting_up_twice_is_refused() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    let before = snapshot(dir.path());
    assert!(matches!(
        begin_setup(
            dir.path(),
            ils(),
            PASSWORD,
            Argon2Params::insecure_for_tests()
        ),
        Err(VaultError::AlreadySetUp)
    ));
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn empty_password_is_rejected() {
    let dir = TempDir::new().unwrap();
    assert!(matches!(
        begin_setup(dir.path(), ils(), "", Argon2Params::insecure_for_tests()),
        Err(VaultError::EmptyPassword)
    ));
}

#[test]
fn inv_s7_wrong_password_changes_no_byte_and_right_password_still_unlocks() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    let before = snapshot(dir.path());

    for _ in 0..3 {
        assert!(matches!(
            unlock_with_password(dir.path(), "invented-wrong-password"),
            Err(VaultError::WrongPassword)
        ));
        assert_eq!(snapshot(dir.path()), before);
    }

    let vault = unlock_with_password(dir.path(), PASSWORD).unwrap();
    assert_eq!(vault.installation_currency(), ils());
}

#[test]
fn inv_s7_wrong_recovery_words_change_no_byte_and_right_words_still_unlock() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let before = snapshot(dir.path());

    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &other_vault_words()),
        Err(VaultError::WrongRecoveryKey)
    ));
    assert_eq!(snapshot(dir.path()), before);

    unlock_with_recovery_words(dir.path(), &words).unwrap();
}

#[test]
fn inv_s7_malformed_recovery_phrases_give_word_errors_and_change_nothing() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());
    let before = snapshot(dir.path());
    let list: Vec<&str> = words.split(' ').collect();

    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &list[..23].join(" ")),
        Err(VaultError::WrongWordCount(23))
    ));
    let mut unknown = list.clone();
    unknown[4] = "notaword";
    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &unknown.join(" ")),
        Err(VaultError::UnknownRecoveryWord { position: 5 })
    ));
    let bad_checksum = ["abandon"; 24].join(" ");
    assert!(matches!(
        unlock_with_recovery_words(dir.path(), &bad_checksum),
        Err(VaultError::BadRecoveryChecksum)
    ));
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn inv_s7_unlock_without_a_keyfile_reports_not_set_up() {
    let dir = TempDir::new().unwrap();
    assert!(matches!(
        unlock_with_password(dir.path(), PASSWORD),
        Err(VaultError::NotSetUp)
    ));
    assert!(entry_names(dir.path()).is_empty());
}

#[test]
fn inv_s7_wrong_secret_messages_name_the_cause() {
    assert_eq!(VaultError::WrongPassword.to_string(), "wrong password");
    assert_eq!(
        VaultError::WrongRecoveryKey.to_string(),
        "wrong recovery key"
    );
    assert_ne!(
        VaultError::NotSetUp.to_string(),
        VaultError::WrongPassword.to_string()
    );
}

#[test]
fn recovery_words_alone_unlock_and_read_data_written_before() {
    let dir = TempDir::new().unwrap();
    let pending = begin(dir.path());
    let words = typed(&pending);
    let mut vault = confirm_setup(&pending, &words).unwrap();
    vault
        .connection_mut()
        .execute_batch(
            "CREATE TABLE notes (body TEXT); INSERT INTO notes VALUES ('invented note');",
        )
        .unwrap();
    drop(vault);
    drop(pending);

    let shouted = words.to_uppercase().replace(' ', "  ");
    let vault = unlock_with_recovery_words(dir.path(), &shouted).unwrap();
    assert_eq!(vault.installation_currency(), ils());
    let body: String = vault
        .connection()
        .query_row("SELECT body FROM notes", [], |row| row.get(0))
        .unwrap();
    assert_eq!(body, "invented note");
}

#[test]
fn inv_s8_currency_reads_back_the_same_by_password_and_by_recovery_words() {
    let dir = TempDir::new().unwrap();
    let words = set_up(dir.path());

    let by_password = unlock_with_password(dir.path(), PASSWORD).unwrap();
    assert_eq!(by_password.installation_currency(), ils());
    assert_eq!(stored_currency_text(&by_password), "ILS");
    drop(by_password);

    let by_words = unlock_with_recovery_words(dir.path(), &words).unwrap();
    assert_eq!(by_words.installation_currency(), ils());
}

#[test]
fn inv_s8_corrupt_stored_currency_reads_as_corrupt_settings() {
    let dir = TempDir::new().unwrap();
    set_up(dir.path());
    let vault = unlock_with_password(dir.path(), PASSWORD).unwrap();
    vault
        .connection()
        .execute(
            "UPDATE settings SET value = 'ils' WHERE key = 'installation_currency'",
            [],
        )
        .unwrap();
    drop(vault);

    assert!(matches!(
        unlock_with_password(dir.path(), PASSWORD),
        Err(VaultError::CorruptSettings)
    ));
}
