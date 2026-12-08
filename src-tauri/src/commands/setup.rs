use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;
use zeroize::Zeroizing;

use super::join_failed;
use crate::error::CommandError;
use crate::session::{Opened, Session};

#[tauri::command]
pub async fn begin_setup(
    session: State<'_, Arc<Session>>,
    currency: String,
    password: String,
) -> Result<Vec<String>, CommandError> {
    let password = Zeroizing::new(password);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.begin_setup(&currency, &password))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn confirm_setup(
    session: State<'_, Arc<Session>>,
    typed_words: String,
) -> Result<Opened, CommandError> {
    let typed_words = Zeroizing::new(typed_words);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.confirm_setup(&typed_words))
        .await
        .map_err(join_failed)?
}
