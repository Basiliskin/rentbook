pub mod lock;
pub mod profile;
pub mod recovery;
pub mod setup;
pub mod unlock;

use crate::error::CommandError;

fn join_failed(_: tauri::Error) -> CommandError {
    CommandError::internal()
}
