use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rentbook_core::documents::domain::Document;
use serde::Serialize;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Manager, State, Wry};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use time::OffsetDateTime;
use zeroize::Zeroizing;

use super::join_failed;
use super::leases::iso_date;
use crate::error::CommandError;
use crate::session::Session;

const EXPORT_EXTENSION: &str = "rentbook";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExportVaultDto {
    Cancelled,
    Exported { left_out: Vec<LeftOutDocumentDto> },
}

/// A document whose stored file is missing or damaged, so the export does not hold it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOutDocumentDto {
    pub id: u64,
    pub original_name: String,
    pub added_at: String,
}

#[tauri::command]
pub async fn export_vault(
    app: AppHandle,
    session: State<'_, Arc<Session>>,
) -> Result<ExportVaultDto, CommandError> {
    let session = Arc::clone(&session);
    spawn_blocking(move || {
        let file_name = suggested_file_name_in(&session)?;
        match choose_export_file(&app, file_name)? {
            Some(file) => {
                export_vault_in(&session, &file, OffsetDateTime::now_utc().unix_timestamp())
            }
            None => Ok(ExportVaultDto::Cancelled),
        }
    })
    .await
    .map_err(join_failed)?
}

/// The export file the landlord chose to import. Its path stays here; the webview only gets the
/// file name.
#[derive(Debug, Default)]
pub struct ImportChoice(Mutex<Option<PathBuf>>);

impl ImportChoice {
    /// Remembers the file picked in the open window and returns its name. `None`, a cancelled
    /// window, keeps the earlier choice.
    pub fn choose(&self, picked: Option<PathBuf>) -> Option<String> {
        let picked = picked?;
        let name = picked.file_name()?.to_string_lossy().into_owned();
        *self.file() = Some(picked);
        Some(name)
    }

    /// Runs `import` on the chosen file and forgets the choice only if it succeeds. The choice is
    /// not held meanwhile.
    pub(crate) fn import_with(
        &self,
        import: impl FnOnce(&Path) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let chosen = self.file().clone();
        let file = chosen.ok_or_else(|| {
            CommandError::validation("no file was chosen; choose an export file first")
        })?;
        import(&file)?;
        *self.file() = None;
        Ok(())
    }

    fn file(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Returns the name of the chosen file, or nothing if the landlord cancelled.
#[tauri::command]
pub async fn choose_import_file(
    app: AppHandle,
    choice: State<'_, Arc<ImportChoice>>,
) -> Result<Option<String>, CommandError> {
    let choice = Arc::clone(&choice);
    spawn_blocking(move || {
        let picked = pick_import_file(&app)?;
        Ok(choice.choose(picked))
    })
    .await
    .map_err(join_failed)?
}

#[tauri::command]
pub async fn import_vault_with_password(
    session: State<'_, Arc<Session>>,
    choice: State<'_, Arc<ImportChoice>>,
    password: String,
) -> Result<(), CommandError> {
    let password = Zeroizing::new(password);
    let session = Arc::clone(&session);
    let choice = Arc::clone(&choice);
    spawn_blocking(move || import_vault_with_password_in(&session, &choice, &password))
        .await
        .map_err(join_failed)?
}

#[tauri::command]
pub async fn import_vault_with_words(
    session: State<'_, Arc<Session>>,
    choice: State<'_, Arc<ImportChoice>>,
    words: String,
) -> Result<(), CommandError> {
    let words = Zeroizing::new(words);
    let session = Arc::clone(&session);
    let choice = Arc::clone(&choice);
    spawn_blocking(move || import_vault_with_words_in(&session, &choice, &words))
        .await
        .map_err(join_failed)?
}

pub fn import_vault_with_password_in(
    session: &Session,
    choice: &ImportChoice,
    password: &str,
) -> Result<(), CommandError> {
    choice.import_with(|file| session.import_with_password(file, password))
}

pub fn import_vault_with_words_in(
    session: &Session,
    choice: &ImportChoice,
    words: &str,
) -> Result<(), CommandError> {
    choice.import_with(|file| session.import_with_words(file, words))
}

/// Refused unless the vault is open, so a locked vault never shows the save window.
pub fn suggested_file_name_in(session: &Session) -> Result<String, CommandError> {
    let today = session.with_store(|_, today| Ok(today))?;
    Ok(format!("Rentbook {}.{EXPORT_EXTENSION}", iso_date(today)))
}

/// `created_at` is in Unix seconds.
pub fn export_vault_in(
    session: &Session,
    file: &Path,
    created_at: i64,
) -> Result<ExportVaultDto, CommandError> {
    let left_out = session.export(file, created_at)?;
    Ok(ExportVaultDto::Exported {
        left_out: left_out.iter().map(left_out_row).collect(),
    })
}

/// Blocks until the landlord chooses or cancels, so it must not run on the main thread or while
/// the session is held.
fn choose_export_file(app: &AppHandle, file_name: String) -> Result<Option<PathBuf>, CommandError> {
    export_file_window(app, "Export your records")
        .set_file_name(file_name)
        .blocking_save_file()
        .map(|chosen| {
            path_on_disk(
                chosen,
                "that place cannot be used; choose a folder on a disk",
            )
        })
        .transpose()
}

/// Blocks like [`choose_export_file`].
fn pick_import_file(app: &AppHandle) -> Result<Option<PathBuf>, CommandError> {
    export_file_window(app, "Choose your export file")
        .blocking_pick_file()
        .map(|chosen| path_on_disk(chosen, "that file cannot be used; choose a file on a disk"))
        .transpose()
}

fn export_file_window(app: &AppHandle, title: &str) -> FileDialogBuilder<Wry> {
    let dialog = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter("Rentbook export", &[EXPORT_EXTENSION]);
    match app.get_webview_window("main") {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    }
}

fn path_on_disk(chosen: FilePath, refusal: &str) -> Result<PathBuf, CommandError> {
    chosen
        .into_path()
        .map_err(|_| CommandError::validation(refusal))
}

fn left_out_row(document: &Document) -> LeftOutDocumentDto {
    LeftOutDocumentDto {
        id: document.id().raw(),
        original_name: document.original_name().to_owned(),
        added_at: iso_date(document.added_at()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_can_be_chosen_while_an_import_runs() {
        let choice = ImportChoice::default();
        choice.choose(Some(PathBuf::from("/invented/first.rentbook")));

        let failed = choice.import_with(|file| {
            assert_eq!(file, Path::new("/invented/first.rentbook"));
            assert!(choice.0.try_lock().is_ok());
            choice.choose(Some(PathBuf::from("/invented/second.rentbook")));
            Err(CommandError::internal())
        });

        assert!(failed.is_err());
        assert_eq!(
            *choice.file(),
            Some(PathBuf::from("/invented/second.rentbook"))
        );
    }
}
