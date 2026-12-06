//! Vault lifecycle over one profile directory: two-step setup, unlock by password or recovery
//! words, and lock on request or after inactivity.
//!
//! A vault counts as set up only once its keyfile exists, so the keyfile is always written last.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rand_core::{OsRng, RngCore};
use rentbook_core::shared::Currency;
use rusqlite::Connection;
use zeroize::Zeroizing;

use crate::activity_clock::{ActivityClock, SystemActivityClock};
use crate::database::open_database;
use crate::error::VaultError;
use crate::keyfile::Keyfile;
use crate::keys::{Argon2Params, MasterKey, RecoveryKey};
use crate::migrations::{run_migrations_with, Migration};
use crate::recovery_words::WORD_COUNT;
use crate::settings::{read_installation_currency, write_installation_currency};

const KEYFILE_NAME: &str = "rentbook.keyfile";
const DATABASE_NAME: &str = "rentbook.db";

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

    pub fn installation_currency(&self) -> Currency {
        self.currency
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.conn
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
        let replacement = current.with_new_password(&master, new_password, params)?;
        replacement.open_with_password(new_password)?;
        replacement.write_atomic(&self.dir.join(KEYFILE_NAME))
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

    let temp_db = pending.dir.join(temp_database_name());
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

fn ensure_empty_profile(dir: &Path) -> Result<(), VaultError> {
    if dir.join(KEYFILE_NAME).try_exists()? {
        return Err(VaultError::AlreadySetUp);
    }
    if dir.join(DATABASE_NAME).try_exists()? {
        return Err(VaultError::LeftoverDatabase);
    }
    Ok(())
}

fn words_match(expected: &[String; WORD_COUNT], typed: &str) -> bool {
    let typed = Zeroizing::new(typed.to_lowercase());
    let tokens: Vec<&str> = typed.split_whitespace().collect();
    tokens.len() == WORD_COUNT && tokens.iter().zip(expected).all(|(t, e)| *t == e.as_str())
}

fn temp_database_name() -> String {
    let mut suffix = [0u8; 8];
    OsRng.fill_bytes(&mut suffix);
    let suffix: String = suffix.iter().map(|b| format!("{b:02x}")).collect();
    format!(".{DATABASE_NAME}.setup-tmp-{suffix}")
}

fn build_database(
    path: &Path,
    pending: &PendingSetup,
    extra: &[Migration],
) -> Result<(), VaultError> {
    let mut conn = open_database(path, &pending.master.db_key())?;
    run_migrations_with(&mut conn, extra)?;
    write_installation_currency(&conn, pending.currency)?;
    conn.close().map_err(|(_, error)| error)?;
    Ok(())
}

fn remove_temp_database(path: &Path) {
    let _ = fs::remove_file(path);
    let mut journal = path.as_os_str().to_owned();
    journal.push("-journal");
    let _ = fs::remove_file(journal);
}

fn read_keyfile(dir: &Path) -> Result<Keyfile, VaultError> {
    match fs::read(dir.join(KEYFILE_NAME)) {
        Ok(bytes) => Keyfile::parse(&bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(VaultError::NotSetUp),
        Err(error) => Err(error.into()),
    }
}

fn open_unlocked(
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
    Ok(UnlockedVault::new(
        dir.to_path_buf(),
        master,
        conn,
        currency,
    ))
}
