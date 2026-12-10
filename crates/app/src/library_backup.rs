//! Settings > Library: a backup of the whole library to a file the listener chooses, and a restore from one.
//!
//! Restoring goes in two steps, so the window can say what the backup holds before anything changes: the file is chosen
//! and read (`library_restore_pick`), then put in place (`library_restore_apply`) or let go (`library_restore_cancel`).
//! Before the library is replaced, it is written beside itself as `library-before-restore.json`, and kept in memory for
//! Undo (`library_restore_undo`) until the app quits.

// Tauri hands commands their handle by value.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::BackupSummaryDto;
use crate::picker;
use crate::playlist_file::{file_stem, is_local};
use crate::state::{AppState, now_ms, with_library};
use pyxee_library::{Backup, BackupSummary};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// A backup of a library of many years is a few megabytes; this leaves room and refuses what cannot be one.
const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;
/// The copy of the library kept in the data folder before a restore replaces it.
const BEFORE_RESTORE: &str = "library-before-restore.json";

/// The backup chosen and waiting for the listener to say yes, and the library a restore replaced (for Undo).
#[derive(Default)]
pub struct BackupState {
    pending: Mutex<Option<Backup>>,
    undo: Mutex<Option<Backup>>,
}

static BACKUP_FILE: picker::Filter = picker::Filter {
    name: "Pyxee library backup",
    extensions: &["json"],
    mime_types: &["application/json", "text/plain", "application/octet-stream"],
};

impl From<BackupSummary> for BackupSummaryDto {
    fn from(s: BackupSummary) -> Self {
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        BackupSummaryDto {
            made_at: s.made_at,
            likes: n(s.likes),
            playlists: n(s.playlists),
            playlist_songs: n(s.playlist_songs),
            plays: n(s.plays),
            saved_releases: n(s.saved_releases),
        }
    }
}

/// The whole library as it is now.
fn current(app: &AppHandle) -> Result<Backup, String> {
    let state = app.state::<AppState>();
    let lib = state
        .library
        .lock()
        .map_err(|_| "The library is unavailable.".to_string())?;
    lib.backup(now_ms())
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What a backup holds, in words: "12 likes, 3 playlists and 1,204 plays".
fn holds(s: &BackupSummary) -> String {
    format!(
        "{}, {} and {}",
        count(s.likes, "like", "likes"),
        count(s.playlists, "playlist", "playlists"),
        count(s.plays, "play", "plays")
    )
}

/// Asks where to save a backup of the whole library and writes it there; `None` when the dialog was closed. `file_name`
/// is the name the window suggests (it knows the listener's date).
#[tauri::command]
pub async fn library_backup(app: AppHandle, file_name: String) -> Result<Option<String>, String> {
    let backup = current(&app)?;
    let suggested = format!("{}.json", file_stem(&file_name));
    let Some(picked) = picker::save(&app, "Back up your library", suggested, &BACKUP_FILE).await?
    else {
        return Ok(None);
    };
    if !is_local(&picked.path) {
        return Err(format!("Choose a place on {}.", crate::THIS_DEVICE));
    }
    let text = backup.to_json();
    let path = picked.path;
    tauri::async_runtime::spawn_blocking(move || {
        use std::io::Write as _;
        pyxee_sources::content::create(&path)?.write_all(text.as_bytes())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("Could not save the backup: {e}"))?;
    Ok(Some(format!(
        "Backed up {} to {}.",
        holds(&backup.summary()),
        picked.name
    )))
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
    let backup = tauri::async_runtime::spawn_blocking(move || read_backup(&path))
        .await
        .map_err(|e| e.to_string())??;
    let summary = backup.summary();
    *app.state::<BackupState>()
        .pending
        .lock()
        .map_err(|e| e.to_string())? = Some(backup);
    Ok(Some(summary.into()))
}

/// Lets the chosen backup go (the listener said no).
#[tauri::command]
pub fn library_restore_cancel(app: AppHandle) {
    if let Ok(mut pending) = app.state::<BackupState>().pending.lock() {
        *pending = None;
    }
}

/// Replaces the library with the chosen backup, after keeping a copy of it as it is in the data folder.
#[tauri::command(async)]
pub fn library_restore_apply(app: AppHandle) -> Result<BackupSummaryDto, String> {
    let backups = app.state::<BackupState>();
    let backup = backups
        .pending
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or_else(|| "Choose a backup to restore first.".to_string())?;
    let before = current(&app)?;
    if let Some(dir) = data_dir(&app) {
        std::fs::write(dir.join(BEFORE_RESTORE), before.to_json()).map_err(|e| {
            format!("Your library was left as it is: a copy of it could not be kept first ({e}).")
        })?;
    }
    with_library(&app, |l| l.restore(&backup))?;
    *backups.undo.lock().map_err(|e| e.to_string())? = Some(before);
    log::info!("library restored from a backup made at {}", backup.made_at);
    Ok(backup.summary().into())
}

/// Puts back the library a restore replaced.
#[tauri::command(async)]
pub fn library_restore_undo(app: AppHandle) -> Result<(), String> {
    let before = app
        .state::<BackupState>()
        .undo
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or_else(|| "There is no restore to undo.".to_string())?;
    with_library(&app, |l| l.restore(&before))
}

fn data_dir(app: &AppHandle) -> Option<PathBuf> {
    app.state::<AppState>()
        .session_path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

/// A backup file chosen by the listener, refusing what is too big to be one.
fn read_backup(path: &Path) -> Result<Backup, String> {
    let file =
        pyxee_sources::content::open(path).map_err(|e| format!("Could not open the file: {e}"))?;
    let mut text = String::new();
    // One byte more than the cap is read, so a file too big is noticed without reading it all.
    file.take(MAX_BACKUP_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "This file is not a backup of a Pyxee library.".to_string())?;
    if text.len() as u64 > MAX_BACKUP_BYTES {
        return Err("That file is too big to be a backup of a Pyxee library.".into());
    }
    let mut backup = Backup::from_json(&text).map_err(|e| e.to_string())?;
    // The file may come from anyone: only covers Pyxee would have fetched itself are kept.
    backup.tidy(|url| pyxee_sources::is_cover_host(url) || pyxee_sources::local::is_cover_url(url));
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::holds;
    use pyxee_library::BackupSummary;

    #[test]
    fn says_what_a_backup_holds() {
        let s = |likes, playlists, plays| BackupSummary {
            made_at: 0,
            likes,
            playlists,
            playlist_songs: 0,
            plays,
            saved_releases: 0,
        };
        assert_eq!(holds(&s(1, 1, 1)), "1 like, 1 playlist and 1 play");
        assert_eq!(holds(&s(0, 3, 12)), "0 likes, 3 playlists and 12 plays");
    }
}
