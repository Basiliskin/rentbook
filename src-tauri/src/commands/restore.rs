use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;
use tauri::State;
use zeroize::Zeroizing;

use super::backup::ImportChoice;
use super::join_failed;
use crate::error::CommandError;
use crate::session::Session;

/// Replaces the open vault with the chosen export file. Afterwards the vault is Locked and opens
/// with the export's secret. The file stays chosen after a failure.
#[tauri::command]
pub async fn restore_vault_with_password(
    session: State<'_, Arc<Session>>,
    choice: State<'_, Arc<ImportChoice>>,
    password: String,
) -> Result<(), CommandError> {
    let password = Zeroizing::new(password);
    let session = Arc::clone(&session);
    let choice = Arc::clone(&choice);
    spawn_blocking(move || restore_vault_with_password_in(&session, &choice, &password))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn restore_vault_with_words(
    session: State<'_, Arc<Session>>,
    choice: State<'_, Arc<ImportChoice>>,
    words: String,
) -> Result<(), CommandError> {
    let words = Zeroizing::new(words);
    let session = Arc::clone(&session);
    let choice = Arc::clone(&choice);
    spawn_blocking(move || restore_vault_with_words_in(&session, &choice, &words))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn has_safety_copy(session: State<'_, Arc<Session>>) -> Result<bool, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || session.has_safety_copy())
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn go_back_with_password(
    session: State<'_, Arc<Session>>,
    password: String,
) -> Result<(), CommandError> {
    let password = Zeroizing::new(password);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.go_back_with_password(&password))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn go_back_with_words(
    session: State<'_, Arc<Session>>,
    words: String,
) -> Result<(), CommandError> {
    let words = Zeroizing::new(words);
    let session = Arc::clone(&session);
    spawn_blocking(move || session.go_back_with_words(&words))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn delete_safety_copy(session: State<'_, Arc<Session>>) -> Result<(), CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || session.delete_safety_copy())
        .await
        .map_err(join_failed)?
}

pub fn restore_vault_with_password_in(
    session: &Session,
    choice: &ImportChoice,
    password: &str,
) -> Result<(), CommandError> {
    choice.import_with(|file| session.restore_with_password(file, password))
}

pub fn restore_vault_with_words_in(
    session: &Session,
    choice: &ImportChoice,
    words: &str,
) -> Result<(), CommandError> {
    choice.import_with(|file| session.restore_with_words(file, words))
}
