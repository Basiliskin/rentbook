//! Rentbook domain core: Leasing, Billing, Properties, Documents and Expenses rules with no app-shell, storage, network or crypto dependencies.
#![forbid(unsafe_code)]

pub mod application;
pub mod billing;
pub mod documents;
pub mod expenses;
pub mod leasing;
pub mod properties;
pub mod shared;
