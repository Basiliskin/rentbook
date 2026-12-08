use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;
use zeroize::Zeroizing;

use super::join_failed;
use crate::error::CommandError;
use crate::session::{Opened, Session};

#[tauri::command]
pub async fn recover_with_words(
    session: State<'_, Arc<Session>>,
    words: String,
) -> Result<(), CommandError> {
    let words = Zeroizing::new(words);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.recover_with_words(&words))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn set_new_password(
    session: State<'_, Arc<Session>>,
    new_password: String,
) -> Result<Opened, CommandError> {
    let new_password = Zeroizing::new(new_password);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.set_new_password(&new_password))
        .await
        .map_err(join_failed)?
}
