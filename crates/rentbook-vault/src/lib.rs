//! Rentbook's encrypted storage: key hierarchy, recovery words and SQLCipher.
//!
//! This crate owns every cryptographic and SQLCipher dependency. It depends on
//! `rentbook-core`; `rentbook-core` must never depend on it.
#![forbid(unsafe_code)]

pub mod activity_clock;
pub mod database;
pub mod error;
pub mod keyfile;
pub mod keys;
mod migrations;
pub mod recovery_words;
mod settings;
pub mod vault;

pub use activity_clock::{ActivityClock, FakeActivityClock, SystemActivityClock};
pub use database::open_database;
pub use error::VaultError;
pub use keyfile::Keyfile;
pub use keys::{
    derive_password_kek, unwrap_master_key, wrap_master_key, Argon2Params, BackupKey, BlobsKey,
    DbKey, KeyEncryptionKey, MasterKey, PasswordKek, PasswordSalt, RecoveryKey, WrappedKey,
};
pub use migrations::{run_migrations, LATEST_SCHEMA_VERSION};
pub use vault::{
    begin_setup, confirm_setup, unlock_with_password, unlock_with_recovery_words, LockOutcome,
    LockedVault, PendingSetup, UnlockedVault, DEFAULT_INACTIVITY_TIMEOUT,
};
