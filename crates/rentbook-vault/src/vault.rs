//! Vault lifecycle over one profile directory: two-step setup, unlock by password or recovery
//! words, and lock on request or after inactivity.
//!
//! A vault counts as set up only once its keyfile exists, so the keyfile is always written last.

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rand_core::{OsRng, RngCore};
use rentbook_core::documents::domain::BlobAddress;
use rentbook_core::shared::Currency;
use rusqlite::backup::Backup;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::activity_clock::{ActivityClock, SystemActivityClock};
use crate::blob_store::{address_to_bytes, Blobs, StoredBlob};
use crate::database::open_database;
use crate::error::VaultError;
use crate::import::import;
use crate::keyfile::{replace_file_with_writer, sync_parent_dir, Keyfile};
use crate::keys::{Argon2Params, MasterKey, RecoveryKey};
use crate::migrations::{max_applied_version, run_migrations_with, Migration};
use crate::recovery_words::WORD_COUNT;
use crate::settings::{
    ensure_installation_id, read_installation_currency, read_installation_id,
    write_installation_currency,
};
use crate::snapshot::{self, SnapshotManifest};

pub(crate) const KEYFILE_NAME: &str = "rentbook.keyfile";
pub(crate) const DATABASE_NAME: &str = "rentbook.db";
const BACKUP_PAGES_PER_STEP: i32 = 256;

pub const DEFAULT_INACTIVITY_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// A setup that exists only in memory until the user proves they saved the recovery words.
pub struct PendingSetup {
    dir: PathBuf,
    currency: Currency,
    master: MasterKey,
    keyfile: Keyfile,
    words: Zeroizing<[String; WORD_COUNT]>,
}

impl PendingSetup {
    /// The words to show the user once; [`confirm_setup`] needs them typed back.
    pub fn recovery_words(&self) -> &[String; WORD_COUNT] {
        &self.words
    }
}

impl fmt::Debug for PendingSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingSetup")
            .field("dir", &self.dir)
            .field("currency", &self.currency)
            .finish_non_exhaustive()
    }
}

/// An open vault. Dropping or locking it closes the database and wipes the keys.
///
/// It cannot be cloned, so no second copy of the master key outlives a lock:
///
/// ```compile_fail,E0277
/// fn needs_clone<T: Clone>() {}
/// needs_clone::<rentbook_vault::UnlockedVault>();
/// ```
///
/// Locking consumes the vault, so the database cannot be used afterwards:
///
/// ```compile_fail,E0382
/// fn query_after_lock(vault: rentbook_vault::UnlockedVault) {
///     let _locked = vault.lock();
///     let _ = vault.connection();
/// }
/// ```
pub struct UnlockedVault {
    dir: PathBuf,
    master: MasterKey,
    conn: Connection,
    currency: Currency,
    clock: Box<dyn ActivityClock>,
    last_activity: Instant,
}

impl UnlockedVault {
    fn new(dir: PathBuf, master: MasterKey, conn: Connection, currency: Currency) -> Self {
        let clock = SystemActivityClock;
        Self {
            dir,
            master,
            conn,
            currency,
            last_activity: clock.now(),
            clock: Box::new(clock),
        }
    }

    /// Replaces the clock the inactivity check reads; the idle timer restarts from its current time.
    pub fn with_clock(mut self, clock: impl ActivityClock + 'static) -> Self {
        self.last_activity = clock.now();
        self.clock = Box::new(clock);
        self
    }

    pub fn record_activity(&mut self) {
        self.last_activity = self.clock.now();
    }

    /// Locks once `timeout` or more has passed since the last recorded activity.
    pub fn lock_if_inactive(self, timeout: Duration) -> LockOutcome {
        let idle = self
            .clock
            .now()
            .saturating_duration_since(self.last_activity);
        if idle >= timeout {
            LockOutcome::Locked(self.lock())
        } else {
            LockOutcome::Unlocked(self)
        }
    }

    /// Closes the database and wipes the master key. The subkeys are never stored, only derived
    /// when needed, so there is nothing else to wipe.
    pub fn lock(self) -> LockedVault {
        let Self {
            dir, master, conn, ..
        } = self;
        let _ = conn.close();
        drop(master);
        LockedVault { dir }
    }

    /// [`lock`](Self::lock), but an error from closing the database is returned, not ignored.
    pub(crate) fn close(self) -> Result<LockedVault, VaultError> {
        let Self {
            dir, master, conn, ..
        } = self;
        drop(master);
        conn.close().map_err(|(_, error)| error)?;
        Ok(LockedVault { dir })
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn installation_currency(&self) -> Currency {
        self.currency
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// The database connection and the document files together, for work that writes both.
    pub fn store_parts(&mut self) -> (&mut Connection, Blobs<'_>) {
        (&mut self.conn, Blobs::new(&self.dir, &self.master))
    }

    /// Re-wraps the master key under `new_password`; the database and the recovery words are untouched.
    ///
    /// The current password is required even though the vault is open, so an unattended session
    /// cannot be taken over. The keyfile is replaced only after the new one has been opened in memory.
    pub fn change_password(
        &mut self,
        current_password: &str,
        new_password: &str,
        params: Argon2Params,
    ) -> Result<(), VaultError> {
        if new_password.is_empty() {
            return Err(VaultError::EmptyPassword);
        }
        let current = read_keyfile(&self.dir)?;
        let master = current.open_with_password(current_password)?;
        self.write_password_wrap(&current, &master, new_password, params)
    }

    fn write_password_wrap(
        &self,
        current: &Keyfile,
        master: &MasterKey,
        new_password: &str,
        params: Argon2Params,
    ) -> Result<(), VaultError> {
        let replacement = current.with_new_password(master, new_password, params)?;
        replacement.open_with_password(new_password)?;
        replacement.write_atomic(&self.dir.join(KEYFILE_NAME))
    }

    /// Writes an encrypted export of the database and the stored files of `documents` to `file`,
    /// replacing any file already there. On an error, `file` is as it was before.
    ///
    /// The header carries the keyfile as it is on disk now, so the export opens with the current
    /// password or the recovery words. `created_at` is unix seconds supplied by the caller.
    ///
    /// A document whose stored file is missing, damaged or unreadable does not stop the export; it
    /// comes back in [`ExportOutcome::left_out`]. An address given twice is exported once.
    pub fn export_to(
        &self,
        file: &Path,
        created_at: i64,
        documents: &[BlobAddress],
    ) -> Result<ExportOutcome, VaultError> {
        self.export_observed(file, created_at, documents, |_| Ok(()))
    }

    /// [`export_to`](Self::export_to), calling `before_copy` after all documents are checked and
    /// before each one is copied; an error from it fails the export there.
    fn export_observed(
        &self,
        file: &Path,
        created_at: i64,
        documents: &[BlobAddress],
        mut before_copy: impl FnMut(&BlobAddress) -> io::Result<()>,
    ) -> Result<ExportOutcome, VaultError> {
        let keyfile = read_keyfile(&self.dir)?;
        let db = self.copy_database()?;
        let blobs = Blobs::new(&self.dir, &self.master);
        let mut seen = HashSet::new();
        let (included, left_out): (Vec<_>, Vec<_>) = documents
            .iter()
            .filter(|address| seen.insert(*address))
            .cloned()
            .partition(|address| blobs.inspect(address) == StoredBlob::Intact);
        let manifest = SnapshotManifest {
            schema_version: max_applied_version(&self.conn)?,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            installation_id: read_installation_id(&self.conn)?,
            created_at,
            db_sha256: Sha256::digest(&db).into(),
            db_size: db.len() as u64,
            blob_addresses: included.iter().map(address_to_bytes).collect(),
        };
        let copies = included.iter().map(|address| {
            before_copy(address)?;
            blobs.read_sealed(address)
        });
        let key = self.master.backup_key();
        replace_file_with_writer(
            file,
            |out| snapshot::write(out, &keyfile, &manifest, &db, &key, copies),
            |_| Ok(()),
        )?;
        // The complete export is in place by now, and some external and network disks cannot sync
        // a folder, so a failure here is not a failed export.
        let _ = sync_parent_dir(file);
        Ok(ExportOutcome { left_out })
    }

    /// Copies the live database with SQLite's online backup API, so a concurrent write cannot tear
    /// a page. The copy stays SQLCipher-encrypted under the same `db` key.
    fn copy_database(&self) -> Result<Vec<u8>, VaultError> {
        let temp = TempDatabase(self.dir.join(temp_database_name("export")));
        let mut copy = open_database(&temp.0, &self.master.db_key())?;
        Backup::new(&self.conn, &mut copy)?.run_to_completion(
            BACKUP_PAGES_PER_STEP,
            Duration::ZERO,
            None,
        )?;
        copy.close().map_err(|(_, error)| error)?;
        Ok(fs::read(&temp.0)?)
    }
}

impl fmt::Debug for UnlockedVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnlockedVault")
            .field("master", &self.master)
            .field("currency", &self.currency)
            .finish_non_exhaustive()
    }
}

/// The result of a finished [`UnlockedVault::export_to`].
#[must_use = "documents that were left out of the export must be reported"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOutcome {
    /// Documents whose stored file could not be exported, in the order they were given.
    pub left_out: Vec<BlobAddress>,
}

/// A vault with no key in memory and no open database. Only unlocking again gets back in:
///
/// ```compile_fail,E0599
/// fn query_locked(vault: &rentbook_vault::LockedVault) {
///     let _ = vault.connection();
/// }
/// ```
#[derive(Debug)]
pub struct LockedVault {
    dir: PathBuf,
}

impl LockedVault {
    /// The profile folder to pass to [`unlock_with_password`] or [`unlock_with_recovery_words`].
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[derive(Debug)]
pub enum LockOutcome {
    Unlocked(UnlockedVault),
    Locked(LockedVault),
}

/// A vault opened with the recovery words, waiting for a new password. Only
/// [`recover_with_words_with`] makes one, so a vault opened with the password cannot set a new
/// password without the current one:
///
/// ```compile_fail,E0599
/// fn reset_after_password_unlock(dir: &std::path::Path) {
///     let vault = rentbook_vault::unlock_with_password_with(dir, "invented", &[]).unwrap();
///     let _ = vault.set_new_password("invented-new", rentbook_vault::Argon2Params::default());
/// }
/// ```
///
/// The database stays out of reach until a new password is set:
///
/// ```compile_fail,E0599
/// fn query_before_reset(vault: &rentbook_vault::RecoveredVault) {
///     let _ = vault.connection();
/// }
/// ```
#[derive(Debug)]
pub struct RecoveredVault {
    vault: Box<UnlockedVault>,
}

impl RecoveredVault {
    /// Re-wraps the master key under `new_password` and hands back the open vault. The recovery
    /// words and the database are untouched.
    ///
    /// On failure the keyfile is unchanged and the recovered vault comes back with the error, so
    /// the words need not be typed again.
    pub fn set_new_password(
        self,
        new_password: &str,
        params: Argon2Params,
    ) -> Result<UnlockedVault, (Self, VaultError)> {
        match self.replace_password_wrap(new_password, params) {
            Ok(()) => Ok(*self.vault),
            Err(error) => Err((self, error)),
        }
    }

    fn replace_password_wrap(
        &self,
        new_password: &str,
        params: Argon2Params,
    ) -> Result<(), VaultError> {
        if new_password.is_empty() {
            return Err(VaultError::EmptyPassword);
        }
        let current = read_keyfile(&self.vault.dir)?;
        self.vault
            .write_password_wrap(&current, &self.vault.master, new_password, params)
    }

    /// Replaces the clock the inactivity check reads; the idle timer restarts from its current time.
    pub fn with_clock(self, clock: impl ActivityClock + 'static) -> Self {
        Self {
            vault: Box::new(self.vault.with_clock(clock)),
        }
    }

    pub fn record_activity(&mut self) {
        self.vault.record_activity();
    }

    /// Locks once `timeout` or more has passed since the last recorded activity.
    pub fn lock_if_inactive(self, timeout: Duration) -> RecoveredLockOutcome {
        match self.vault.lock_if_inactive(timeout) {
            LockOutcome::Unlocked(vault) => RecoveredLockOutcome::Recovered(Self {
                vault: Box::new(vault),
            }),
            LockOutcome::Locked(locked) => RecoveredLockOutcome::Locked(locked),
        }
    }

    /// Closes the database and wipes the master key without changing the password.
    pub fn lock(self) -> LockedVault {
        self.vault.lock()
    }
}

#[derive(Debug)]
pub enum RecoveredLockOutcome {
    Recovered(RecoveredVault),
    Locked(LockedVault),
}

/// Generates the keys and recovery words in memory. Writes nothing.
pub fn begin_setup(
    dir: &Path,
    currency: Currency,
    password: &str,
    params: Argon2Params,
) -> Result<PendingSetup, VaultError> {
    ensure_empty_profile(dir)?;
    if password.is_empty() {
        return Err(VaultError::EmptyPassword);
    }
    let master = MasterKey::generate();
    let recovery_key = RecoveryKey::generate();
    let keyfile = Keyfile::seal(&master, password, &recovery_key, params)?;
    Ok(PendingSetup {
        dir: dir.to_path_buf(),
        currency,
        master,
        keyfile,
        words: recovery_key.to_words(),
    })
}

/// Finishes setup once all 24 words are typed back (case and spacing ignored).
///
/// The database is built under a temporary name and renamed into place, then the keyfile is
/// written. An interruption leaves at most a dot-prefixed temporary file, or a database without a
/// keyfile, which the next setup refuses with [`VaultError::LeftoverDatabase`] rather than delete.
///
/// Runs the vault's own migrations only. Once any extra migrations are applied, unlocking with
/// [`unlock_with_password`] or [`unlock_with_recovery_words`] fails with
/// [`VaultError::SchemaTooNew`]; use [`confirm_setup_with`] to apply them at setup.
pub fn confirm_setup(
    pending: &PendingSetup,
    typed_words: &str,
) -> Result<UnlockedVault, VaultError> {
    confirm_setup_with(pending, typed_words, &[])
}

/// [`confirm_setup`], also applying `extra` after the vault's own migrations.
pub fn confirm_setup_with(
    pending: &PendingSetup,
    typed_words: &str,
    extra: &[Migration],
) -> Result<UnlockedVault, VaultError> {
    if !words_match(&pending.words, typed_words) {
        return Err(VaultError::NotConfirmed);
    }
    ensure_empty_profile(&pending.dir)?;

    let temp_db = pending.dir.join(temp_database_name("setup"));
    if let Err(error) = build_database(&temp_db, pending, extra) {
        remove_temp_database(&temp_db);
        return Err(error);
    }
    let db_path = pending.dir.join(DATABASE_NAME);
    if let Err(error) = fs::rename(&temp_db, &db_path) {
        remove_temp_database(&temp_db);
        return Err(error.into());
    }
    let conn = open_database(&db_path, &pending.master.db_key())?;
    pending
        .keyfile
        .write_atomic(&pending.dir.join(KEYFILE_NAME))?;
    Ok(UnlockedVault::new(
        pending.dir.clone(),
        pending.master.clone_secret(),
        conn,
        pending.currency,
    ))
}

/// Unwraps the master key before touching the database, so a wrong password changes nothing.
///
/// Runs the vault's own migrations only, so it fails with [`VaultError::SchemaTooNew`] on a
/// vault with extra migrations applied; use [`unlock_with_password_with`] for those.
pub fn unlock_with_password(dir: &Path, password: &str) -> Result<UnlockedVault, VaultError> {
    unlock_with_password_with(dir, password, &[])
}

/// [`unlock_with_password`], also applying `extra` after the vault's own migrations.
pub fn unlock_with_password_with(
    dir: &Path,
    password: &str,
    extra: &[Migration],
) -> Result<UnlockedVault, VaultError> {
    let keyfile = read_keyfile(dir)?;
    let master = keyfile.open_with_password(password)?;
    open_unlocked(dir, master, extra)
}

/// Needs only the 24 words, in any letter case and with any spacing.
///
/// Runs the vault's own migrations only, so it fails with [`VaultError::SchemaTooNew`] on a
/// vault with extra migrations applied; use [`unlock_with_recovery_words_with`] for those.
pub fn unlock_with_recovery_words(dir: &Path, words: &str) -> Result<UnlockedVault, VaultError> {
    unlock_with_recovery_words_with(dir, words, &[])
}

/// [`unlock_with_recovery_words`], also applying `extra` after the vault's own migrations.
pub fn unlock_with_recovery_words_with(
    dir: &Path,
    words: &str,
    extra: &[Migration],
) -> Result<UnlockedVault, VaultError> {
    let keyfile = read_keyfile(dir)?;
    let recovery_key = RecoveryKey::from_words(words)?;
    let master = keyfile.open_with_recovery_key(&recovery_key)?;
    open_unlocked(dir, master, extra)
}

/// [`unlock_with_recovery_words_with`] for someone who forgot the password: the vault it opens
/// only allows setting a new password, locking, or waiting to be auto-locked.
pub fn recover_with_words_with(
    dir: &Path,
    words: &str,
    extra: &[Migration],
) -> Result<RecoveredVault, VaultError> {
    unlock_with_recovery_words_with(dir, words, extra).map(|vault| RecoveredVault {
        vault: Box::new(vault),
    })
}

/// Restores an export into an empty profile folder, opening it with the password it was exported
/// under. A later password change on the source vault does not affect the export.
///
/// The restored profile gets the export's keyfile and database unchanged, so it then opens with
/// [`unlock_with_password`] or [`unlock_with_recovery_words`]. Every check runs before anything is
/// written: a wrong password, a damaged file, a newer schema or a folder that already holds a
/// vault leaves the folder as it was, and a missing folder is created only on success.
///
/// Documents in the export are restored too. One already stored is kept if it opens and replaced
/// if it does not. A failed write takes back everything the import added.
pub fn import_with_password(dir: &Path, file: &Path, password: &str) -> Result<(), VaultError> {
    import_with_password_with(dir, file, password, &[])
}

/// [`import_with_password`], accepting exports whose schema includes `extra`.
pub fn import_with_password_with(
    dir: &Path,
    file: &Path,
    password: &str,
    extra: &[Migration],
) -> Result<(), VaultError> {
    import(dir, file, extra, |keyfile| {
        keyfile.open_with_password(password)
    })
}

/// [`import_with_password`], opening the export with the 24 recovery words instead.
pub fn import_with_recovery_words(dir: &Path, file: &Path, words: &str) -> Result<(), VaultError> {
    import_with_recovery_words_with(dir, file, words, &[])
}

/// [`import_with_recovery_words`], accepting exports whose schema includes `extra`.
pub fn import_with_recovery_words_with(
    dir: &Path,
    file: &Path,
    words: &str,
    extra: &[Migration],
) -> Result<(), VaultError> {
    import(dir, file, extra, |keyfile| {
        keyfile.open_with_recovery_key(&RecoveryKey::from_words(words)?)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileState {
    Empty,
    SetUp,
}

/// Whether a profile folder needs setup or unlock, judged by which files are present.
///
/// - [`ProfileState::SetUp`] once the keyfile exists, even if the database is missing.
/// - [`ProfileState::Empty`] when neither file exists, or the folder itself does not; leftover
///   dot-prefixed temporary files are ignored.
/// - [`VaultError::LeftoverDatabase`] when only the database exists, left by an interrupted setup
///   or import.
///
/// Reads no file contents and creates nothing.
pub fn profile_state(dir: &Path) -> Result<ProfileState, VaultError> {
    if dir.join(KEYFILE_NAME).try_exists()? {
        return Ok(ProfileState::SetUp);
    }
    if dir.join(DATABASE_NAME).try_exists()? {
        return Err(VaultError::LeftoverDatabase);
    }
    Ok(ProfileState::Empty)
}

pub(crate) fn ensure_empty_profile(dir: &Path) -> Result<(), VaultError> {
    match profile_state(dir)? {
        ProfileState::Empty => Ok(()),
        ProfileState::SetUp => Err(VaultError::AlreadySetUp),
    }
}

fn words_match(expected: &[String; WORD_COUNT], typed: &str) -> bool {
    let typed = Zeroizing::new(typed.to_lowercase());
    let tokens: Vec<&str> = typed.split_whitespace().collect();
    tokens.len() == WORD_COUNT && tokens.iter().zip(expected).all(|(t, e)| *t == e.as_str())
}

fn temp_database_name(purpose: &str) -> String {
    temp_name(DATABASE_NAME, purpose)
}

pub(crate) fn temp_name(stem: &str, purpose: &str) -> String {
    let mut suffix = [0u8; 8];
    OsRng.fill_bytes(&mut suffix);
    let suffix: String = suffix.iter().map(|b| format!("{b:02x}")).collect();
    format!(".{stem}.{purpose}-tmp-{suffix}")
}

fn build_database(
    path: &Path,
    pending: &PendingSetup,
    extra: &[Migration],
) -> Result<(), VaultError> {
    let mut conn = open_database(path, &pending.master.db_key())?;
    run_migrations_with(&mut conn, extra)?;
    write_installation_currency(&conn, pending.currency)?;
    ensure_installation_id(&conn)?;
    conn.close().map_err(|(_, error)| error)?;
    Ok(())
}

fn remove_temp_database(path: &Path) {
    let _ = fs::remove_file(path);
    let mut journal = path.as_os_str().to_owned();
    journal.push("-journal");
    let _ = fs::remove_file(journal);
}

/// Removes a temporary database and its rollback journal when dropped, on success and on error.
struct TempDatabase(PathBuf);

impl Drop for TempDatabase {
    fn drop(&mut self) {
        remove_temp_database(&self.0);
    }
}

pub(crate) fn read_keyfile(dir: &Path) -> Result<Keyfile, VaultError> {
    match fs::read(dir.join(KEYFILE_NAME)) {
        Ok(bytes) => Keyfile::parse(&bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(VaultError::NotSetUp),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn open_unlocked(
    dir: &Path,
    master: MasterKey,
    extra: &[Migration],
) -> Result<UnlockedVault, VaultError> {
    let db_path = dir.join(DATABASE_NAME);
    if !db_path.try_exists()? {
        return Err(VaultError::MissingDatabase);
    }
    let mut conn = open_database(&db_path, &master.db_key())?;
    run_migrations_with(&mut conn, extra)?;
    let currency = read_installation_currency(&conn)?;
    ensure_installation_id(&conn)?;
    read_installation_id(&conn)?;
    Ok(UnlockedVault::new(
        dir.to_path_buf(),
        master,
        conn,
        currency,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_store::in_flight;
    use crate::keys::derive_password_kek;
    use crate::snapshot::{open_body, parse_header, FormatVersion};
    use rusqlite::params;
    use tempfile::TempDir;

    const PASSWORD: &str = "invented-password-for-tests";
    const NEW_PASSWORD: &str = "invented-new-password-for-tests";
    const MARKER: &str = "invented-probe-marker-0123456789-abcdefghijklmnop";
    const CREATED_AT: i64 = 1_765_000_000;

    struct Fixture {
        profile: TempDir,
        out: TempDir,
        vault: UnlockedVault,
        words: String,
    }

    impl Fixture {
        fn export_path(&self) -> PathBuf {
            self.out.path().join("rentbook.export")
        }

        fn export(&self) -> Vec<u8> {
            let outcome = self
                .vault
                .export_to(&self.export_path(), CREATED_AT, &[])
                .unwrap();
            assert!(outcome.left_out.is_empty());
            fs::read(self.export_path()).unwrap()
        }

        fn store(&mut self, contents: &[&[u8]]) -> Vec<BlobAddress> {
            let (_, blobs) = self.vault.store_parts();
            contents.iter().map(|c| blobs.put(c).unwrap()).collect()
        }

        fn stored_file(&self, address: &BlobAddress) -> PathBuf {
            self.profile.path().join("blobs").join(address.as_str())
        }

        fn write_probe(&self) {
            self.vault
                .connection()
                .execute(
                    "INSERT INTO settings (key, value) VALUES ('invented_probe', ?1)",
                    params![MARKER],
                )
                .unwrap();
        }
    }

    fn set_up_with(extra: &[Migration]) -> Fixture {
        let profile = tempfile::tempdir().unwrap();
        let currency = Currency::new("ILS").unwrap();
        let pending = begin_setup(
            profile.path(),
            currency,
            PASSWORD,
            Argon2Params::insecure_for_tests(),
        )
        .unwrap();
        let words = pending.recovery_words().join(" ");
        let vault = confirm_setup_with(&pending, &words, extra).unwrap();
        Fixture {
            profile,
            out: tempfile::tempdir().unwrap(),
            vault,
            words,
        }
    }

    fn set_up() -> Fixture {
        set_up_with(&[])
    }

    fn opened(fixture: &Fixture, bytes: &[u8]) -> (SnapshotManifest, Zeroizing<Vec<u8>>) {
        open_body(bytes, &fixture.vault.master.backup_key()).unwrap()
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn inv_s13_export_writes_parseable_snapshot() {
        let fixture = set_up();
        let bytes = fixture.export();

        let (header_keyfile, version) = parse_header(&bytes).unwrap();
        assert_eq!(version, FormatVersion::WithDocuments);
        assert_eq!(
            header_keyfile,
            read_keyfile(fixture.profile.path()).unwrap()
        );
        let (manifest, db) = opened(&fixture, &bytes);

        let conn = fixture.vault.connection();
        let max_version: i64 = conn
            .query_row("SELECT max(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        let stored_id: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'installation_id'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(manifest.schema_version, max_version);
        assert_eq!(manifest.app_version, "0.1.0");
        assert_eq!(manifest.installation_id, stored_id);
        assert_eq!(manifest.created_at, CREATED_AT);
        assert_eq!(manifest.db_size, db.len() as u64);
        assert_eq!(manifest.db_sha256, <[u8; 32]>::from(Sha256::digest(&*db)));
        assert!(manifest.blob_addresses.is_empty());
    }

    #[test]
    fn inv_s13_manifest_counts_caller_migrations() {
        let extra = [Migration::new(
            2,
            "CREATE TABLE invented_extra (id INTEGER);",
        )];
        let fixture = set_up_with(&extra);

        let (manifest, _) = opened(&fixture, &fixture.export());

        assert_eq!(manifest.schema_version, 2);
    }

    #[test]
    fn inv_s13_export_after_password_change_carries_the_current_wraps() {
        let mut fixture = set_up();
        fixture
            .vault
            .change_password(PASSWORD, NEW_PASSWORD, Argon2Params::insecure_for_tests())
            .unwrap();

        let bytes = fixture.export();

        let keyfile_on_disk = fs::read(fixture.profile.path().join(KEYFILE_NAME)).unwrap();
        assert_eq!(&bytes[6..178], &keyfile_on_disk[6..178]);
        let (header_keyfile, _) = parse_header(&bytes).unwrap();
        let master = header_keyfile.open_with_password(NEW_PASSWORD).unwrap();
        assert_eq!(master.as_bytes(), fixture.vault.master.as_bytes());
        assert!(matches!(
            header_keyfile.open_with_password(PASSWORD),
            Err(VaultError::WrongPassword)
        ));
    }

    #[test]
    fn inv_s13_db_copy_needs_db_key() {
        let fixture = set_up();
        fixture.write_probe();

        let (_, db) = opened(&fixture, &fixture.export());

        assert!(!db.starts_with(b"SQLite format 3\0"));
        let copy_path = fixture.out.path().join("copy.db");
        fs::write(&copy_path, &*db).unwrap();
        let copy = open_database(&copy_path, &fixture.vault.master.db_key()).unwrap();
        let probe: String = copy
            .query_row(
                "SELECT value FROM settings WHERE key = 'invented_probe'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(probe, MARKER);
        drop(copy);
        assert!(matches!(
            open_database(&copy_path, &MasterKey::generate().db_key()),
            Err(VaultError::WrongDatabaseKey)
        ));
    }

    #[test]
    fn inv_s13_export_holds_no_plaintext_secret() {
        let fixture = set_up();
        fixture.write_probe();
        let bytes = fixture.export();

        let keyfile = read_keyfile(fixture.profile.path()).unwrap();
        let password_kek =
            derive_password_kek(PASSWORD, keyfile.salt(), &keyfile.argon2_params()).unwrap();
        let recovery_key = RecoveryKey::from_words(&fixture.words).unwrap();
        let master = &fixture.vault.master;
        let (db, blobs, backup) = (master.db_key(), master.blobs_key(), master.backup_key());
        let secrets: [(&str, &[u8]); 9] = [
            ("master key", master.as_bytes()),
            ("password KEK", password_kek.as_bytes()),
            ("recovery key", recovery_key.as_bytes()),
            ("db subkey", db.as_bytes()),
            ("blobs subkey", blobs.as_bytes()),
            ("backup subkey", backup.as_bytes()),
            ("password", PASSWORD.as_bytes()),
            ("recovery phrase", fixture.words.as_bytes()),
            ("probe row", MARKER.as_bytes()),
        ];
        for (name, secret) in secrets {
            assert!(!contains(&bytes, secret), "export contains the {name}");
        }
        // Word pairs, not single words: a three-letter word can turn up by chance in the ciphertext.
        let words: Vec<&str> = fixture.words.split(' ').collect();
        for pair in words.windows(2) {
            let pair = pair.join(" ");
            assert!(
                !contains(&bytes, pair.as_bytes()),
                "export contains {pair:?}"
            );
        }
    }

    #[test]
    fn inv_s13_second_export_to_the_same_path_replaces_the_first() {
        let fixture = set_up();
        let first = fixture.export();
        fixture.write_probe();

        let second = fixture.export();

        assert_ne!(first, second);
        let (manifest, db) = opened(&fixture, &second);
        assert_eq!(manifest.db_size, db.len() as u64);
        assert_eq!(entries(fixture.out.path()), ["rentbook.export"]);
    }

    #[test]
    fn inv_s22_a_listed_document_that_fails_after_the_check_fails_the_export() {
        type Harm = fn(&Path) -> io::Result<()>;
        let damage: Harm = |path| {
            let mut bytes = fs::read(path)?;
            *bytes.last_mut().unwrap() ^= 0x01;
            fs::write(path, bytes)
        };
        let delete: Harm = |path| fs::remove_file(path);
        for (harm, expected) in [
            (damage, VaultError::BlobTampered),
            (delete, VaultError::BlobMissing),
        ] {
            for already_there in [Some(b"older export".as_slice()), None] {
                let mut fixture = set_up();
                let addresses = fixture.store(&[b"invented lease", b"invented receipt"]);
                let target = fixture.export_path();
                if let Some(bytes) = already_there {
                    fs::write(&target, bytes).unwrap();
                }
                let last = fixture.stored_file(&addresses[1]);
                let mut harmed = false;

                let result = fixture
                    .vault
                    .export_observed(&target, CREATED_AT, &addresses, |_| {
                        if std::mem::replace(&mut harmed, true) {
                            return Ok(());
                        }
                        harm(&last)
                    });

                let error = result.unwrap_err();
                assert_eq!(error.to_string(), expected.to_string());
                assert_eq!(fs::read(&target).ok().as_deref(), already_there);
                assert_eq!(
                    entries(fixture.out.path()).len(),
                    usize::from(already_there.is_some())
                );
            }
        }
    }

    #[test]
    fn inv_s13_a_failure_partway_through_the_documents_keeps_the_older_export() {
        let mut fixture = set_up();
        let first = vec![7; 40_000];
        let addresses = fixture.store(&[&first, b"invented receipt"]);
        let target = fixture.export_path();
        fs::write(&target, b"older export").unwrap();
        let out = fixture.out.path().to_path_buf();
        let mut written = Vec::new();

        let result = fixture
            .vault
            .export_observed(&target, CREATED_AT, &addresses, |_| {
                let names = entries(&out);
                let temp = names.iter().find(|name| name.starts_with('.')).unwrap();
                written.push(fs::metadata(out.join(temp))?.len());
                match written.len() {
                    2 => Err(io::Error::other("simulated full disk")),
                    _ => Ok(()),
                }
            });

        assert!(matches!(result, Err(VaultError::Io(_))));
        assert!(
            written[1] - written[0] > first.len() as u64,
            "the first document was not on disk before the second was read"
        );
        assert_eq!(fs::read(&target).unwrap(), b"older export");
        assert_eq!(entries(&out), ["rentbook.export"]);
        assert_eq!(
            entries(fixture.profile.path()),
            ["blobs", DATABASE_NAME, KEYFILE_NAME]
        );
    }

    #[test]
    fn inv_s23_export_holds_one_document_at_a_time() {
        let mut fixture = set_up();
        let large = vec![7; 40_000];
        let addresses = fixture.store(&[b"invented lease", &large, b"invented note", b"4"]);
        let largest = fs::metadata(fixture.stored_file(&addresses[1]))
            .unwrap()
            .len();
        let mut held_between_passes = None;
        in_flight::reset_peak();

        let outcome = fixture
            .vault
            .export_observed(&fixture.export_path(), CREATED_AT, &addresses, |_| {
                held_between_passes.get_or_insert_with(|| {
                    let checked = in_flight::peak();
                    in_flight::reset_peak();
                    (checked, in_flight::peak())
                });
                Ok(())
            })
            .unwrap();

        assert!(outcome.left_out.is_empty());
        assert_eq!(held_between_passes, Some((largest as usize, 0)));
        assert_eq!(in_flight::peak(), largest as usize);
    }

    #[cfg(unix)]
    #[test]
    fn inv_s13_a_folder_that_cannot_be_synced_does_not_fail_a_finished_export() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = set_up();
        let set_mode = |mode| {
            fs::set_permissions(fixture.out.path(), fs::Permissions::from_mode(mode)).unwrap();
        };
        set_mode(0o300);
        let result = fixture
            .vault
            .export_to(&fixture.export_path(), CREATED_AT, &[]);
        set_mode(0o700);

        assert!(result.unwrap().left_out.is_empty());
        opened(&fixture, &fs::read(fixture.export_path()).unwrap());
        assert_eq!(entries(fixture.out.path()), ["rentbook.export"]);
    }

    #[test]
    fn inv_s14_import_restores_the_exported_database_and_keyfile_unchanged() {
        let fixture = set_up();
        fixture.write_probe();
        let bytes = fixture.export();
        let target = fixture.out.path().join("restored");

        import_with_password(&target, &fixture.export_path(), PASSWORD).unwrap();

        let (_, db) = opened(&fixture, &bytes);
        assert_eq!(fs::read(target.join(DATABASE_NAME)).unwrap(), *db);
        let (header_keyfile, _) = parse_header(&bytes).unwrap();
        assert_eq!(read_keyfile(&target).unwrap(), header_keyfile);
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}
