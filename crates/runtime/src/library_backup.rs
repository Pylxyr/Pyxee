//! Settings > Library: a backup of the whole library, and a restore from one. The platform asks where the file goes or
//! comes from (the desktop's file dialogs, Android's document picker) and moves its bytes; what a backup holds, and
//! putting one in place, is here.
//!
//! Restoring goes in two steps, so the UI can say what the backup holds before anything changes: the file is read
//! ([`restore_read`]), then put in place ([`restore_apply`]) or let go ([`restore_cancel`]). Before the library is
//! replaced, it is written beside itself as `library-before-restore.json`, and kept in memory for Undo
//! ([`restore_undo`]) until the app quits.

use crate::dto::BackupSummaryDto;
use crate::state::{AppState, now_ms, with_library};
use pyxee_library::{Backup, BackupSummary};
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

/// A backup of a library of many years is a few megabytes; this leaves room and refuses what cannot be one.
pub const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;
/// The copy of the library kept in the data folder before a restore replaces it.
const BEFORE_RESTORE: &str = "library-before-restore.json";

/// The backup chosen and waiting for the listener to say yes, and the library a restore replaced (for Undo).
#[derive(Default)]
pub struct BackupState {
    pending: Mutex<Option<Backup>>,
    undo: Mutex<Option<Backup>>,
}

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

/// A backup made now: the text to write to the file, and what it holds in words ("12 likes, 3 playlists and 1,204
/// plays") for the message that says where it went.
pub fn make(state: &AppState) -> Result<(String, String), String> {
    let backup = current(state)?;
    Ok((backup.to_json(), holds(&backup.summary())))
}

/// Reads a backup chosen by the listener and says what it holds; nothing changes until [`restore_apply`]. Refuses what
/// is too big to be a backup without reading all of it.
pub fn restore_read(state: &AppState, file: impl Read) -> Result<BackupSummaryDto, String> {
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
    let summary = backup.summary();
    *state.backup.pending.lock().map_err(|e| e.to_string())? = Some(backup);
    Ok(summary.into())
}

/// Lets the chosen backup go (the listener said no).
pub fn restore_cancel(state: &AppState) {
    if let Ok(mut pending) = state.backup.pending.lock() {
        *pending = None;
    }
}

/// Replaces the library with the chosen backup, after keeping a copy of it as it is in the data folder.
pub fn restore_apply(state: &AppState) -> Result<BackupSummaryDto, String> {
    let backup = state
        .backup
        .pending
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .ok_or_else(|| "Choose a backup to restore first.".to_string())?;
    let before = current(state)?;
    if let Some(dir) = state.session_path.as_deref().and_then(Path::parent) {
        pyxee_shell::atomic::write(&dir.join(BEFORE_RESTORE), before.to_json().as_bytes())
            .map_err(|e| {
                format!(
                    "Your library was left as it is: a copy of it could not be kept first ({e})."
                )
            })?;
    }
    with_library(state, |l| l.restore(&backup))?;
    crate::offline::refresh(state);
    *state.backup.undo.lock().map_err(|e| e.to_string())? = Some(before);
    log::info!("library restored from a backup made at {}", backup.made_at);
    Ok(backup.summary().into())
}

/// Puts back the library a restore replaced.
pub fn restore_undo(state: &AppState) -> Result<(), String> {
    let mut undo = state.backup.undo.lock().map_err(|e| e.to_string())?;
    let before = undo
        .as_ref()
        .ok_or_else(|| "There is no restore to undo.".to_string())?;
    with_library(state, |l| l.restore(before))?;
    *undo = None;
    drop(undo);
    crate::offline::refresh(state);
    Ok(())
}

/// The whole library as it is now.
fn current(state: &AppState) -> Result<Backup, String> {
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
