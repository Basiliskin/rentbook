use std::sync::Arc;

use tauri::State;

use crate::error::CommandError;
use crate::session::{Session, SessionStatus};

#[tauri::command]
pub fn session_state(session: State<'_, Arc<Session>>) -> Result<SessionStatus, CommandError> {
    session.session_state()
}
