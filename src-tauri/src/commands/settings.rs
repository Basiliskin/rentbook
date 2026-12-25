use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;
use zeroize::Zeroizing;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[tauri::command]
pub async fn change_password(
    session: State<'_, Arc<Session>>,
    current_password: String,
    new_password: String,
) -> Result<(), CommandError> {
    let current_password = Zeroizing::new(current_password);
    let new_password = Zeroizing::new(new_password);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.change_password(&current_password, &new_password))
        .await
        .map_err(join_failed)?
}
