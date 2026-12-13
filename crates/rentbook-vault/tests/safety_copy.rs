#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rentbook_core::documents::domain::BlobAddress;
use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup_with, delete_safety_copy, go_back_with_password_with,
    go_back_with_recovery_words_with, has_safety_copy, restore_with_password_with,
    unlock_with_password_with, Argon2Params, Migration, ProfileLock, UnlockedVault, VaultError,
    LATEST_SCHEMA_VERSION,
};
use tempfile::TempDir;

const OLD_PASSWORD: &str = "invented-password-of-the-replaced-vault";
const EXPORT_PASSWORD: &str = "invented-password-of-the-restored-export";
const LEASE: &[u8] = b"%PDF-1.7 invented lease for 17 Maple Court";
const RECEIPT: &[u8] = b"invented receipt for October rent";
const NOTE: &[u8] = b"invented note added after the restore";
const STORE: &[Migration] = &[Migration::new(
    LATEST_SCHEMA_VERSION + 1,
    "CREATE TABLE invented_store (id INTEGER PRIMARY KEY);",
)];
const NEWER: &[Migration] = &[
    Migration::new(
        LATEST_SCHEMA_VERSION + 1,
        "CREATE TABLE invented_store (id INTEGER PRIMARY KEY);",
    ),
    Migration::new(
        LATEST_SCHEMA_VERSION + 2,
        "CREATE TABLE invented_future (id INTEGER PRIMARY KEY);",
    ),
];
const PAGE: usize = 4096;

fn set_up(dir: &Path, password: &str, content: &[u8]) -> (UnlockedVault, String, BlobAddress) {
    fs::create_dir_all(dir).unwrap();
    let pending = begin_setup(
        dir,
        Currency::new("ILS").unwrap(),
        password,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let mut vault = confirm_setup_with(&pending, &words, STORE).unwrap();
    let document = vault.store_parts().1.put(content).unwrap();
    (vault, words, document)
}

fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                found.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(dir, dir, &mut found);
    found
}

fn beside(dir: &Path, suffix: &str) -> PathBuf {
    let mut name = dir.file_name().unwrap().to_owned();
    name.push(suffix);
    dir.with_file_name(name)
}

fn assert_no_journal(dir: &Path) {
    for name in tree(dir).keys() {
        let name = name.to_string_lossy();
        for suffix in ["-journal", "-wal", "-shm"] {
            assert!(!name.ends_with(suffix), "{name} left in {dir:?}");
        }
    }
}

fn note(vault: &UnlockedVault) -> Option<String> {
    vault
        .connection()
        .query_row(
            "SELECT value FROM settings WHERE key = 'invented_note'",
            [],
            |row| row.get(0),
        )
        .ok()
}

fn assert_still_open(vault: &UnlockedVault) {
    vault
        .connection()
        .execute(
            "INSERT INTO settings (key, value) VALUES ('invented_probe', 'still open')",
            [],
        )
        .unwrap();
}

/// A vault that replaced an older one by a restore, so the older one is the safety copy.
struct Profile {
    _root: TempDir,
    dir: PathBuf,
    safety_copy: PathBuf,
    staging: PathBuf,
    lock: ProfileLock,
    open: UnlockedVault,
    old_words: String,
    export_words: String,
    lease: BlobAddress,
    receipt: BlobAddress,
}

impl Profile {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let (old, old_words, lease) = set_up(&dir, OLD_PASSWORD, LEASE);
        let (source, export_words, receipt) =
            set_up(&root.path().join("source"), EXPORT_PASSWORD, RECEIPT);
        let file = root.path().join("source.export");
        let outcome = source
            .export_to(&file, 1_765_000_000, std::slice::from_ref(&receipt))
            .unwrap();
        assert!(outcome.left_out.is_empty());

        let lock = ProfileLock::acquire(&dir).unwrap();
        restore_with_password_with(old, &lock, &file, EXPORT_PASSWORD, STORE).unwrap();
        let open = unlock_with_password_with(&dir, EXPORT_PASSWORD, STORE).unwrap();
        Self {
            safety_copy: beside(&dir, ".safety-copy"),
            staging: beside(&dir, ".staging"),
            _root: root,
            dir,
            lock,
            open,
            old_words,
            export_words,
            lease,
            receipt,
        }
    }

    fn folders(&self) -> (BTreeMap<PathBuf, Vec<u8>>, BTreeMap<PathBuf, Vec<u8>>) {
        (tree(&self.dir), tree(&self.safety_copy))
    }

    fn go_back(self, password: &str, extra: &[Migration]) -> (Self, Result<(), VaultError>) {
        let Self { open, .. } = self;
        match go_back_with_password_with(open, &self.lock, password, extra) {
            Ok(_) => {
                let open = unlock_with_password_with(&self.dir, OLD_PASSWORD, extra).unwrap();
                (Self { open, ..self }, Ok(()))
            }
            Err(failed) => {
                let (open, error) = *failed;
                (Self { open, ..self }, Err(error))
            }
        }
    }

    fn damage_database(&self) {
        let path = self.safety_copy.join("rentbook.db");
        let mut bytes = fs::read(&path).unwrap();
        assert!(bytes.len() > PAGE);
        for page in (PAGE..bytes.len()).step_by(PAGE) {
            bytes[page + PAGE / 2..page + PAGE / 2 + 16].fill(0xff);
        }
        fs::write(path, bytes).unwrap();
    }
}

#[test]
fn inv_s31_going_back_twice_loses_nothing_from_either_vault() {
    let Profile {
        _root,
        dir,
        safety_copy,
        lock,
        mut open,
        old_words,
        export_words,
        lease,
        receipt,
        ..
    } = Profile::new();
    assert_ne!(old_words, export_words);
    open.connection()
        .execute(
            "INSERT INTO settings (key, value) VALUES ('invented_note', 'added after the restore')",
            [],
        )
        .unwrap();
    let note_file = open.store_parts().1.put(NOTE).unwrap();

    let locked = go_back_with_password_with(open, &lock, OLD_PASSWORD, STORE).unwrap();

    assert_eq!(locked.dir(), dir);
    assert_no_journal(&dir);
    assert_no_journal(&safety_copy);
    let mut old = unlock_with_password_with(&dir, OLD_PASSWORD, STORE).unwrap();
    assert_eq!(old.store_parts().1.read(&lease).unwrap(), LEASE);
    assert_eq!(note(&old), None);

    go_back_with_recovery_words_with(old, &lock, &export_words, STORE).unwrap();

    assert_no_journal(&dir);
    assert_no_journal(&safety_copy);
    let mut restored = unlock_with_password_with(&dir, EXPORT_PASSWORD, STORE).unwrap();
    assert_eq!(note(&restored).as_deref(), Some("added after the restore"));
    assert_eq!(restored.store_parts().1.read(&note_file).unwrap(), NOTE);
    assert_eq!(restored.store_parts().1.read(&receipt).unwrap(), RECEIPT);
    assert!(has_safety_copy(&dir).unwrap());
}

#[test]
fn inv_s31_going_back_with_the_recovery_words_of_the_safety_copy() {
    let profile = Profile::new();
    let words = profile.old_words.clone();

    go_back_with_recovery_words_with(profile.open, &profile.lock, &words, STORE).unwrap();

    unlock_with_password_with(&profile.dir, OLD_PASSWORD, STORE).unwrap();
}

#[test]
fn inv_s30_a_wrong_secret_changes_no_byte_in_either_folder() {
    let mut profile = Profile::new();
    let before = profile.folders();
    let export_words = profile.export_words.clone();

    for password in ["invented-wrong-password", EXPORT_PASSWORD] {
        let (next, outcome) = profile.go_back(password, STORE);
        profile = next;
        assert!(
            matches!(outcome, Err(VaultError::WrongPassword)),
            "{password}"
        );
        assert_eq!(profile.folders(), before, "{password}");
    }
    let (open, error) =
        *go_back_with_recovery_words_with(profile.open, &profile.lock, &export_words, STORE)
            .unwrap_err();

    assert!(matches!(error, VaultError::WrongRecoveryKey));
    assert_eq!((tree(&profile.dir), tree(&profile.safety_copy)), before);
    assert_still_open(&open);
}

#[test]
fn inv_s30_a_damaged_or_incomplete_safety_copy_is_refused_and_the_vault_in_use_stays_open() {
    type Damage = fn(&Profile);
    type Expected = fn(&VaultError) -> bool;
    let cases: [(&str, Damage, Expected); 4] = [
        ("damaged database", Profile::damage_database, |error| {
            matches!(error, VaultError::SafetyCopyDamaged)
        }),
        (
            "damaged keyfile",
            |profile| {
                let path = profile.safety_copy.join("rentbook.keyfile");
                let bytes = fs::read(&path).unwrap();
                fs::write(path, &bytes[..bytes.len() / 3]).unwrap();
            },
            |error| matches!(error, VaultError::MalformedKeyfile),
        ),
        (
            "missing keyfile",
            |profile| fs::remove_file(profile.safety_copy.join("rentbook.keyfile")).unwrap(),
            |error| matches!(error, VaultError::SafetyCopyIncomplete),
        ),
        (
            "missing database",
            |profile| fs::remove_file(profile.safety_copy.join("rentbook.db")).unwrap(),
            |error| matches!(error, VaultError::SafetyCopyIncomplete),
        ),
    ];
    for (case, damage, expected) in cases {
        let profile = Profile::new();
        damage(&profile);
        let before = profile.folders();
        let receipt = profile.receipt.clone();

        let (mut profile, outcome) = profile.go_back(OLD_PASSWORD, STORE);

        let error = outcome.unwrap_err();
        assert!(expected(&error), "{case}: {error:?}");
        assert!(!error.to_string().contains("no vault"), "{case}");
        assert_eq!(profile.folders(), before, "{case}");
        assert!(has_safety_copy(&profile.dir).unwrap(), "{case}");
        assert_eq!(
            profile.open.store_parts().1.read(&receipt).unwrap(),
            RECEIPT,
            "{case}"
        );
        assert_still_open(&profile.open);
    }
}

#[test]
fn inv_s30_a_safety_copy_in_an_older_format_is_updated_and_put_in_use() {
    let profile = Profile::new();

    let (profile, outcome) = profile.go_back(OLD_PASSWORD, NEWER);

    outcome.unwrap();
    profile
        .open
        .connection()
        .execute("INSERT INTO invented_future (id) VALUES (1)", [])
        .unwrap();
}

#[test]
fn inv_s30_a_damaged_safety_copy_in_an_older_format_is_refused_before_any_migration() {
    let profile = Profile::new();
    profile.damage_database();
    let before = profile.folders();

    let (profile, outcome) = profile.go_back(OLD_PASSWORD, NEWER);

    assert!(matches!(outcome, Err(VaultError::SafetyCopyDamaged)));
    assert_eq!(profile.folders(), before);
}

#[test]
fn inv_s30_a_safety_copy_missing_a_document_file_is_still_put_in_use() {
    let profile = Profile::new();
    let blobs = profile.safety_copy.join("blobs");
    for entry in fs::read_dir(&blobs).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }
    let lease = profile.lease.clone();

    let (mut profile, outcome) = profile.go_back(OLD_PASSWORD, STORE);

    outcome.unwrap();
    assert!(matches!(
        profile.open.store_parts().1.read(&lease),
        Err(VaultError::BlobMissing)
    ));
}

#[test]
fn inv_s31_without_a_safety_copy_nothing_is_offered() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let (vault, _, _) = set_up(&dir, OLD_PASSWORD, LEASE);
    let lock = ProfileLock::acquire(&dir).unwrap();

    assert!(!has_safety_copy(&dir).unwrap());
    assert!(matches!(
        delete_safety_copy(&vault, &lock),
        Err(VaultError::NoSafetyCopy)
    ));
    let (vault, error) =
        *go_back_with_password_with(vault, &lock, OLD_PASSWORD, STORE).unwrap_err();
    assert!(matches!(error, VaultError::NoSafetyCopy));
    assert_still_open(&vault);
}

#[test]
fn inv_s31_a_safety_copy_that_cannot_be_opened_is_deleted() {
    let profile = Profile::new();
    fs::remove_file(profile.safety_copy.join("rentbook.keyfile")).unwrap();
    let in_use = tree(&profile.dir);

    delete_safety_copy(&profile.open, &profile.lock).unwrap();

    assert!(!has_safety_copy(&profile.dir).unwrap());
    assert!(!profile.safety_copy.exists());
    assert!(!profile.staging.exists());
    assert_eq!(tree(&profile.dir), in_use);
    assert_still_open(&profile.open);
}

#[test]
fn inv_s31_delete_works_with_an_older_staging_folder_left_over() {
    let profile = Profile::new();
    fs::create_dir_all(profile.staging.join("blobs")).unwrap();
    fs::write(profile.staging.join("rentbook.db"), b"invented leftover").unwrap();

    delete_safety_copy(&profile.open, &profile.lock).unwrap();

    assert!(!has_safety_copy(&profile.dir).unwrap());
    assert!(!profile.staging.exists());
    assert_still_open(&profile.open);
}
