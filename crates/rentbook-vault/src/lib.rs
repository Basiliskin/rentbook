//! Rentbook's encrypted storage: key hierarchy, recovery words and SQLCipher.
//!
//! This crate owns every cryptographic and SQLCipher dependency. It depends on
//! `rentbook-core`; `rentbook-core` must never depend on it.
#![forbid(unsafe_code)]

pub mod activity_clock;
pub mod blob_store;
pub mod database;
pub mod error;
mod import;
pub mod keyfile;
pub mod keys;
mod migrations;
mod neighbours;
pub mod recovery_words;
mod restore;
mod safety_copy;
mod settings;
mod snapshot;
pub mod vault;

pub use activity_clock::{ActivityClock, FakeActivityClock, SystemActivityClock};
pub use blob_store::Blobs;
pub use database::open_database;
pub use error::VaultError;
pub use keyfile::Keyfile;
pub use keys::{
    derive_password_kek, unwrap_master_key, wrap_master_key, Argon2Params, BackupKey, BlobsKey,
    DbKey, KeyEncryptionKey, MasterKey, PasswordKek, PasswordSalt, RecoveryKey, WrappedKey,
};
pub use migrations::{run_migrations, run_migrations_with, Migration, LATEST_SCHEMA_VERSION};
pub use neighbours::{places_beside, ProfileLock};
pub use restore::{
    remove_leftover_staging, restore_with_password_with, restore_with_recovery_words_with,
    RestoreResult,
};
pub use safety_copy::{
    delete_safety_copy, go_back_with_password_with, go_back_with_recovery_words_with,
    has_safety_copy,
};
pub use vault::{
    begin_setup, confirm_setup, confirm_setup_with, import_with_password,
    import_with_password_with, import_with_recovery_words, import_with_recovery_words_with,
    profile_state, recover_with_words_with, unlock_with_password, unlock_with_password_with,
    unlock_with_recovery_words, unlock_with_recovery_words_with, ExportOutcome, LockOutcome,
    LockedVault, PendingSetup, ProfileState, RecoveredLockOutcome, RecoveredVault, UnlockedVault,
    DEFAULT_INACTIVITY_TIMEOUT,
};
