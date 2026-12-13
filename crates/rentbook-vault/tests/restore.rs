#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use rentbook_core::documents::domain::BlobAddress;
use rentbook_core::shared::Currency;
use rentbook_vault::{
    begin_setup, confirm_setup_with, remove_leftover_staging, restore_with_password_with,
    restore_with_recovery_words_with, unlock_with_password_with, unlock_with_recovery_words_with,
    Argon2Params, Migration, ProfileLock, UnlockedVault, VaultError, LATEST_SCHEMA_VERSION,
};
use tempfile::TempDir;

const PASSWORD: &str = "invented-password-for-tests";
const SOURCE_PASSWORD: &str = "invented-source-password-for-tests";
const LEASE: &[u8] = b"%PDF-1.7 invented lease for 17 Maple Court";
const RECEIPT: &[u8] = b"invented receipt for October rent";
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

struct Vault {
    open: UnlockedVault,
    words: String,
    document: BlobAddress,
}

fn set_up(dir: &Path, password: &str, extra: &[Migration], content: &[u8]) -> Vault {
    fs::create_dir_all(dir).unwrap();
    let pending = begin_setup(
        dir,
        Currency::new("ILS").unwrap(),
        password,
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let mut open = confirm_setup_with(&pending, &words, extra).unwrap();
    let document = open.store_parts().1.put(content).unwrap();
    Vault {
        open,
        words,
        document,
    }
}

fn export(vault: &Vault, file: &Path) -> PathBuf {
    let outcome = vault
        .open
        .export_to(file, 1_765_000_000, std::slice::from_ref(&vault.document))
        .unwrap();
    assert!(outcome.left_out.is_empty());
    file.to_owned()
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

struct Profile {
    root: TempDir,
    dir: PathBuf,
    staging: PathBuf,
    safety_copy: PathBuf,
    lock: ProfileLock,
    vault: Vault,
}

impl Profile {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let vault = set_up(&dir, PASSWORD, STORE, LEASE);
        let lock = ProfileLock::acquire(&dir).unwrap();
        Self {
            root,
            staging: beside(&dir, ".staging"),
            safety_copy: beside(&dir, ".safety-copy"),
            dir,
            lock,
            vault,
        }
    }

    /// An export of a vault set up on another installation, under its own password.
    fn other_installation(&self, extra: &[Migration]) -> (PathBuf, String, BlobAddress) {
        let name = format!("source-{}", fs::read_dir(self.root.path()).unwrap().count());
        let dir = self.root.path().join(&name);
        let source = set_up(&dir, SOURCE_PASSWORD, extra, RECEIPT);
        let file = export(&source, &self.root.path().join(name + ".export"));
        (file, source.words, source.document)
    }

    fn own_export(&self) -> PathBuf {
        let file = self.root.path().join("profile.export");
        export(&self.vault, &file)
    }

    /// Restores once so that an older safety copy exists, then opens the restored vault again.
    fn with_older_safety_copy(self) -> (Self, BTreeMap<PathBuf, Vec<u8>>) {
        let (file, _, document) = self.other_installation(STORE);
        let Self {
            root,
            dir,
            staging,
            safety_copy,
            lock,
            vault,
        } = self;
        restore_with_password_with(vault.open, &lock, &file, SOURCE_PASSWORD, STORE).unwrap();
        let older = tree(&safety_copy);
        let open = unlock_with_password_with(&dir, SOURCE_PASSWORD, STORE).unwrap();
        let profile = Self {
            root,
            dir,
            staging,
            safety_copy,
            lock,
            vault: Vault {
                open,
                words: vault.words,
                document,
            },
        };
        (profile, older)
    }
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

#[test]
fn inv_s30_an_export_from_another_installation_is_restored_by_password_and_by_words() {
    for by_words in [false, true] {
        let profile = Profile::new();
        let old = tree(&profile.dir);
        let (file, words, receipt) = profile.other_installation(STORE);

        let locked = if by_words {
            restore_with_recovery_words_with(
                profile.vault.open,
                &profile.lock,
                &file,
                &words,
                STORE,
            )
        } else {
            restore_with_password_with(
                profile.vault.open,
                &profile.lock,
                &file,
                SOURCE_PASSWORD,
                STORE,
            )
        }
        .unwrap();

        assert_eq!(locked.dir(), profile.dir);
        assert_eq!(tree(&profile.safety_copy), old);
        assert!(!profile.staging.exists());
        let mut restored = if by_words {
            unlock_with_recovery_words_with(&profile.dir, &words, STORE).unwrap()
        } else {
            unlock_with_password_with(&profile.dir, SOURCE_PASSWORD, STORE).unwrap()
        };
        assert_eq!(restored.store_parts().1.read(&receipt).unwrap(), RECEIPT);
    }
}

#[test]
fn inv_s30_an_export_of_this_vault_is_restored_by_password_and_by_words() {
    for by_words in [false, true] {
        let profile = Profile::new();
        let file = profile.own_export();
        let words = profile.vault.words.clone();
        let lease = profile.vault.document.clone();

        if by_words {
            restore_with_recovery_words_with(
                profile.vault.open,
                &profile.lock,
                &file,
                &words,
                STORE,
            )
        } else {
            restore_with_password_with(profile.vault.open, &profile.lock, &file, PASSWORD, STORE)
        }
        .unwrap();

        let mut restored = unlock_with_password_with(&profile.dir, PASSWORD, STORE).unwrap();
        assert_eq!(restored.store_parts().1.read(&lease).unwrap(), LEASE);
        unlock_with_password_with(&profile.safety_copy, PASSWORD, STORE).unwrap();
    }
}

#[test]
fn inv_s30_a_refused_export_changes_neither_the_vault_in_use_nor_the_safety_copy() {
    let damaged = |file: &Path| {
        let mut bytes = fs::read(file).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        fs::write(file, bytes).unwrap();
    };
    for case in [
        "wrong password",
        "wrong words",
        "damaged file",
        "newer schema",
    ] {
        let (profile, older) = Profile::new().with_older_safety_copy();
        let in_use = tree(&profile.dir);
        let extra = if case == "newer schema" { NEWER } else { STORE };
        let (file, _, _) = profile.other_installation(extra);
        if case == "damaged file" {
            damaged(&file);
        }

        let failure = match case {
            "wrong words" => restore_with_recovery_words_with(
                profile.vault.open,
                &profile.lock,
                &file,
                &profile.vault.words,
                STORE,
            ),
            "wrong password" => restore_with_password_with(
                profile.vault.open,
                &profile.lock,
                &file,
                "invented-wrong-password",
                STORE,
            ),
            _ => restore_with_password_with(
                profile.vault.open,
                &profile.lock,
                &file,
                SOURCE_PASSWORD,
                STORE,
            ),
        };
        let (vault, error) = *failure.unwrap_err();

        match case {
            "wrong password" => assert!(matches!(error, VaultError::WrongPassword), "{error:?}"),
            "wrong words" => assert!(matches!(error, VaultError::WrongRecoveryKey), "{error:?}"),
            "damaged file" => assert!(matches!(error, VaultError::SnapshotTampered), "{error:?}"),
            _ => assert!(
                matches!(error, VaultError::SchemaTooNew { .. }),
                "{error:?}"
            ),
        }
        assert_eq!(tree(&profile.dir), in_use, "{case}");
        assert_eq!(tree(&profile.safety_copy), older, "{case}");
        assert!(!profile.staging.exists(), "{case}");
        assert_still_open(&vault);
    }
}

#[test]
fn inv_s29_only_one_holder_of_the_lock_at_a_time() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("profile");
    let lock_file = beside(&dir, ".lock");

    let first = ProfileLock::acquire(&dir).unwrap();
    assert!(matches!(
        ProfileLock::acquire(&dir),
        Err(VaultError::ProfileInUse)
    ));
    drop(first);
    let second = ProfileLock::acquire(&dir).unwrap();

    assert!(lock_file.is_file());
    drop(second);
    assert!(lock_file.is_file());
}

#[test]
fn inv_s29_a_lock_for_another_folder_is_refused() {
    let profile = Profile::new();
    let elsewhere = profile.root.path().join("elsewhere");
    let other_lock = ProfileLock::acquire(&elsewhere).unwrap();
    let (file, _, _) = profile.other_installation(STORE);
    fs::create_dir(&profile.staging).unwrap();

    assert!(matches!(
        remove_leftover_staging(&profile.dir, &other_lock),
        Err(VaultError::WrongProfileLock)
    ));
    assert!(profile.staging.is_dir());

    let in_use = tree(&profile.dir);
    let (vault, error) = *restore_with_password_with(
        profile.vault.open,
        &other_lock,
        &file,
        SOURCE_PASSWORD,
        STORE,
    )
    .unwrap_err();
    assert!(matches!(error, VaultError::WrongProfileLock));
    assert_eq!(tree(&profile.dir), in_use);
    assert!(!profile.safety_copy.exists());
    assert_still_open(&vault);
}

#[test]
fn inv_s29_the_launch_clean_up_removes_only_the_staging_folder() {
    let profile = Profile::new();
    let safety_copy = profile.safety_copy;
    fs::create_dir(&safety_copy).unwrap();
    fs::write(safety_copy.join("kept"), b"invented").unwrap();
    for similar in [".staging-old", ".stagingx"] {
        fs::create_dir(beside(&profile.dir, similar)).unwrap();
    }
    fs::create_dir(&profile.staging).unwrap();
    fs::write(profile.staging.join("leftover"), b"invented").unwrap();

    remove_leftover_staging(&profile.dir, &profile.lock).unwrap();

    assert!(!profile.staging.exists());
    assert!(safety_copy.join("kept").is_file());
    for similar in [".staging-old", ".stagingx"] {
        assert!(beside(&profile.dir, similar).is_dir(), "{similar}");
    }
    assert!(profile.dir.is_dir());
}

#[test]
fn inv_s29_a_file_or_link_with_the_staging_name_is_left_alone() {
    let profile = Profile::new();
    let target = profile.root.path().join("linked");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept"), b"invented").unwrap();

    symlink(&target, &profile.staging).unwrap();
    remove_leftover_staging(&profile.dir, &profile.lock).unwrap();
    assert!(target.join("kept").is_file());
    assert!(fs::symlink_metadata(&profile.staging).unwrap().is_symlink());

    fs::remove_file(&profile.staging).unwrap();
    fs::write(&profile.staging, b"invented").unwrap();
    remove_leftover_staging(&profile.dir, &profile.lock).unwrap();
    assert_eq!(fs::read(&profile.staging).unwrap(), b"invented");

    let (file, _, _) = profile.other_installation(STORE);
    let (vault, error) = *restore_with_password_with(
        profile.vault.open,
        &profile.lock,
        &file,
        SOURCE_PASSWORD,
        STORE,
    )
    .unwrap_err();
    assert!(matches!(error, VaultError::NotARealFolder));
    assert_still_open(&vault);
}

#[test]
fn inv_s29_a_data_folder_that_is_a_link_is_refused_before_anything_is_created() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real");
    let vault = set_up(&real, PASSWORD, STORE, LEASE);
    drop(vault);
    let linked = root.path().join("profile");
    symlink(&real, &linked).unwrap();
    let open = unlock_with_password_with(&linked, PASSWORD, STORE).unwrap();
    let lock = ProfileLock::acquire(&linked).unwrap();
    let file = root.path().join("missing.export");
    let before: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    let (vault, error) =
        *restore_with_password_with(open, &lock, &file, PASSWORD, STORE).unwrap_err();

    assert!(matches!(error, VaultError::NotARealFolder));
    let after: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(before.len(), after.len());
    assert_still_open(&vault);
}
