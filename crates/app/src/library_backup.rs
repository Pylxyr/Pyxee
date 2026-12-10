//! Settings > Library on the desktop: the file dialogs for a backup of the whole library and a restore from one. What a
//! backup holds and putting one in place is `pyxee_runtime::library_backup`, which the Android app uses too.

// Tauri hands commands their arguments by value.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::BackupSummaryDto;
use crate::picker;
use crate::playlist_file::{file_stem, is_local};
use crate::state::AppState;
use pyxee_runtime::library_backup as backup;
use tauri::{AppHandle, Manager, State};

static BACKUP_FILE: picker::Filter = picker::Filter {
    name: "Pyxee library backup",
    extensions: &["json"],
};

/// Asks where to save a backup of the whole library and writes it there; `None` when the dialog was closed. `file_name`
/// is the name the window suggests (it knows the listener's date).
#[tauri::command]
pub async fn library_backup(app: AppHandle, file_name: String) -> Result<Option<String>, String> {
    let (text, holds) = backup::make(&app.state::<AppState>())?;
    let suggested = format!("{}.json", file_stem(&file_name));
    let Some(picked) = picker::save(&app, "Back up your library", suggested, &BACKUP_FILE).await?
    else {
        return Ok(None);
    };
    if !is_local(&picked.path) {
        return Err(format!("Choose a place on {}.", crate::THIS_DEVICE));
    }
    let path = picked.path;
    tauri::async_runtime::spawn_blocking(move || {
        use std::io::Write as _;
        pyxee_sources::content::create(&path)?.write_all(text.as_bytes())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("Could not save the backup: {e}"))?;
    Ok(Some(format!("Backed up {holds} to {}.", picked.name)))
}

/// Asks for a backup file and reads it, saying what it holds; nothing changes until `library_restore_apply`. `None`
/// when the dialog was closed.
#[tauri::command]
pub async fn library_restore_pick(app: AppHandle) -> Result<Option<BackupSummaryDto>, String> {
    let Some(picked) =
        picker::open(&app, "Choose a backup of your library", &BACKUP_FILE, false).await?
    else {
        return Ok(None);
    };
    if !is_local(&picked.path) {
        return Err(format!("Choose a file on {}.", crate::THIS_DEVICE));
    }
    let path = picked.path;
    let state = std::sync::Arc::clone(&app.state::<AppState>());
    tauri::async_runtime::spawn_blocking(move || {
        let file = pyxee_sources::content::open(&path)
            .map_err(|e| format!("Could not open the file: {e}"))?;
        backup::restore_read(&state, file)
    })
    .await
    .map_err(|e| e.to_string())?
    .map(Some)
}

/// Lets the chosen backup go (the listener said no).
#[tauri::command]
pub fn library_restore_cancel(state: State<AppState>) {
    backup::restore_cancel(&state);
}

/// Replaces the library with the chosen backup, after keeping a copy of it as it is in the data folder.
#[tauri::command(async)]
pub fn library_restore_apply(state: State<AppState>) -> Result<BackupSummaryDto, String> {
    backup::restore_apply(&state)
}

/// Puts back the library a restore replaced.
#[tauri::command(async)]
pub fn library_restore_undo(state: State<AppState>) -> Result<(), String> {
    backup::restore_undo(&state)
}
