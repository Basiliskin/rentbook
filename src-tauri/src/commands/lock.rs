use std::sync::Arc;

use tauri::State;

use crate::error::CommandError;
use crate::session::Session;

#[tauri::command]
pub fn lock(session: State<'_, Arc<Session>>) -> Result<(), CommandError> {
    session.lock()
}

#[tauri::command]
pub fn record_activity(session: State<'_, Arc<Session>>) -> Result<(), CommandError> {
    session.record_activity()
}
