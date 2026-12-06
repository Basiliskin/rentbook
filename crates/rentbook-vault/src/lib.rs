//! Rentbook's encrypted storage: key hierarchy, recovery words and SQLCipher.
//!
//! This crate owns every cryptographic and SQLCipher dependency. It depends on
//! `rentbook-core`; `rentbook-core` must never depend on it.
#![forbid(unsafe_code)]

pub mod error;
pub mod keys;
pub mod recovery_words;

pub use error::VaultError;
pub use keys::{
    derive_password_kek, unwrap_master_key, wrap_master_key, Argon2Params, BackupKey, BlobsKey,
    DbKey, KeyEncryptionKey, MasterKey, PasswordKek, PasswordSalt, RecoveryKey, WrappedKey,
};
