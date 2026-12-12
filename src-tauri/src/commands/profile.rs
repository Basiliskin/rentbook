use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;

use super::join_failed;
use crate::error::CommandError;
use crate::session::{Session, SessionStatus};

#[tauri::command]
pub async fn session_state(
    session: State<'_, Arc<Session>>,
) -> Result<SessionStatus, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || session.session_state())
        .await
        .map_err(join_failed)?
}
