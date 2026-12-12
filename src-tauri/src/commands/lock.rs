use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

#[tauri::command]
pub async fn lock(session: State<'_, Arc<Session>>) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || session.lock())
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn record_activity(session: State<'_, Arc<Session>>) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || session.record_activity())
        .await
        .map_err(join_failed)?
}
