use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;
use zeroize::Zeroizing;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[tauri::command]
pub async fn unlock_with_password(
    session: State<'_, Arc<Session>>,
    password: String,
) -> Result<(), CommandError> {
    let password = Zeroizing::new(password);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.unlock_with_password(&password))
        .await
        .map_err(join_failed)?
}
