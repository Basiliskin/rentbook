pub mod arrears;
pub mod backup;
pub mod billing;
pub mod documents;
pub mod expenses;
pub mod leases;
pub mod lock;
pub mod overview;
pub mod profile;
pub mod properties;
pub mod recovery;
pub mod restore;
pub mod settings;
pub mod setup;
pub mod tenants;
pub mod unlock;
pub mod vendors;

use crate::error::CommandError;

fn join_failed(_: tauri::Error) -> CommandError {
    CommandError::internal()
}
