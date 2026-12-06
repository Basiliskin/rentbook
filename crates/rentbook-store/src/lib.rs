#![forbid(unsafe_code)]
//! SQLite persistence for Rentbook's aggregates, inside the encrypted vault.
//!
//! All SQL and row mapping live here: `rentbook-core` stays free of SQLite and
//! `rentbook-vault` stays free of lease and ledger code.

mod lease_repository;
mod mapping;
mod migrations;

pub use lease_repository::SqliteLeaseRepository;
pub use migrations::migrations;
