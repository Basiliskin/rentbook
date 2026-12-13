//! Replacing the vault in use with an export file, keeping the replaced vault as the safety copy.
//!
//! The export is imported into the staging folder, opened there with the typed secret, checked and
//! closed. Two folder exchanges then put it in use: the staged vault first takes the safety-copy
//! place, then the data folder and the safety copy swap. A rename or exchange that fails changes
//! nothing, so wherever a restore stops the data folder holds one whole vault.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use rusqlite::{Connection, ErrorCode};

use crate::error::VaultError;
use crate::keyfile::Keyfile;
use crate::keys::{MasterKey, RecoveryKey};
use crate::migrations::Migration;
use crate::neighbours::{Neighbours, ProfileLock};
use crate::vault::{
    import_with_password_with, import_with_recovery_words_with, unlock_with_password_with,
    unlock_with_recovery_words_with, LockedVault, UnlockedVault, DATABASE_NAME,
};

/// On success the replaced vault is closed and its keys wiped. On failure the vault comes back
/// still open with the error, and the vault in use and the safety copy are as they were, except
/// after [`VaultError::RestoreUndoFailed`].
pub type RestoreResult = Result<LockedVault, Box<(UnlockedVault, VaultError)>>;

/// Replaces the vault in use with the export `file`, opened with `password`, and keeps the
/// replaced vault as the safety copy. `extra` are the migrations the vault is opened with.
pub fn restore_with_password_with(
    vault: UnlockedVault,
    lock: &ProfileLock,
    file: &Path,
    password: &str,
    extra: &[Migration],
) -> RestoreResult {
    restore(
        vault,
        lock,
        file,
        Secret::Password(password),
        extra,
        &mut RealDisk,
    )
}

/// [`restore_with_password_with`], opening the export with the 24 recovery words instead.
pub fn restore_with_recovery_words_with(
    vault: UnlockedVault,
    lock: &ProfileLock,
    file: &Path,
    words: &str,
    extra: &[Migration],
) -> RestoreResult {
    restore(
        vault,
        lock,
        file,
        Secret::RecoveryWords(words),
        extra,
        &mut RealDisk,
    )
}

/// Deletes a staging folder that an interrupted restore left beside `dir`. Only a real folder with
/// the exact staging name is removed; a file or a link of that name is left alone.
pub fn remove_leftover_staging(dir: &Path, lock: &ProfileLock) -> Result<(), VaultError> {
    lock.ensure_for(dir)?;
    let staging = Neighbours::of(dir)?.staging;
    if is_real_folder(&staging)? {
        fs::remove_dir_all(&staging)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Secret<'a> {
    Password(&'a str),
    RecoveryWords(&'a str),
}

impl Secret<'_> {
    fn import(self, dir: &Path, file: &Path, extra: &[Migration]) -> Result<(), VaultError> {
        match self {
            Self::Password(password) => import_with_password_with(dir, file, password, extra),
            Self::RecoveryWords(words) => import_with_recovery_words_with(dir, file, words, extra),
        }
    }

    fn unlock(self, dir: &Path, extra: &[Migration]) -> Result<UnlockedVault, VaultError> {
        match self {
            Self::Password(password) => unlock_with_password_with(dir, password, extra),
            Self::RecoveryWords(words) => unlock_with_recovery_words_with(dir, words, extra),
        }
    }

    pub(crate) fn open(self, keyfile: &Keyfile) -> Result<MasterKey, VaultError> {
        match self {
            Self::Password(password) => keyfile.open_with_password(password),
            Self::RecoveryWords(words) => {
                keyfile.open_with_recovery_key(&RecoveryKey::from_words(words)?)
            }
        }
    }
}

/// One step of a restore. Only the steps that touch the disk do anything on a [`RealDisk`]; tests
/// observe all of them, and fail or stop the restore at any one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action<'a> {
    Staged,
    Checked,
    Sync(&'a Path),
    Rename(&'a Path, &'a Path),
    Exchange(&'a Path, &'a Path),
    Remove(&'a Path),
}

pub(crate) trait Disk {
    fn perform(&mut self, action: Action<'_>) -> io::Result<()>;
}

pub(crate) struct RealDisk;

impl Disk for RealDisk {
    fn perform(&mut self, action: Action<'_>) -> io::Result<()> {
        match action {
            Action::Staged | Action::Checked => Ok(()),
            // On macOS this also flushes the drive's own cache, which SQLite's sync does not.
            Action::Sync(path) => File::open(path)?.sync_all(),
            Action::Rename(from, to) => fs::rename(from, to),
            Action::Exchange(a, b) => exchange(a, b),
            Action::Remove(dir) => fs::remove_dir_all(dir),
        }
    }
}

#[cfg(target_os = "macos")]
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}

#[cfg(not(target_os = "macos"))]
fn exchange(_a: &Path, _b: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn restore(
    vault: UnlockedVault,
    lock: &ProfileLock,
    file: &Path,
    secret: Secret<'_>,
    extra: &[Migration],
    disk: &mut impl Disk,
) -> RestoreResult {
    let places = match prepare(&vault, lock) {
        Ok(places) => places,
        Err(error) => return Err(Box::new((vault, error))),
    };
    if let Err(error) = stage(&places, file, secret, extra, disk) {
        let _ = remove_staging(&places, disk);
        return Err(Box::new((vault, error)));
    }
    if let Err(error) = switch(vault.dir(), &places, disk) {
        return Err(Box::new((vault, error)));
    }
    let locked = vault.lock();
    // The restored vault is in use from here on; a failure below only leaves staging for the
    // next launch to remove.
    let _ = disk.perform(Action::Sync(&places.parent));
    let _ = remove_staging(&places, disk);
    Ok(locked)
}

pub(crate) fn prepare(vault: &UnlockedVault, lock: &ProfileLock) -> Result<Neighbours, VaultError> {
    if !cfg!(target_os = "macos") {
        return Err(VaultError::RestoreUnsupported);
    }
    lock.ensure_for(vault.dir())?;
    if !is_real_folder(vault.dir())? {
        return Err(VaultError::NotARealFolder);
    }
    let places = Neighbours::of(vault.dir())?;
    for place in [&places.staging, &places.safety_copy] {
        if exists(place)? && !is_real_folder(place)? {
            return Err(VaultError::NotARealFolder);
        }
    }
    Ok(places)
}

fn stage(
    places: &Neighbours,
    file: &Path,
    secret: Secret<'_>,
    extra: &[Migration],
    disk: &mut impl Disk,
) -> Result<(), VaultError> {
    remove_staging(places, disk)?;
    secret.import(&places.staging, file, extra)?;
    disk.perform(Action::Staged)?;
    let staged = secret.unlock(&places.staging, extra)?;
    check_integrity(staged.connection())?;
    seal(staged, &places.parent, disk)
}

/// Closes a vault about to be put in use, reporting a close error, and forces its database, its
/// folder and their `parent` to disk. Opening it may have migrated it or finished an interrupted
/// write, so it is synced even when it was on disk before.
pub(crate) fn seal(
    prepared: UnlockedVault,
    parent: &Path,
    disk: &mut impl Disk,
) -> Result<(), VaultError> {
    let closed = prepared.close()?;
    let dir = closed.dir();
    ensure_no_journal(dir)?;
    disk.perform(Action::Checked)?;
    disk.perform(Action::Sync(&dir.join(DATABASE_NAME)))?;
    disk.perform(Action::Sync(dir))?;
    disk.perform(Action::Sync(parent))?;
    Ok(())
}

/// Puts the staged vault in use. On an error the data folder and the safety copy are as they were,
/// and staging is removed, unless the first step could not be undone.
fn switch(dir: &Path, places: &Neighbours, disk: &mut impl Disk) -> Result<(), VaultError> {
    let (staging, safety_copy) = (places.staging.as_path(), places.safety_copy.as_path());
    let (first, undo) = if exists(safety_copy)? {
        (
            Action::Exchange(staging, safety_copy),
            Action::Exchange(staging, safety_copy),
        )
    } else {
        (
            Action::Rename(staging, safety_copy),
            Action::Rename(safety_copy, staging),
        )
    };
    if let Err(error) = disk.perform(first) {
        let _ = remove_staging(places, disk);
        return Err(error.into());
    }
    let switched = disk
        .perform(Action::Sync(&places.parent))
        .and_then(|()| disk.perform(Action::Exchange(dir, safety_copy)));
    let Err(error) = switched else {
        return Ok(());
    };
    if disk.perform(undo).is_err() {
        return Err(VaultError::RestoreUndoFailed);
    }
    let _ = disk.perform(Action::Sync(&places.parent));
    let _ = remove_staging(places, disk);
    Err(error.into())
}

pub(crate) fn remove_staging(places: &Neighbours, disk: &mut impl Disk) -> Result<(), VaultError> {
    if is_real_folder(&places.staging)? {
        disk.perform(Action::Remove(&places.staging))?;
    }
    Ok(())
}

/// A page SQLite or SQLCipher finds damaged while checking fails the check too, not only a
/// reported problem.
pub(crate) fn check_integrity(conn: &Connection) -> Result<(), VaultError> {
    let damaged = |error: rusqlite::Error| match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
            VaultError::IntegrityCheckFailed
        }
        _ => VaultError::Sqlite(error),
    };
    let mut statement = conn.prepare("PRAGMA integrity_check").map_err(damaged)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(damaged)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(damaged)?;
    if rows == ["ok"] {
        Ok(())
    } else {
        Err(VaultError::IntegrityCheckFailed)
    }
}

fn ensure_no_journal(dir: &Path) -> Result<(), VaultError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        if exists(&dir.join(format!("{DATABASE_NAME}{suffix}")))? {
            return Err(io::Error::other("the database was not closed cleanly").into());
        }
    }
    Ok(())
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A folder itself, not a link to one, as [`Path::is_dir`] would follow.
pub(crate) fn is_real_folder(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.file_type().is_dir()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::panic::{self, AssertUnwindSafe};
    use std::path::PathBuf;

    use rentbook_core::shared::Currency;
    use sha2::Digest;
    use tempfile::TempDir;

    use super::*;
    use crate::keys::Argon2Params;
    use crate::vault::{begin_setup, confirm_setup, unlock_with_password};

    pub(crate) const PASSWORD: &str = "invented-password-for-tests";
    const SOURCE_PASSWORD: &str = "invented-source-password-for-tests";
    pub(crate) const LEASE: &[u8] = b"%PDF-1.7 invented lease for 17 Maple Court";
    const RECEIPT: &[u8] = b"invented receipt for October rent";
    const OLDER: &[u8] = b"invented note kept in an older safety copy";

    /// Every file under a folder, by relative path, with its bytes.
    #[derive(Clone, PartialEq, Eq)]
    pub(crate) struct Tree(pub(crate) BTreeMap<PathBuf, Vec<u8>>);

    impl std::fmt::Debug for Tree {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let digests = self.0.iter().map(|(path, bytes)| {
                let digest: [u8; 4] = sha2::Sha256::digest(bytes)[..4].try_into().unwrap();
                (path, digest)
            });
            f.debug_map().entries(digests).finish()
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum Event {
        Staged,
        Checked,
        Sync(PathBuf),
        Rename(PathBuf, PathBuf),
        Exchange(PathBuf, PathBuf),
        Remove(PathBuf),
    }

    impl From<Action<'_>> for Event {
        fn from(action: Action<'_>) -> Self {
            match action {
                Action::Staged => Self::Staged,
                Action::Checked => Self::Checked,
                Action::Sync(path) => Self::Sync(path.to_owned()),
                Action::Rename(from, to) => Self::Rename(from.to_owned(), to.to_owned()),
                Action::Exchange(a, b) => Self::Exchange(a.to_owned(), b.to_owned()),
                Action::Remove(dir) => Self::Remove(dir.to_owned()),
            }
        }
    }

    fn moves_a_folder(event: &Event) -> bool {
        matches!(event, Event::Rename(..) | Event::Exchange(..))
    }

    fn is_last_exchange(event: &Event) -> bool {
        matches!(event, Event::Exchange(a, _) if a.ends_with("profile"))
    }

    pub(crate) struct Crash;

    /// A real disk that records every step, fails the steps numbered in `fail` without doing them,
    /// and stops the restore dead after step `crash_after`, as a power cut would.
    pub(crate) struct Script {
        pub(crate) watched: PathBuf,
        pub(crate) events: Vec<Event>,
        pub(crate) fail: Vec<usize>,
        pub(crate) crash_after: Option<usize>,
        pub(crate) prepared: Option<Tree>,
    }

    impl Script {
        fn new(places: &Neighbours) -> Self {
            Self::watching(&places.staging)
        }

        /// Records the folder at `watched` once the vault in it is checked and closed.
        pub(crate) fn watching(watched: &Path) -> Self {
            Self {
                watched: watched.to_owned(),
                events: Vec::new(),
                fail: Vec::new(),
                crash_after: None,
                prepared: None,
            }
        }

        fn failing(places: &Neighbours, steps: &[usize]) -> Self {
            Self {
                fail: steps.to_vec(),
                ..Self::new(places)
            }
        }

        pub(crate) fn moved_a_folder(&self) -> bool {
            self.events.iter().any(moves_a_folder)
        }
    }

    impl Disk for Script {
        fn perform(&mut self, action: Action<'_>) -> io::Result<()> {
            let step = self.events.len();
            self.events.push(action.into());
            if self.fail.contains(&step) {
                return Err(io::Error::other("invented failure"));
            }
            RealDisk.perform(action)?;
            if action == Action::Checked {
                self.prepared = Some(tree(&self.watched));
            }
            if self.crash_after == Some(step) {
                panic::resume_unwind(Box::new(Crash));
            }
            Ok(())
        }
    }

    struct Fixture {
        _root: TempDir,
        dir: PathBuf,
        places: Neighbours,
        vault: Option<UnlockedVault>,
        lock: ProfileLock,
        export: PathBuf,
        old: Tree,
        older_copy: Option<Tree>,
    }

    impl Fixture {
        fn new(with_older_copy: bool) -> Self {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("profile");
            let places = Neighbours::of(&dir).unwrap();

            let mut vault = set_up(&dir, PASSWORD);
            store(&mut vault, LEASE);
            let old = tree(&dir);

            let mut source = set_up(&root.path().join("source"), SOURCE_PASSWORD);
            let receipt = store(&mut source, RECEIPT);
            let export = root.path().join("source.export");
            let outcome = source
                .export_to(&export, 1_765_000_000, &[receipt])
                .unwrap();
            assert!(outcome.left_out.is_empty());

            let older_copy = with_older_copy.then(|| {
                let mut older = set_up(&places.safety_copy, PASSWORD);
                store(&mut older, OLDER);
                older.lock();
                tree(&places.safety_copy)
            });
            let lock = ProfileLock::acquire(&dir).unwrap();
            Self {
                _root: root,
                dir,
                places,
                vault: Some(vault),
                lock,
                export,
                old,
                older_copy,
            }
        }

        fn restore(&mut self, script: &mut Script) -> RestoreResult {
            let vault = self.vault.take().unwrap();
            restore(
                vault,
                &self.lock,
                &self.export,
                Secret::Password(SOURCE_PASSWORD),
                &[],
                script,
            )
        }

        fn safety_copy(&self) -> Option<Tree> {
            self.places
                .safety_copy
                .exists()
                .then(|| tree(&self.places.safety_copy))
        }

        /// The vault in use, the safety copy and staging are exactly as before the restore.
        fn assert_unchanged(&self, case: &str) {
            assert_eq!(tree(&self.dir), self.old, "{case}");
            assert_eq!(self.safety_copy(), self.older_copy, "{case}");
            assert!(!self.places.staging.exists(), "{case}");
        }
    }

    pub(crate) fn set_up(dir: &Path, password: &str) -> UnlockedVault {
        fs::create_dir_all(dir).unwrap();
        let pending = begin_setup(
            dir,
            Currency::new("ILS").unwrap(),
            password,
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        let words = pending.recovery_words().join(" ");
        confirm_setup(&pending, &words).unwrap()
    }

    pub(crate) fn store(
        vault: &mut UnlockedVault,
        content: &[u8],
    ) -> rentbook_core::documents::domain::BlobAddress {
        vault.store_parts().1.put(content).unwrap()
    }

    pub(crate) fn tree(dir: &Path) -> Tree {
        fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let relative = path.strip_prefix(root).unwrap().to_owned();
                    found.insert(relative, fs::read(&path).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(dir, dir, &mut found);
        Tree(found)
    }

    pub(crate) fn assert_no_journal(dir: &Path) {
        if !dir.exists() {
            return;
        }
        for name in tree(dir).0.keys() {
            let name = name.to_string_lossy();
            for suffix in ["-journal", "-wal", "-shm"] {
                assert!(!name.ends_with(suffix), "{name} left in {dir:?}");
            }
        }
    }

    pub(crate) fn assert_still_open(vault: &UnlockedVault) {
        vault
            .connection()
            .execute(
                "INSERT INTO settings (key, value) VALUES ('invented_probe', 'still open')",
                [],
            )
            .unwrap();
        let read: String = vault
            .connection()
            .query_row(
                "SELECT value FROM settings WHERE key = 'invented_probe'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(read, "still open");
    }

    /// The steps of a restore that runs to the end.
    fn finished_run(with_older_copy: bool) -> (Vec<Event>, Fixture, Tree) {
        let mut fixture = Fixture::new(with_older_copy);
        let mut script = Script::new(&fixture.places);
        fixture.restore(&mut script).unwrap();
        let restored = script.prepared.unwrap();
        (script.events, fixture, restored)
    }

    pub(crate) fn step_of(events: &[Event], wanted: impl Fn(&Event) -> bool) -> usize {
        events.iter().position(wanted).unwrap()
    }

    #[test]
    fn inv_s28_a_finished_restore_puts_the_export_in_use_and_keeps_the_old_vault() {
        for with_older_copy in [false, true] {
            let (_, fixture, restored) = finished_run(with_older_copy);

            assert_eq!(tree(&fixture.dir), restored);
            assert_eq!(fixture.safety_copy(), Some(fixture.old.clone()));
            assert!(!fixture.places.staging.exists());
            assert_no_journal(&fixture.dir);
            assert_no_journal(&fixture.places.safety_copy);
            let mut vault = unlock_with_password(&fixture.dir, SOURCE_PASSWORD).unwrap();
            let receipt = vault.store_parts().1.put(RECEIPT).unwrap();
            assert_eq!(vault.store_parts().1.read(&receipt).unwrap(), RECEIPT);
        }
    }

    #[test]
    fn inv_s28_a_restore_stopped_after_any_step_leaves_one_whole_vault() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            for stop in 0..events.len() {
                let case = format!("older copy {with_older_copy}, stopped after {stop}");
                let mut fixture = Fixture::new(with_older_copy);
                let mut script = Script {
                    crash_after: Some(stop),
                    ..Script::new(&fixture.places)
                };

                let outcome =
                    panic::catch_unwind(AssertUnwindSafe(|| fixture.restore(&mut script)));
                assert!(
                    outcome.is_err_and(|payload| payload.is::<Crash>()),
                    "{case}"
                );
                remove_leftover_staging(&fixture.dir, &fixture.lock).unwrap();

                let switched = script.events.iter().any(is_last_exchange);
                let in_use = tree(&fixture.dir);
                if switched {
                    assert_eq!(Some(&in_use), script.prepared.as_ref(), "{case}");
                    assert_eq!(fixture.safety_copy(), Some(fixture.old.clone()), "{case}");
                } else {
                    assert_eq!(in_use, fixture.old, "{case}");
                    let safety_copy = fixture.safety_copy();
                    assert!(
                        safety_copy == fixture.older_copy || safety_copy == script.prepared,
                        "{case}"
                    );
                }
                assert!(!fixture.places.staging.exists(), "{case}");
                assert_no_journal(&fixture.dir);
                assert_no_journal(&fixture.places.safety_copy);
                let password = if switched { SOURCE_PASSWORD } else { PASSWORD };
                unlock_with_password(&fixture.dir, password).unwrap();
            }
        }
    }

    #[test]
    fn inv_s28_the_prepared_vault_is_synced_before_any_folder_moves() {
        for with_older_copy in [false, true] {
            let (events, fixture, _) = finished_run(with_older_copy);
            let first_move = step_of(&events, moves_a_folder);
            let checked = step_of(&events, |event| *event == Event::Checked);

            for synced in [
                fixture.places.staging.join(DATABASE_NAME),
                fixture.places.staging.clone(),
                fixture.places.parent.clone(),
            ] {
                let step = step_of(&events, |event| *event == Event::Sync(synced.clone()));
                assert!(checked < step && step < first_move, "{synced:?}");
            }
        }
    }

    #[test]
    fn inv_s28_a_failed_sync_before_the_switch_moves_nothing() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            let first_move = step_of(&events, moves_a_folder);
            let checked = step_of(&events, |event| *event == Event::Checked);
            for step in checked + 1..first_move {
                let case = format!("older copy {with_older_copy}, sync {step} failed");
                let mut fixture = Fixture::new(with_older_copy);
                let mut script = Script::failing(&fixture.places, &[step]);

                let (vault, error) = *fixture.restore(&mut script).unwrap_err();

                assert!(matches!(error, VaultError::Io(_)), "{case}");
                assert!(!script.moved_a_folder(), "{case}");
                fixture.assert_unchanged(&case);
                assert_still_open(&vault);
            }
        }
    }

    #[test]
    fn inv_s28_a_failed_sync_after_the_switch_is_a_finished_restore() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            let last_sync = step_of(&events, is_last_exchange) + 1;
            assert!(matches!(events[last_sync], Event::Sync(_)));
            let mut fixture = Fixture::new(with_older_copy);
            let mut script = Script::failing(&fixture.places, &[last_sync]);

            fixture.restore(&mut script).unwrap();

            assert_eq!(Some(tree(&fixture.dir)), script.prepared);
            assert_eq!(fixture.safety_copy(), Some(fixture.old.clone()));
        }
    }

    #[test]
    fn inv_s30_a_failure_while_staging_changes_nothing() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            for wanted in [Event::Staged, Event::Checked] {
                let case = format!("older copy {with_older_copy}, {wanted:?} failed");
                let step = step_of(&events, |event| *event == wanted);
                let mut fixture = Fixture::new(with_older_copy);
                let mut script = Script::failing(&fixture.places, &[step]);

                let (vault, error) = *fixture.restore(&mut script).unwrap_err();

                assert!(matches!(error, VaultError::Io(_)), "{case}");
                fixture.assert_unchanged(&case);
                assert_still_open(&vault);
            }
        }
    }

    #[test]
    fn inv_s30_a_failed_rename_or_exchange_hands_the_open_vault_back() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            let first_move = step_of(&events, moves_a_folder);
            let last_exchange = step_of(&events, is_last_exchange);
            for (step, event) in events
                .iter()
                .enumerate()
                .take(last_exchange + 1)
                .skip(first_move)
            {
                let case = format!("older copy {with_older_copy}, {event:?} failed");
                let mut fixture = Fixture::new(with_older_copy);
                let mut script = Script::failing(&fixture.places, &[step]);

                let (vault, error) = *fixture.restore(&mut script).unwrap_err();

                assert!(matches!(error, VaultError::Io(_)), "{case}");
                fixture.assert_unchanged(&case);
                assert_still_open(&vault);
            }
        }
    }

    #[test]
    fn inv_s30_a_failed_undo_hands_the_vault_back_and_says_the_safety_copy_may_have_changed() {
        for with_older_copy in [false, true] {
            let (events, _, _) = finished_run(with_older_copy);
            let last_exchange = step_of(&events, is_last_exchange);
            let mut fixture = Fixture::new(with_older_copy);
            let mut script = Script::failing(&fixture.places, &[last_exchange, last_exchange + 1]);

            let (vault, error) = *fixture.restore(&mut script).unwrap_err();

            assert!(matches!(error, VaultError::RestoreUndoFailed));
            assert!(error.to_string().contains("records in use are unchanged"));
            assert!(error.to_string().contains("safety copy may now hold"));
            assert_eq!(tree(&fixture.dir), fixture.old);
            assert_eq!(fixture.safety_copy(), script.prepared);
            if let Some(older_copy) = &fixture.older_copy {
                assert_eq!(&tree(&fixture.places.staging), older_copy);
            }
            assert_still_open(&vault);
        }
    }

    #[test]
    fn inv_s29_failing_to_delete_staging_after_the_switch_is_still_a_finished_restore() {
        let (events, _, _) = finished_run(true);
        let removal = events
            .iter()
            .rposition(|event| matches!(event, Event::Remove(_)))
            .unwrap();
        let mut fixture = Fixture::new(true);
        let mut script = Script::failing(&fixture.places, &[removal]);

        fixture.restore(&mut script).unwrap();

        assert_eq!(Some(tree(&fixture.dir)), script.prepared);
        assert_eq!(
            tree(&fixture.places.staging),
            fixture.older_copy.clone().unwrap()
        );
        remove_leftover_staging(&fixture.dir, &fixture.lock).unwrap();
        assert!(!fixture.places.staging.exists());
        assert_eq!(fixture.safety_copy(), Some(fixture.old.clone()));
    }
}
