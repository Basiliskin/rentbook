use std::mem;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rentbook_core::shared::Currency;
use rentbook_vault::{
    ActivityClock, Argon2Params, LockOutcome, PendingSetup, ProfileState, RecoveredLockOutcome,
    RecoveredVault, SystemActivityClock, UnlockedVault,
};
use serde::Serialize;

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
}

impl Session {
    pub fn new(dir: PathBuf, params: Argon2Params, timeout: Duration) -> Self {
        Self {
            state: Mutex::new(SessionState::NoProfile),
            dir,
            params,
            timeout,
            clock: Arc::new(SystemActivityClock),
        }
    }

    /// Replaces the clock every vault opened from now on reads for its inactivity check.
    pub fn with_clock(mut self, clock: impl ActivityClock + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    pub fn session_state(&self) -> Result<SessionStatus, CommandError> {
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

    pub fn confirm_setup(&self, typed_words: &str) -> Result<(), CommandError> {
        let mut state = self.state();
        let SessionState::PendingSetup(pending) = &*state else {
            return Err(CommandError::wrong_state("setup has not been started"));
        };
        let vault =
            rentbook_vault::confirm_setup_with(pending, typed_words, rentbook_store::migrations())?;
        *state = SessionState::Unlocked(self.attach_clock(vault));
        Ok(())
    }

    pub fn unlock_with_password(&self, password: &str) -> Result<(), CommandError> {
        let mut state = self.state();
        ensure_closed(&state)?;
        let vault = rentbook_vault::unlock_with_password_with(
            &self.dir,
            password,
            rentbook_store::migrations(),
        )?;
        *state = SessionState::Unlocked(self.attach_clock(vault));
        Ok(())
    }

    /// Opens the vault with the recovery words for someone who forgot the password; the only
    /// thing it then allows is [`Session::set_new_password`] (or locking).
    pub fn recover_with_words(&self, words: &str) -> Result<(), CommandError> {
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

    pub fn set_new_password(&self, new_password: &str) -> Result<(), CommandError> {
        let mut state = self.state();
        match mem::replace(&mut *state, SessionState::Locked) {
            SessionState::Recovered(vault) => {
                match vault.set_new_password(new_password, self.params) {
                    Ok(unlocked) => {
                        *state = SessionState::Unlocked(unlocked);
                        Ok(())
                    }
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
