use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup_with, import_with_password, import_with_password_with,
    import_with_recovery_words, import_with_recovery_words_with, unlock_with_password,
    unlock_with_password_with, unlock_with_recovery_words, Argon2Params, Migration, RecoveryKey,
    UnlockedVault, VaultError,
};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const NEW_PASSWORD: &str = "invented-new-password-for-tests";
const CREATED_AT: i64 = 1_765_000_000;
const EXTRA: [Migration; 1] = [Migration::new(
    2,
    "CREATE TABLE invented_extra (id INTEGER);",
)];

struct Source {
    _profile: TempDir,
    vault: UnlockedVault,
    words: String,
    out: TempDir,
}

impl Source {
    fn set_up_with(extra: &[Migration]) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let pending = begin_setup(
            profile.path(),
            Currency::new("ILS").unwrap(),
            PASSWORD,
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        let words = pending.recovery_words().join(" ");
        let vault = confirm_setup_with(&pending, &words, extra).unwrap();
        Self {
            _profile: profile,
            vault,
            words,
            out: tempfile::tempdir().unwrap(),
        }
    }

    fn set_up() -> Self {
        Self::set_up_with(&[])
    }

    fn export(&self) -> PathBuf {
        let file = self.out.path().join("rentbook.export");
        let outcome = self.vault.export_to(&file, CREATED_AT, &[]).unwrap();
        assert!(outcome.left_out.is_empty());
        file
    }

    fn fresh_target(&self, name: &str) -> PathBuf {
        self.out.path().join(name)
    }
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

fn installation_id(vault: &UnlockedVault) -> String {
    vault
        .connection()
        .query_row(
            "SELECT value FROM settings WHERE key = 'installation_id'",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

fn other_vault_words() -> String {
    RecoveryKey::generate().to_words().join(" ")
}

fn write_tampered(source: &Source, name: &str, bytes: &[u8]) -> PathBuf {
    let file = source.out.path().join(name);
    fs::write(&file, bytes).unwrap();
    file
}

fn flipped(bytes: &[u8], index: usize) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[index] ^= 0x01;
    bytes
}

#[test]
fn inv_s14_import_then_unlock_round_trip() {
    let source = Source::set_up();
    let file = source.export();
    let export_bytes = fs::read(&file).unwrap();
    let by_password = source.fresh_target("by-password");
    let by_words = source.fresh_target("by-words");

    import_with_password(&by_password, &file, PASSWORD).unwrap();
    import_with_recovery_words(&by_words, &file, &source.words).unwrap();

    for target in [&by_password, &by_words] {
        let keyfile = fs::read(target.join("rentbook.keyfile")).unwrap();
        assert_eq!(&keyfile[6..178], &export_bytes[6..178]);
    }
    let restored = [
        unlock_with_password(&by_password, PASSWORD).unwrap(),
        unlock_with_recovery_words(&by_words, &source.words).unwrap(),
    ];
    for vault in &restored {
        assert_eq!(
            vault.installation_currency(),
            source.vault.installation_currency()
        );
        assert_eq!(installation_id(vault), installation_id(&source.vault));
    }
}

#[test]
fn inv_s14_old_export_opens_after_password_change() {
    let mut source = Source::set_up();
    let file = source.export();
    source
        .vault
        .change_password(PASSWORD, NEW_PASSWORD, Argon2Params::insecure_for_tests())
        .unwrap();
    let by_old_password = source.fresh_target("by-old-password");
    let by_words = source.fresh_target("by-words");

    import_with_password(&by_old_password, &file, PASSWORD).unwrap();
    import_with_recovery_words(&by_words, &file, &source.words).unwrap();

    let vault = unlock_with_password(&by_old_password, PASSWORD).unwrap();
    assert_eq!(installation_id(&vault), installation_id(&source.vault));
    let vault = unlock_with_recovery_words(&by_words, &source.words).unwrap();
    assert_eq!(installation_id(&vault), installation_id(&source.vault));
}

#[test]
fn inv_s14_new_password_does_not_open_old_export() {
    let mut source = Source::set_up();
    let file = source.export();
    source
        .vault
        .change_password(PASSWORD, NEW_PASSWORD, Argon2Params::insecure_for_tests())
        .unwrap();
    let missing = source.fresh_target("missing");
    let existing = tempfile::tempdir().unwrap();

    let into_missing = import_with_password(&missing, &file, NEW_PASSWORD);
    let into_existing = import_with_password(existing.path(), &file, NEW_PASSWORD);

    assert!(matches!(into_missing, Err(VaultError::WrongPassword)));
    assert!(matches!(into_existing, Err(VaultError::WrongPassword)));
    assert!(!missing.exists());
    assert!(entry_names(existing.path()).is_empty());
}

#[test]
fn inv_s15_import_refuses_existing_keyfile_or_db() {
    let source = Source::set_up();
    let file = source.export();
    let with_keyfile = tempfile::tempdir().unwrap();
    fs::write(with_keyfile.path().join("rentbook.keyfile"), b"invented").unwrap();
    let with_db = tempfile::tempdir().unwrap();
    fs::write(with_db.path().join("rentbook.db"), b"invented").unwrap();
    let before = (snapshot(with_keyfile.path()), snapshot(with_db.path()));

    let keyfile_result = import_with_password(with_keyfile.path(), &file, PASSWORD);
    let db_result = import_with_recovery_words(with_db.path(), &file, &source.words);

    assert!(matches!(keyfile_result, Err(VaultError::AlreadySetUp)));
    assert!(matches!(db_result, Err(VaultError::LeftoverDatabase)));
    assert_eq!(
        (snapshot(with_keyfile.path()), snapshot(with_db.path())),
        before
    );
}

type Import<'a> = dyn Fn(&Path) -> Result<(), VaultError> + 'a;

struct Attempt<'a> {
    name: &'static str,
    run: Box<Import<'a>>,
    expected: fn(&VaultError) -> bool,
}

#[test]
fn inv_s15_wrong_secret_or_tampered_file_leaves_target_unchanged() {
    let source = Source::set_up();
    let file = source.export();
    let bytes = fs::read(&file).unwrap();
    let flipped_salt = write_tampered(&source, "salt.export", &flipped(&bytes, 10));
    let flipped_nonce = write_tampered(&source, "nonce.export", &flipped(&bytes, 190));
    let flipped_body = write_tampered(&source, "body.export", &flipped(&bytes, bytes.len() - 40));
    let truncated = write_tampered(&source, "short.export", &bytes[..bytes.len() / 2]);
    let wrong_words = other_vault_words();

    let attempts = [
        Attempt {
            name: "wrong password",
            run: Box::new(|dir| import_with_password(dir, &file, "invented-wrong-password")),
            expected: |e| matches!(e, VaultError::WrongPassword),
        },
        Attempt {
            name: "wrong recovery words",
            run: Box::new(|dir| import_with_recovery_words(dir, &file, &wrong_words)),
            expected: |e| matches!(e, VaultError::WrongRecoveryKey),
        },
        Attempt {
            name: "flipped salt byte",
            run: Box::new(|dir| import_with_password(dir, &flipped_salt, PASSWORD)),
            expected: |e| matches!(e, VaultError::WrongPassword),
        },
        Attempt {
            name: "flipped nonce byte",
            run: Box::new(|dir| import_with_password(dir, &flipped_nonce, PASSWORD)),
            expected: |e| matches!(e, VaultError::SnapshotTampered),
        },
        Attempt {
            name: "flipped body byte",
            run: Box::new(|dir| import_with_recovery_words(dir, &flipped_body, &source.words)),
            expected: |e| matches!(e, VaultError::SnapshotTampered),
        },
        Attempt {
            name: "truncated file",
            run: Box::new(|dir| import_with_password(dir, &truncated, PASSWORD)),
            expected: |e| matches!(e, VaultError::SnapshotTampered),
        },
    ];

    for Attempt {
        name,
        run,
        expected,
    } in attempts
    {
        let existing = tempfile::tempdir().unwrap();
        let stray = existing
            .path()
            .join(".rentbook.db.setup-tmp-0000000000000000");
        fs::write(&stray, b"half-built").unwrap();
        let before = snapshot(existing.path());
        let missing = source.fresh_target(&format!("missing-{}", name.replace(' ', "-")));

        let into_existing = run(existing.path()).unwrap_err();
        let into_missing = run(&missing).unwrap_err();

        assert!(expected(&into_existing), "{name}: got {into_existing:?}");
        assert!(expected(&into_missing), "{name}: got {into_missing:?}");
        assert_eq!(snapshot(existing.path()), before, "{name}");
        assert!(!missing.exists(), "{name}");
    }
}

#[test]
fn inv_s15_stray_temporary_file_does_not_block_import() {
    let source = Source::set_up();
    let file = source.export();
    let target = tempfile::tempdir().unwrap();
    let stray = target
        .path()
        .join(".rentbook.db.setup-tmp-0000000000000000");
    fs::write(&stray, b"half-built").unwrap();

    import_with_password(target.path(), &file, PASSWORD).unwrap();

    let visible: Vec<String> = entry_names(target.path())
        .into_iter()
        .filter(|name| !name.starts_with('.'))
        .collect();
    assert_eq!(visible, ["rentbook.db", "rentbook.keyfile"]);
    assert_eq!(fs::read(&stray).unwrap(), b"half-built");
    unlock_with_password(target.path(), PASSWORD).unwrap();
}

#[test]
fn inv_s15_newer_schema_rejected() {
    let source = Source::set_up_with(&EXTRA);
    let file = source.export();
    let target = source.fresh_target("restored");

    let refused = import_with_password(&target, &file, PASSWORD);

    assert!(matches!(
        refused,
        Err(VaultError::SchemaTooNew {
            found: 2,
            supported: 1
        })
    ));
    assert!(!target.exists());
    import_with_recovery_words_with(&target, &file, &source.words, &EXTRA).unwrap();
    let vault = unlock_with_password_with(&target, PASSWORD, &EXTRA).unwrap();
    assert_eq!(installation_id(&vault), installation_id(&source.vault));
}

#[test]
fn inv_s15_invalid_migration_list_is_refused_before_the_file_is_read() {
    let unordered = [
        Migration::new(3, "CREATE TABLE invented_c (id INTEGER);"),
        Migration::new(2, "CREATE TABLE invented_b (id INTEGER);"),
    ];
    let out = tempfile::tempdir().unwrap();
    let target = out.path().join("restored");
    let no_such_file = out.path().join("no-such.export");

    let result = import_with_password_with(&target, &no_such_file, PASSWORD, &unordered);

    assert!(matches!(
        result,
        Err(VaultError::InvalidMigrationList { version: 2 })
    ));
    assert!(!target.exists());
}

#[test]
fn malformed_recovery_phrases_give_the_same_errors_as_unlock() {
    let source = Source::set_up();
    let file = source.export();
    let target = source.fresh_target("restored");
    let mut unknown: Vec<String> = source.words.split(' ').map(str::to_owned).collect();
    unknown[3] = "invented".to_owned();

    let short = import_with_recovery_words(&target, &file, "abandon ability");
    let unknown = import_with_recovery_words(&target, &file, &unknown.join(" "));

    assert!(matches!(short, Err(VaultError::WrongWordCount(2))));
    assert!(matches!(
        unknown,
        Err(VaultError::UnknownRecoveryWord { position: 4 })
    ));
    assert!(!target.exists());
}
