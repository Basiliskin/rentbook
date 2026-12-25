use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rentbook_core::application::{AppError, UnitOfWorkTransaction};
use rentbook_core::billing::application::post_due_rent;
use rentbook_core::documents::application::DocumentFilter;
use rentbook_core::documents::domain::{BlobAddress, Document};
use rentbook_core::leasing::application::{
    activate_due_leases, LeaseRepository, RepositoryLeaseTerms,
};
use rentbook_core::leasing::domain::LeasingEvent;
use rentbook_core::shared::{Clock, Currency, LeaseId};
use rentbook_store::SqliteUnitOfWork;
use rentbook_vault::{
    ActivityClock, Argon2Params, Blobs, LockOutcome, PendingSetup, ProfileLock, ProfileState,
    RecoveredLockOutcome, RecoveredVault, RestoreResult, SystemActivityClock, UnlockedVault,
    VaultError,
};
use serde::Serialize;
use time::Date;

use crate::clock::LocalDateClock;
use crate::error::CommandError;

/// The installation currencies the app offers at setup.
pub const SUPPORTED_CURRENCIES: [&str; 3] = ["ILS", "USD", "EUR"];

enum SessionState {
    NoProfile,
    PendingSetup(Box<PendingSetup>),
    Locked,
    Recovered(RecoveredVault),
    Unlocked(UnlockedVault),
}

/// The screen the webview should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    NeedsSetup,
    PendingSetup,
    Locked,
    Recovered,
    Unlocked,
}

/// What opening the vault reports besides success. A failed lease activation or rent posting
/// never keeps the vault closed; it comes back here as a message to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub activation_warning: Option<String>,
}

const ACTIVATION_WARNING: &str =
    "Leases due to start could not be marked active. Your records are open; lock and unlock to try again.";

const POSTING_WARNING: &str = "Rent could not be posted; use Post rent on the Leases page.";

/// Whether this session alone may work on the data folder and the places beside it.
enum Ownership {
    /// The session was made with [`Session::new`] and never asked.
    NotAsked,
    Owned(ProfileLock),
    /// Another running copy of Rentbook holds the lock.
    InUse,
    /// The lock file could not be used, for a reason other than another copy holding it.
    Unknown,
}

const NO_PROFILE_LOCK: &str = "restoring and the safety copy are not available because Rentbook \
    could not lock its data folder; close Rentbook and open it again";

struct SharedClock(Arc<dyn ActivityClock>);

impl ActivityClock for SharedClock {
    fn now(&self) -> Instant {
        self.0.now()
    }
}

/// The app's one vault session. Keys, passwords and the database never leave it.
pub struct Session {
    state: Mutex<SessionState>,
    dir: PathBuf,
    params: Argon2Params,
    timeout: Duration,
    clock: Arc<dyn ActivityClock>,
    date_clock: Box<dyn Clock + Send + Sync>,
    ownership: Ownership,
}

impl Session {
    /// A session that takes no lock and leaves the places beside `dir` alone, so it cannot
    /// restore or use the safety copy.
    pub fn new(dir: PathBuf, params: Argon2Params, timeout: Duration) -> Self {
        Self {
            state: Mutex::new(SessionState::NoProfile),
            dir,
            params,
            timeout,
            clock: Arc::new(SystemActivityClock),
            date_clock: Box::new(LocalDateClock::new()),
            ownership: Ownership::NotAsked,
        }
    }

    /// The app's session: takes the lock beside `dir`, then removes what an interrupted restore
    /// left there. If another running copy holds the lock, every way into the vault is refused.
    pub fn start(dir: PathBuf, params: Argon2Params, timeout: Duration) -> Self {
        let ownership = match ProfileLock::acquire(&dir) {
            Ok(lock) => {
                if let Err(error) = rentbook_vault::remove_leftover_staging(&dir, &lock) {
                    eprintln!("rentbook: leftover restore files could not be removed: {error}");
                }
                Ownership::Owned(lock)
            }
            Err(VaultError::ProfileInUse) => Ownership::InUse,
            Err(error) => {
                eprintln!("rentbook: the profile lock could not be taken: {error}");
                Ownership::Unknown
            }
        };
        Self {
            ownership,
            ..Self::new(dir, params, timeout)
        }
    }

    /// Replaces the clock that says what day it is for lease activation and data commands.
    pub fn with_date_clock(mut self, clock: impl Clock + Send + Sync + 'static) -> Self {
        self.date_clock = Box::new(clock);
        self
    }

    /// Replaces the clock every vault opened from now on reads for its inactivity check.
    pub fn with_clock(mut self, clock: impl ActivityClock + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    pub fn session_state(&self) -> Result<SessionStatus, CommandError> {
        self.ensure_not_in_use()?;
        match &*self.state() {
            SessionState::PendingSetup(_) => Ok(SessionStatus::PendingSetup),
            SessionState::Recovered(_) => Ok(SessionStatus::Recovered),
            SessionState::Unlocked(_) => Ok(SessionStatus::Unlocked),
            SessionState::NoProfile | SessionState::Locked => {
                match rentbook_vault::profile_state(&self.dir)? {
                    ProfileState::Empty => Ok(SessionStatus::NeedsSetup),
                    ProfileState::SetUp => Ok(SessionStatus::Locked),
                }
            }
        }
    }

    /// Starts setup and returns the 24 recovery words, the only time they are shown. Nothing is
    /// written until [`Session::confirm_setup`] gets them back.
    pub fn begin_setup(&self, currency: &str, password: &str) -> Result<Vec<String>, CommandError> {
        self.ensure_not_in_use()?;
        let currency = supported_currency(currency)?;
        let mut state = self.state();
        if matches!(
            *state,
            SessionState::Unlocked(_) | SessionState::Recovered(_)
        ) {
            return Err(CommandError::wrong_state(
                "lock the vault before setting up",
            ));
        }
        let pending = rentbook_vault::begin_setup(&self.dir, currency, password, self.params)?;
        let words = pending.recovery_words().to_vec();
        *state = SessionState::PendingSetup(Box::new(pending));
        Ok(words)
    }

    /// Activates due leases even on the empty database, so every way into Unlocked activates.
    pub fn confirm_setup(&self, typed_words: &str) -> Result<Opened, CommandError> {
        self.ensure_not_in_use()?;
        let mut state = self.state();
        let SessionState::PendingSetup(pending) = &*state else {
            return Err(CommandError::wrong_state("setup has not been started"));
        };
        let vault =
            rentbook_vault::confirm_setup_with(pending, typed_words, rentbook_store::migrations())?;
        Ok(self.open(&mut state, self.attach_clock(vault)))
    }

    pub fn unlock_with_password(&self, password: &str) -> Result<Opened, CommandError> {
        self.ensure_not_in_use()?;
        let mut state = self.state();
        ensure_closed(&state)?;
        let vault = rentbook_vault::unlock_with_password_with(
            &self.dir,
            password,
            rentbook_store::migrations(),
        )?;
        Ok(self.open(&mut state, self.attach_clock(vault)))
    }

    /// Opens the vault with the recovery words for someone who forgot the password; the only
    /// thing it then allows is [`Session::set_new_password`] (or locking).
    pub fn recover_with_words(&self, words: &str) -> Result<(), CommandError> {
        self.ensure_not_in_use()?;
        let mut state = self.state();
        ensure_closed(&state)?;
        let vault = rentbook_vault::recover_with_words_with(
            &self.dir,
            words,
            rentbook_store::migrations(),
        )?;
        *state = SessionState::Recovered(vault.with_clock(SharedClock(self.clock.clone())));
        Ok(())
    }

    pub fn set_new_password(&self, new_password: &str) -> Result<Opened, CommandError> {
        self.ensure_not_in_use()?;
        let mut state = self.state();
        match mem::replace(&mut *state, SessionState::Locked) {
            SessionState::Recovered(vault) => {
                match vault.set_new_password(new_password, self.params) {
                    Ok(unlocked) => Ok(self.open(&mut state, unlocked)),
                    Err((vault, error)) => {
                        *state = SessionState::Recovered(vault);
                        Err(error.into())
                    }
                }
            }
            SessionState::Unlocked(vault) => {
                *state = SessionState::Unlocked(vault);
                Err(CommandError::wrong_state(
                    "a new password can only be set after opening with the recovery words",
                ))
            }
            closed => {
                *state = closed;
                Err(CommandError::locked())
            }
        }
    }

    /// Re-wraps the open vault's master key under `new_password`. The session stays Unlocked; the
    /// database and the recovery words are untouched.
    pub fn change_password(
        &self,
        current_password: &str,
        new_password: &str,
    ) -> Result<(), CommandError> {
        self.ensure_not_in_use()?;
        let mut state = self.state();
        let vault = unlocked(&mut state)?;
        Ok(vault.change_password(current_password, new_password, self.params)?)
    }

    /// Lends the open vault's records and today's date to `work`, as one unit of work per call.
    /// The session stays locked against every other command until `work` returns.
    pub fn with_store<T>(
        &self,
        work: impl FnOnce(&mut SqliteUnitOfWork<'_>, Date) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        self.with_store_and_blobs(|store, _blobs, today| work(store, today))
    }

    /// [`Session::with_store`] plus the open vault's document files, for work that writes both.
    pub fn with_store_and_blobs<T>(
        &self,
        work: impl FnOnce(&mut SqliteUnitOfWork<'_>, Blobs<'_>, Date) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let mut state = self.state();
        let vault = unlocked(&mut state)?;
        let currency = vault.installation_currency();
        let (conn, blobs) = vault.store_parts();
        let mut store = SqliteUnitOfWork::new(conn, currency);
        work(&mut store, blobs, self.date_clock.today())
    }

    /// Writes the open vault with all its documents to `file` and returns the Left-out documents.
    /// The session stays locked against every other command until the export ends, so no document
    /// can be deleted while it is copied.
    pub fn export(&self, file: &Path, created_at: i64) -> Result<Vec<Document>, CommandError> {
        let mut state = self.state();
        let vault = unlocked(&mut state)?;
        vault.record_activity();
        let left_out = export_vault(vault, &self.dir, file, created_at);
        // A long export counts as activity, failed or not; otherwise the vault would lock the
        // moment it ends and hide the result.
        vault.record_activity();
        left_out
    }

    /// Restores an export into an Empty profile, opening it with the password it was exported
    /// under. The vault is then Locked and opens like any other.
    pub fn import_with_password(&self, file: &Path, password: &str) -> Result<(), CommandError> {
        self.import(|dir| {
            rentbook_vault::import_with_password_with(
                dir,
                file,
                password,
                rentbook_store::migrations(),
            )
        })
    }

    /// [`Session::import_with_password`], opening the export with the 24 recovery words instead.
    pub fn import_with_words(&self, file: &Path, words: &str) -> Result<(), CommandError> {
        self.import(|dir| {
            rentbook_vault::import_with_recovery_words_with(
                dir,
                file,
                words,
                rentbook_store::migrations(),
            )
        })
    }

    /// The session stays locked against every other command until `restore` ends, so setup cannot
    /// start in the same folder meanwhile.
    fn import(
        &self,
        restore: impl FnOnce(&Path) -> Result<(), VaultError>,
    ) -> Result<(), CommandError> {
        self.ensure_not_in_use()?;
        let state = self.state();
        if matches!(*state, SessionState::PendingSetup(_)) {
            return Err(CommandError::wrong_state(
                "setup was started but not finished; close Rentbook and open it again to import",
            ));
        }
        ensure_closed(&state)?;
        restore(&self.dir).map_err(CommandError::import_failed)
    }

    /// Replaces the open vault with the export `file`, opened with the export's `password`, and
    /// keeps the replaced vault as the safety copy. On success the vault is Locked; on a failure
    /// the same vault stays open so the error can be shown.
    pub fn restore_with_password(&self, file: &Path, password: &str) -> Result<(), CommandError> {
        self.switch_vault(CommandError::restore_failed, |vault, lock| {
            rentbook_vault::restore_with_password_with(
                vault,
                lock,
                file,
                password,
                rentbook_store::migrations(),
            )
        })
    }

    /// [`Session::restore_with_password`], opening the export with its 24 recovery words.
    pub fn restore_with_words(&self, file: &Path, words: &str) -> Result<(), CommandError> {
        self.switch_vault(CommandError::restore_failed, |vault, lock| {
            rentbook_vault::restore_with_recovery_words_with(
                vault,
                lock,
                file,
                words,
                rentbook_store::migrations(),
            )
        })
    }

    pub fn has_safety_copy(&self) -> Result<bool, CommandError> {
        let mut state = self.state();
        unlocked(&mut state)?;
        Ok(rentbook_vault::has_safety_copy(&self.dir)?)
    }

    /// Puts the safety copy in use, opened with its own `password`, and keeps the open vault as
    /// the new safety copy. Ends like [`Session::restore_with_password`].
    pub fn go_back_with_password(&self, password: &str) -> Result<(), CommandError> {
        self.switch_vault(CommandError::go_back_failed, |vault, lock| {
            rentbook_vault::go_back_with_password_with(
                vault,
                lock,
                password,
                rentbook_store::migrations(),
            )
        })
    }

    /// [`Session::go_back_with_password`], opening the safety copy with its 24 recovery words.
    pub fn go_back_with_words(&self, words: &str) -> Result<(), CommandError> {
        self.switch_vault(CommandError::go_back_failed, |vault, lock| {
            rentbook_vault::go_back_with_recovery_words_with(
                vault,
                lock,
                words,
                rentbook_store::migrations(),
            )
        })
    }

    /// The open vault stays open.
    pub fn delete_safety_copy(&self) -> Result<(), CommandError> {
        let mut state = self.state();
        let vault = unlocked(&mut state)?;
        vault.record_activity();
        let lock = self.profile_lock()?;
        let deleted =
            rentbook_vault::delete_safety_copy(vault, lock).map_err(CommandError::delete_failed);
        vault.record_activity();
        deleted
    }

    /// Holds the session from the first check until the vault in use is either replaced, leaving
    /// the session Locked, or handed back with the error, so no other command and no auto-lock
    /// can reach it in between.
    fn switch_vault(
        &self,
        failed: fn(VaultError) -> CommandError,
        switch: impl FnOnce(UnlockedVault, &ProfileLock) -> RestoreResult,
    ) -> Result<(), CommandError> {
        let mut state = self.state();
        unlocked(&mut state)?.record_activity();
        let lock = self.profile_lock()?;
        let vault = match mem::replace(&mut *state, SessionState::Locked) {
            SessionState::Unlocked(vault) => vault,
            other => {
                *state = other;
                return Err(CommandError::locked());
            }
        };
        match switch(vault, lock) {
            Ok(_replaced) => Ok(()),
            Err(failure) => {
                let (mut vault, error) = *failure;
                // A long failed switch counts as activity, so the message is not hidden by an
                // auto-lock the moment it ends.
                vault.record_activity();
                *state = SessionState::Unlocked(vault);
                Err(failed(error))
            }
        }
    }

    fn ensure_not_in_use(&self) -> Result<(), CommandError> {
        match self.ownership {
            Ownership::InUse => Err(VaultError::ProfileInUse.into()),
            _ => Ok(()),
        }
    }

    fn profile_lock(&self) -> Result<&ProfileLock, CommandError> {
        match &self.ownership {
            Ownership::Owned(lock) => Ok(lock),
            Ownership::InUse => Err(VaultError::ProfileInUse.into()),
            Ownership::NotAsked | Ownership::Unknown => {
                Err(CommandError::wrong_state(NO_PROFILE_LOCK))
            }
        }
    }

    pub fn lock(&self) -> Result<(), CommandError> {
        let mut state = self.state();
        match mem::replace(&mut *state, SessionState::Locked) {
            SessionState::Unlocked(vault) => {
                vault.lock();
                Ok(())
            }
            SessionState::Recovered(vault) => {
                vault.lock();
                Ok(())
            }
            closed => {
                *state = closed;
                Err(CommandError::locked())
            }
        }
    }

    pub fn record_activity(&self) -> Result<(), CommandError> {
        match &mut *self.state() {
            SessionState::Unlocked(vault) => vault.record_activity(),
            SessionState::Recovered(vault) => vault.record_activity(),
            _ => return Err(CommandError::locked()),
        }
        Ok(())
    }

    /// Locks an open vault once the session timeout has passed without activity. Returns whether
    /// it locked on this call.
    pub fn check_auto_lock(&self) -> bool {
        let mut state = self.state();
        let (next, locked) = match mem::replace(&mut *state, SessionState::Locked) {
            SessionState::Unlocked(vault) => match vault.lock_if_inactive(self.timeout) {
                LockOutcome::Unlocked(vault) => (SessionState::Unlocked(vault), false),
                LockOutcome::Locked(_) => (SessionState::Locked, true),
            },
            SessionState::Recovered(vault) => match vault.lock_if_inactive(self.timeout) {
                RecoveredLockOutcome::Recovered(vault) => (SessionState::Recovered(vault), false),
                RecoveredLockOutcome::Locked(_) => (SessionState::Locked, true),
            },
            other => (other, false),
        };
        *state = next;
        locked
    }

    fn state(&self) -> MutexGuard<'_, SessionState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn attach_clock(&self, vault: UnlockedVault) -> UnlockedVault {
        vault.with_clock(SharedClock(self.clock.clone()))
    }

    fn open(&self, state: &mut SessionState, vault: UnlockedVault) -> Opened {
        *state = SessionState::Unlocked(vault);
        let warnings = match state {
            SessionState::Unlocked(vault) => [
                self.activate_due_leases(vault),
                posting_warning(self.post_due_rent(vault)),
            ],
            _ => [None, None],
        };
        Opened {
            activation_warning: join_warnings(warnings),
        }
    }

    fn activate_due_leases(&self, vault: &mut UnlockedVault) -> Option<String> {
        let clock = &*self.date_clock;
        let currency = vault.installation_currency();
        let mut store = SqliteUnitOfWork::new(vault.connection_mut(), currency);
        let run = store.run(
            |tx| {
                let outcome = activate_due_leases(tx.parts().0, clock)?;
                let skipped = describe_skipped(tx, &outcome.skipped)?;
                Ok((skipped, outcome.events))
            },
            &[],
        );
        activation_warning(run)
    }

    /// Runs after activation, in its own transaction, so newly active leases are billed on this
    /// unlock and a posting failure leaves activation in place.
    fn post_due_rent(&self, vault: &mut UnlockedVault) -> Result<usize, AppError> {
        let clock = &*self.date_clock;
        let currency = vault.installation_currency();
        let mut store = SqliteUnitOfWork::new(vault.connection_mut(), currency);
        store.run(
            |tx| {
                let (leases, ledgers, tracking) = tx.rent_posting();
                let posted =
                    post_due_rent(&RepositoryLeaseTerms(leases), ledgers, tracking, clock)?;
                Ok((posted, Vec::<LeasingEvent>::new()))
            },
            &[],
        )
    }
}

fn export_vault(
    vault: &mut UnlockedVault,
    vault_dir: &Path,
    file: &Path,
    created_at: i64,
) -> Result<Vec<Document>, CommandError> {
    ensure_outside_vault(vault_dir, file)?;
    let mut documents = all_documents(vault)?;
    let addresses: Vec<BlobAddress> = documents
        .iter()
        .map(|document| document.blob_address().clone())
        .collect();
    let outcome = vault
        .export_to(file, created_at, &addresses)
        .map_err(CommandError::export_failed)?;
    let left_out: HashSet<BlobAddress> = outcome.left_out.into_iter().collect();
    documents.retain(|document| left_out.contains(document.blob_address()));
    Ok(documents)
}

/// Compares real folders, so a link or `..` cannot lead an export over the vault's own files.
fn ensure_outside_vault(vault_dir: &Path, file: &Path) -> Result<(), CommandError> {
    if file.file_name().is_none() {
        return Err(CommandError::validation(
            "choose a file name for the export",
        ));
    }
    let folder = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let real = |dir: &Path| {
        fs::canonicalize(dir).map_err(|error| CommandError::export_failed(error.into()))
    };
    let folder = real(folder)?;
    if folder.starts_with(real(vault_dir)?) {
        return Err(CommandError::validation(
            "an export cannot be saved inside Rentbook's own data folder; choose another folder",
        ));
    }
    let places = rentbook_vault::places_beside(vault_dir)
        .map_err(|error| CommandError::export_failed(error.into()))?;
    let name = file.file_name().unwrap_or_default();
    for place in places {
        let inside = match fs::canonicalize(&place) {
            Ok(place) => folder.starts_with(place),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(CommandError::export_failed(error.into())),
        };
        if inside || replaces(&folder, name, &place, &real)? {
            return Err(CommandError::validation(RESERVED_PLACE));
        }
    }
    Ok(())
}

const RESERVED_PLACE: &str =
    "Rentbook keeps that place for its own data; choose another folder or file name";

/// Whether `name` in `folder` is `place` itself. Names are compared without regard to capital
/// letters, as the Mac's disks usually treat them.
fn replaces(
    folder: &Path,
    name: &OsStr,
    place: &Path,
    real: &impl Fn(&Path) -> Result<PathBuf, CommandError>,
) -> Result<bool, CommandError> {
    let (Some(parent), Some(place_name)) = (place.parent(), place.file_name()) else {
        return Ok(false);
    };
    let same_name =
        name.to_string_lossy().to_lowercase() == place_name.to_string_lossy().to_lowercase();
    Ok(same_name && folder == real(parent)?)
}

fn all_documents(vault: &mut UnlockedVault) -> Result<Vec<Document>, CommandError> {
    let currency = vault.installation_currency();
    let mut store = SqliteUnitOfWork::new(vault.connection_mut(), currency);
    Ok(store.run(
        |tx| {
            let documents = tx.documents().0.list_matching(&DocumentFilter::default())?;
            Ok((documents, Vec::<()>::new()))
        },
        &[],
    )?)
}

/// A due lease activation left Signed, as the landlord knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SkippedLease {
    unit_label: Option<String>,
    tenant_names: Vec<String>,
}

fn describe_skipped(
    tx: &mut dyn UnitOfWorkTransaction,
    skipped: &[LeaseId],
) -> Result<Vec<SkippedLease>, AppError> {
    let mut described = Vec::new();
    for &lease_id in skipped {
        let Some(lease) = LeaseRepository::get(tx, lease_id)? else {
            continue;
        };
        let unit_id = lease.unit_id();
        let unit_label = tx
            .properties()
            .property_with_unit(unit_id)?
            .and_then(|property| property.unit(unit_id).map(|unit| unit.label().to_owned()));
        let mut tenant_names = Vec::new();
        for &tenant_id in lease.tenant_ids() {
            if let Some(tenant) = tx.tenants().get(tenant_id)? {
                tenant_names.push(tenant.display_name().to_owned());
            }
        }
        described.push(SkippedLease {
            unit_label,
            tenant_names,
        });
    }
    Ok(described)
}

fn activation_warning(run: Result<Vec<SkippedLease>, AppError>) -> Option<String> {
    match run {
        Err(error) => {
            eprintln!("rentbook: lease activation failed: {error}");
            Some(ACTIVATION_WARNING.to_owned())
        }
        Ok(skipped) if skipped.is_empty() => None,
        Ok(skipped) => Some(skipped_warning(&skipped)),
    }
}

fn posting_warning(run: Result<usize, AppError>) -> Option<String> {
    match run {
        Ok(_) => None,
        Err(error) => {
            eprintln!("rentbook: rent posting failed: {error}");
            Some(POSTING_WARNING.to_owned())
        }
    }
}

fn join_warnings(warnings: [Option<String>; 2]) -> Option<String> {
    let present: Vec<String> = warnings.into_iter().flatten().collect();
    (!present.is_empty()).then(|| present.join(" "))
}

fn skipped_warning(skipped: &[SkippedLease]) -> String {
    let leases: Vec<String> = skipped.iter().map(describe_lease).collect();
    format!(
        "These leases could not start because their unit still has an active lease: {}. \
         Use End lease on the old lease; the new one starts the next time you unlock.",
        leases.join("; ")
    )
}

fn describe_lease(lease: &SkippedLease) -> String {
    let unit = match &lease.unit_label {
        Some(label) => format!("unit {label}"),
        None => "a unit no longer on record".to_owned(),
    };
    if lease.tenant_names.is_empty() {
        unit
    } else {
        format!("{unit} ({})", lease.tenant_names.join(", "))
    }
}

fn unlocked(state: &mut SessionState) -> Result<&mut UnlockedVault, CommandError> {
    match state {
        SessionState::Unlocked(vault) => Ok(vault),
        SessionState::Recovered(_) => Err(CommandError::wrong_state(
            "set a new password before opening your records",
        )),
        _ => Err(CommandError::locked()),
    }
}

fn ensure_closed(state: &SessionState) -> Result<(), CommandError> {
    match state {
        SessionState::NoProfile | SessionState::Locked => Ok(()),
        SessionState::PendingSetup(_) => Err(CommandError::wrong_state("setup is not finished")),
        SessionState::Recovered(_) | SessionState::Unlocked(_) => {
            Err(CommandError::wrong_state("the vault is already open"))
        }
    }
}

fn supported_currency(code: &str) -> Result<Currency, CommandError> {
    if !SUPPORTED_CURRENCIES.contains(&code) {
        return Err(CommandError::invalid_currency());
    }
    Currency::new(code).map_err(|_| CommandError::invalid_currency())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skipped(unit_label: Option<&str>, tenant_names: &[&str]) -> SkippedLease {
        SkippedLease {
            unit_label: unit_label.map(str::to_owned),
            tenant_names: tenant_names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn a_failed_activation_run_maps_to_the_fixed_warning() {
        let warning = activation_warning(Err(AppError::HandlerFailed("disk gone".into())));

        assert_eq!(warning.as_deref(), Some(ACTIVATION_WARNING));
        assert!(ACTIVATION_WARNING.starts_with("Leases due to start could not be marked active"));
    }

    #[test]
    fn a_run_that_skipped_nothing_has_no_warning() {
        assert_eq!(activation_warning(Ok(Vec::new())), None);
    }

    #[test]
    fn every_skipped_lease_is_named_by_unit_and_tenants() {
        let warning = activation_warning(Ok(vec![
            skipped(Some("Garden flat"), &["Invented Tenant", "Second Invented"]),
            skipped(Some("Rooftop"), &["Third Invented"]),
        ]))
        .unwrap();

        assert!(warning.contains("unit Garden flat (Invented Tenant, Second Invented)"));
        assert!(warning.contains("unit Rooftop (Third Invented)"));
        assert!(warning.contains("End lease"));
    }

    #[test]
    fn a_successful_posting_run_has_no_warning_whatever_it_posted() {
        for posted in [0, 1, 80] {
            assert_eq!(posting_warning(Ok(posted)), None);
        }
    }

    #[test]
    fn a_failed_posting_run_points_to_post_rent_without_ids_or_storage_details() {
        let warning = posting_warning(Err(AppError::HandlerFailed(
            "lease 42 at /tmp/vault".into(),
        )))
        .unwrap();

        assert!(warning.contains("Post rent"));
        assert!(!warning.chars().any(|c| c.is_ascii_digit()));
        assert!(!warning.contains('/'));
        assert!(!warning.contains("HandlerFailed"));
    }

    #[test]
    fn activation_and_posting_failures_are_both_reported_in_one_warning() {
        let warning = join_warnings([
            activation_warning(Err(AppError::HandlerFailed("disk gone".into()))),
            posting_warning(Err(AppError::HandlerFailed("disk gone".into()))),
        ])
        .unwrap();

        assert!(warning.contains(ACTIVATION_WARNING));
        assert!(warning.contains(POSTING_WARNING));
    }

    #[test]
    fn only_the_posting_failure_is_reported_when_activation_was_clean() {
        let warning = join_warnings([
            None,
            posting_warning(Err(AppError::HandlerFailed("x".into()))),
        ]);

        assert_eq!(warning.as_deref(), Some(POSTING_WARNING));
        assert_eq!(join_warnings([None, None]), None);
    }

    #[test]
    fn a_skipped_lease_with_missing_unit_and_tenants_is_described_without_ids() {
        let warning = activation_warning(Ok(vec![skipped(None, &[])])).unwrap();

        assert!(warning.contains("a unit no longer on record"));
        assert!(!warning.chars().any(|c| c.is_ascii_digit()));
    }
}
