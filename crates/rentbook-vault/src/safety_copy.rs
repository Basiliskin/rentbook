//! Going back to the safety copy a restore kept, and deleting it.
//!
//! Going back opens the copy with its own secret, checks it, brings it to the current database
//! format, closes it and forces it to disk, then exchanges it with the data folder in one step. A
//! wrong secret changes no byte. A copy that fails its integrity check is refused before any
//! migration runs; SQLite finishing a write that was interrupted is the only change it may see. If
//! a later step fails, the copy may already be in the current format, with the same records, and
//! an older Rentbook may no longer open it. The vault in use is never changed by a failed go back.
//!
//! Documents are not checked one by one: a missing document file shows as missing after the
//! switch, and going back again returns to the vault it came from.

use std::path::Path;

use rusqlite::ErrorCode;

use crate::database::open_database;
use crate::error::VaultError;
use crate::migrations::Migration;
use crate::neighbours::{Neighbours, ProfileLock};
use crate::restore::{
    check_integrity, is_real_folder, prepare, remove_staging, seal, Action, Disk, RealDisk,
    RestoreResult, Secret,
};
use crate::vault::{open_unlocked, read_keyfile, UnlockedVault, DATABASE_NAME};

/// Whether a safety copy is there to go back to. Only looks for its folder; nothing is opened, so
/// a damaged copy never keeps the vault in use from opening.
pub fn has_safety_copy(dir: &Path) -> Result<bool, VaultError> {
    Ok(is_real_folder(&Neighbours::of(dir)?.safety_copy)?)
}

/// Puts the safety copy in use, opened with its own `password`, and keeps the vault in use as the
/// new safety copy. `extra` are the migrations the copy is opened with. Fails like a restore: the
/// vault comes back still open, and the vault in use is unchanged.
pub fn go_back_with_password_with(
    vault: UnlockedVault,
    lock: &ProfileLock,
    password: &str,
    extra: &[Migration],
) -> RestoreResult {
    go_back(
        vault,
        lock,
        Secret::Password(password),
        extra,
        &mut RealDisk,
    )
}

/// [`go_back_with_password_with`], opening the safety copy with its 24 recovery words instead.
pub fn go_back_with_recovery_words_with(
    vault: UnlockedVault,
    lock: &ProfileLock,
    words: &str,
    extra: &[Migration],
) -> RestoreResult {
    go_back(
        vault,
        lock,
        Secret::RecoveryWords(words),
        extra,
        &mut RealDisk,
    )
}

/// Deletes the safety copy, damaged or not, while the vault in use stays open. The copy first
/// leaves its place in one rename, so a delete that stops halfway leaves no partial copy on offer,
/// and the launch clean-up removes the rest.
pub fn delete_safety_copy(vault: &UnlockedVault, lock: &ProfileLock) -> Result<(), VaultError> {
    delete(vault, lock, &mut RealDisk)
}

fn go_back(
    vault: UnlockedVault,
    lock: &ProfileLock,
    secret: Secret<'_>,
    extra: &[Migration],
    disk: &mut impl Disk,
) -> RestoreResult {
    let switched = prepare(&vault, lock).and_then(|places| {
        let copy = open_copy(&places.safety_copy, secret, extra)?;
        seal(copy, &places.parent, disk)?;
        disk.perform(Action::Exchange(vault.dir(), &places.safety_copy))?;
        Ok(places)
    });
    let places = match switched {
        Ok(places) => places,
        Err(error) => return Err(Box::new((vault, error))),
    };
    let locked = vault.lock();
    let _ = disk.perform(Action::Sync(&places.parent));
    Ok(locked)
}

/// Opens the copy and runs `PRAGMA integrity_check` before any migration, then opens it again
/// with the migrations.
fn open_copy(
    copy: &Path,
    secret: Secret<'_>,
    extra: &[Migration],
) -> Result<UnlockedVault, VaultError> {
    if !is_real_folder(copy)? {
        return Err(VaultError::NoSafetyCopy);
    }
    let keyfile = read_keyfile(copy).map_err(|error| match error {
        VaultError::NotSetUp => VaultError::SafetyCopyIncomplete,
        other => other,
    })?;
    let database = copy.join(DATABASE_NAME);
    if !database.try_exists()? {
        return Err(VaultError::SafetyCopyIncomplete);
    }
    let master = secret.open(&keyfile)?;
    let unmigrated = open_database(&database, &master.db_key()).map_err(damaged)?;
    check_integrity(&unmigrated).map_err(damaged)?;
    unmigrated.close().map_err(|(_, error)| error)?;
    open_unlocked(copy, master, extra)
}

fn damaged(error: VaultError) -> VaultError {
    match error {
        VaultError::WrongDatabaseKey | VaultError::IntegrityCheckFailed => {
            VaultError::SafetyCopyDamaged
        }
        VaultError::Sqlite(error)
            if matches!(
                error.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ) =>
        {
            VaultError::SafetyCopyDamaged
        }
        other => other,
    }
}

fn delete(
    vault: &UnlockedVault,
    lock: &ProfileLock,
    disk: &mut impl Disk,
) -> Result<(), VaultError> {
    let places = prepare(vault, lock)?;
    if !is_real_folder(&places.safety_copy)? {
        return Err(VaultError::NoSafetyCopy);
    }
    remove_staging(&places, disk)?;
    disk.perform(Action::Rename(&places.safety_copy, &places.staging))?;
    // The copy is no longer on offer; what is left is removed now or at the next launch.
    let _ = disk.perform(Action::Sync(&places.parent));
    let _ = remove_staging(&places, disk);
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::fs;
    use std::panic::{self, AssertUnwindSafe};
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::restore::remove_leftover_staging;
    use crate::restore::tests::{
        assert_no_journal, assert_still_open, set_up, step_of, store, tree, Crash, Event, Script,
        Tree, LEASE, PASSWORD,
    };
    use crate::vault::unlock_with_password;

    const COPY_PASSWORD: &str = "invented-copy-password-for-tests";
    const DEPOSIT: &[u8] = b"invented deposit receipt kept in the safety copy";

    struct Fixture {
        _root: TempDir,
        dir: PathBuf,
        places: Neighbours,
        vault: Option<UnlockedVault>,
        lock: ProfileLock,
        in_use: Tree,
        copy: Tree,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("profile");
            let places = Neighbours::of(&dir).unwrap();

            let mut vault = set_up(&dir, PASSWORD);
            store(&mut vault, LEASE);
            let mut copy = set_up(&places.safety_copy, COPY_PASSWORD);
            store(&mut copy, DEPOSIT);
            copy.lock();
            let lock = ProfileLock::acquire(&dir).unwrap();
            Self {
                in_use: tree(&dir),
                copy: tree(&places.safety_copy),
                _root: root,
                dir,
                places,
                vault: Some(vault),
                lock,
            }
        }

        fn with_leftover_staging(self) -> Self {
            fs::create_dir_all(self.places.staging.join("blobs")).unwrap();
            fs::write(self.places.staging.join("blobs/invented"), b"left over").unwrap();
            self
        }

        fn script(&self) -> Script {
            Script::watching(&self.places.safety_copy)
        }

        fn go_back(&mut self, script: &mut Script) -> RestoreResult {
            let vault = self.vault.take().unwrap();
            go_back(
                vault,
                &self.lock,
                Secret::Password(COPY_PASSWORD),
                &[],
                script,
            )
        }

        fn delete(&mut self, script: &mut Script) -> Result<(), VaultError> {
            delete(self.vault.as_ref().unwrap(), &self.lock, script)
        }

        fn offered_copy(&self) -> Option<Tree> {
            has_safety_copy(&self.dir)
                .unwrap()
                .then(|| tree(&self.places.safety_copy))
        }
    }

    fn finished_go_back() -> (Vec<Event>, Fixture, Tree) {
        let mut fixture = Fixture::new();
        let mut script = fixture.script();
        fixture.go_back(&mut script).unwrap();
        let prepared = script.prepared.unwrap();
        (script.events, fixture, prepared)
    }

    fn finished_delete(leftover: bool) -> Vec<Event> {
        let mut fixture = Fixture::new();
        if leftover {
            fixture = fixture.with_leftover_staging();
        }
        let mut script = fixture.script();
        fixture.delete(&mut script).unwrap();
        script.events
    }

    fn is_exchange(event: &Event) -> bool {
        matches!(event, Event::Exchange(..))
    }

    #[test]
    fn inv_s28_a_finished_go_back_swaps_the_two_vaults() {
        let (_, fixture, prepared) = finished_go_back();

        assert_eq!(tree(&fixture.dir), prepared);
        assert_eq!(fixture.offered_copy(), Some(fixture.in_use.clone()));
        assert!(!fixture.places.staging.exists());
        assert_no_journal(&fixture.dir);
        assert_no_journal(&fixture.places.safety_copy);
        let mut vault = unlock_with_password(&fixture.dir, COPY_PASSWORD).unwrap();
        let deposit = store(&mut vault, DEPOSIT);
        assert_eq!(vault.store_parts().1.read(&deposit).unwrap(), DEPOSIT);
    }

    #[test]
    fn inv_s28_a_go_back_stopped_after_any_step_leaves_both_vaults_whole() {
        let (events, _, _) = finished_go_back();
        for (stop, event) in events.iter().enumerate() {
            let case = format!("stopped after {stop}: {event:?}");
            let mut fixture = Fixture::new();
            let mut script = fixture.script();
            script.crash_after = Some(stop);

            let outcome = panic::catch_unwind(AssertUnwindSafe(|| fixture.go_back(&mut script)));
            assert!(
                outcome.is_err_and(|payload| payload.is::<Crash>()),
                "{case}"
            );
            remove_leftover_staging(&fixture.dir, &fixture.lock).unwrap();

            let prepared = script.prepared.clone().unwrap();
            let folders = (tree(&fixture.dir), fixture.offered_copy().unwrap());
            let switched = script.events.iter().any(is_exchange);
            if switched {
                assert_eq!(folders, (prepared, fixture.in_use.clone()), "{case}");
            } else {
                assert_eq!(folders, (fixture.in_use.clone(), prepared), "{case}");
            }
            assert_no_journal(&fixture.dir);
            assert_no_journal(&fixture.places.safety_copy);
            let (in_use, copy) = if switched {
                (COPY_PASSWORD, PASSWORD)
            } else {
                (PASSWORD, COPY_PASSWORD)
            };
            unlock_with_password(&fixture.dir, in_use).unwrap();
            unlock_with_password(&fixture.places.safety_copy, copy).unwrap();
        }
    }

    #[test]
    fn inv_s28_the_copy_is_synced_after_it_is_checked_and_before_the_exchange() {
        let (events, fixture, _) = finished_go_back();
        let copy = &fixture.places.safety_copy;
        let step = |synced: &Path| step_of(&events, |event| *event == Event::Sync(synced.into()));

        let order = [
            step_of(&events, |event| *event == Event::Checked),
            step(&copy.join(DATABASE_NAME)),
            step(copy),
            step(&fixture.places.parent),
            step_of(&events, is_exchange),
        ];
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{events:?}");
    }

    #[test]
    fn inv_s28_a_failed_sync_before_the_exchange_switches_nothing() {
        let (events, _, _) = finished_go_back();
        let checked = step_of(&events, |event| *event == Event::Checked);
        let exchange = step_of(&events, is_exchange);
        for (step, event) in events.iter().enumerate().take(exchange).skip(checked + 1) {
            let case = format!("{event:?} failed");
            let mut fixture = Fixture::new();
            let mut script = fixture.script();
            script.fail = vec![step];

            let (vault, error) = *fixture.go_back(&mut script).unwrap_err();

            assert!(matches!(error, VaultError::Io(_)), "{case}");
            assert!(!script.moved_a_folder(), "{case}");
            assert_eq!(tree(&fixture.dir), fixture.in_use, "{case}");
            assert_eq!(fixture.offered_copy(), script.prepared, "{case}");
            assert_still_open(&vault);
        }
    }

    #[test]
    fn inv_s30_a_failed_exchange_hands_the_open_vault_back() {
        let (events, _, _) = finished_go_back();
        let mut fixture = Fixture::new();
        let mut script = fixture.script();
        script.fail = vec![step_of(&events, is_exchange)];

        let (vault, error) = *fixture.go_back(&mut script).unwrap_err();

        assert!(matches!(error, VaultError::Io(_)));
        assert_eq!(tree(&fixture.dir), fixture.in_use);
        assert_eq!(fixture.offered_copy(), script.prepared);
        assert_still_open(&vault);
    }

    #[test]
    fn inv_s28_a_failed_sync_after_the_exchange_is_a_finished_go_back() {
        let (events, _, _) = finished_go_back();
        let last_sync = step_of(&events, is_exchange) + 1;
        assert!(matches!(events[last_sync], Event::Sync(_)));
        let mut fixture = Fixture::new();
        let mut script = fixture.script();
        script.fail = vec![last_sync];

        fixture.go_back(&mut script).unwrap();

        assert_eq!(Some(tree(&fixture.dir)), script.prepared);
        assert_eq!(fixture.offered_copy(), Some(fixture.in_use.clone()));
    }

    #[test]
    fn inv_s31_a_delete_stopped_after_any_step_never_leaves_a_partial_copy_on_offer() {
        for leftover in [false, true] {
            let events = finished_delete(leftover);
            for (stop, event) in events.iter().enumerate() {
                let case = format!("leftover {leftover}, stopped after {event:?}");
                let mut fixture = Fixture::new();
                if leftover {
                    fixture = fixture.with_leftover_staging();
                }
                let mut script = fixture.script();
                script.crash_after = Some(stop);

                let outcome = panic::catch_unwind(AssertUnwindSafe(|| fixture.delete(&mut script)));
                assert!(
                    outcome.is_err_and(|payload| payload.is::<Crash>()),
                    "{case}"
                );
                let offered = fixture.offered_copy();
                assert!(
                    offered.is_none() || offered.as_ref() == Some(&fixture.copy),
                    "{case}"
                );

                remove_leftover_staging(&fixture.dir, &fixture.lock).unwrap();

                assert!(!fixture.places.staging.exists(), "{case}");
                assert_eq!(fixture.offered_copy(), offered, "{case}");
                assert_eq!(tree(&fixture.dir), fixture.in_use, "{case}");
                assert_still_open(fixture.vault.as_ref().unwrap());
            }
        }
    }

    #[test]
    fn inv_s31_a_failed_rename_deletes_nothing() {
        let events = finished_delete(false);
        let mut fixture = Fixture::new();
        let mut script = fixture.script();
        script.fail = vec![step_of(&events, |event| matches!(event, Event::Rename(..)))];

        let error = fixture.delete(&mut script).unwrap_err();

        assert!(matches!(error, VaultError::Io(_)));
        assert_eq!(fixture.offered_copy(), Some(fixture.copy.clone()));
        assert_still_open(fixture.vault.as_ref().unwrap());
    }

    #[test]
    fn inv_s31_a_removal_that_fails_is_finished_by_the_launch_clean_up() {
        let events = finished_delete(false);
        let removal = events
            .iter()
            .rposition(|event| matches!(event, Event::Remove(_)))
            .unwrap();
        let mut fixture = Fixture::new();
        let mut script = fixture.script();
        script.fail = vec![removal];

        fixture.delete(&mut script).unwrap();

        assert_eq!(fixture.offered_copy(), None);
        assert_eq!(tree(&fixture.places.staging), fixture.copy);
        remove_leftover_staging(&fixture.dir, &fixture.lock).unwrap();
        assert!(!fixture.places.staging.exists());
        assert_eq!(tree(&fixture.dir), fixture.in_use);
        assert_still_open(fixture.vault.as_ref().unwrap());
    }
}
