//! Second-precision time for the vault's inactivity lock.
//!
//! `rentbook_core::shared::Clock` only knows calendar dates, and widening it would touch every core
//! implementer, so the vault keeps its own clock.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub trait ActivityClock: Send + Sync {
    fn now(&self) -> Instant;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemActivityClock;

impl ActivityClock for SystemActivityClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// A clock that moves only when told to. Clones share the same time, so a test can keep one
/// clone and advance it after handing another to the vault.
#[derive(Debug, Clone)]
pub struct FakeActivityClock {
    now: Arc<Mutex<Instant>>,
}

impl FakeActivityClock {
    pub fn new() -> Self {
        Self {
            now: Arc::new(Mutex::new(Instant::now())),
        }
    }

    pub fn advance(&self, by: Duration) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *now += by;
    }
}

impl Default for FakeActivityClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityClock for FakeActivityClock {
    fn now(&self) -> Instant {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
