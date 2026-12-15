//! Playlists as files: "Export" writes one playlist to a `.json` file the listener picks, "Import" reads one back and
//! makes it a new playlist. Both ask for the file in the system's own dialog, so the window never chooses a path.
//! What is read is not trusted: the size is capped, the file must be this format, and every song is checked and
//! cleaned like anything else that comes from outside (only plain `YouTube` songs are taken: no file on a computer,
//! no address, no picture). Nothing is sent anywhere.

// Tauri hands a command its arguments by value (`AppHandle`): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::TrackDto;
use crate::list_import;
use crate::picker;
use crate::state::{AppState, now_ms, with_library};
use pyxee_sources::key::{self, TrackKey};
use pyxee_sources::songlist;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};
use ts_rs::TS;

const FORMAT: &str = "pyxee-playlist";
const VERSION: u32 = 1;
/// The most a playlist file may weigh (5 000 songs are about 1 MB).
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SONGS: usize = 5_000;
const MAX_TEXT_CHARS: usize = 300;
pub(crate) const MAX_NAME_CHARS: usize = pyxee_library::MAX_NAME_LEN;
/// No song is longer than a day.
const MAX_DURATION_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistFile {
    format: String,
    version: u32,
    #[serde(default)]
    name: String,
    tracks: Vec<FileSong>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileSong {
    key: String,
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    duration_ms: Option<u64>,
}

/// What an import made, for the note that tells the listener.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportedPlaylistDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    /// Songs in the new playlist.
    pub songs: u32,
    /// Entries of the file that were left out (not a plain `YouTube` song, no title, or the same song again; for a
    /// song list: songs with no clear match on `YouTube` Music, and songs beyond the first 500).
    pub skipped: u32,
    /// Why a song list was only matched in part (`YouTube` limited the requests or could not be reached), else `None`.
    pub stopped: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

struct Imported {
    name: String,
    songs: Vec<TrackDto>,
    skipped: usize,
}

fn is_youtube(key_text: &str) -> bool {
    matches!(key::parse(key_text), Some(TrackKey::Youtube(_)))
}

/// Text without control characters, trimmed and at most `max` characters.
pub(crate) fn plain(text: &str, max: usize) -> String {
    let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
    cleaned.trim().chars().take(max).collect()
}

/// The file's text for these songs, and how many songs were left out: the songs on this computer, because a path
/// means nothing on another one and is not something to hand out.
fn export_text(name: &str, songs: &[TrackDto]) -> Result<(String, usize), String> {
    let tracks: Vec<FileSong> = songs
        .iter()
        .filter(|t| is_youtube(&t.key))
        .map(|t| FileSong {
            key: t.key.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration_ms: t.duration_ms,
        })
        .collect();
    let skipped = songs.len() - tracks.len();
    let file = PlaylistFile {
        format: FORMAT.into(),
        version: VERSION,
        name: name.to_string(),
        tracks,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    Ok((text, skipped))
}

/// Reads the text of a playlist file, keeping only what can be trusted.
fn import_text(text: &str) -> Result<Imported, String> {
    let not_ours = || "That file is not a Pyxee playlist.".to_string();
    let file: PlaylistFile = serde_json::from_str(text).map_err(|_| not_ours())?;
    if file.format != FORMAT {
        return Err(not_ours());
    }
    if file.version != VERSION {
        return Err("That playlist is in a format this Pyxee cannot read.".into());
    }
    if file.tracks.len() > MAX_SONGS {
        return Err(format!("That playlist has more than {MAX_SONGS} songs."));
    }
    let total = file.tracks.len();
    let mut seen = HashSet::new();
    let mut songs = Vec::new();
    for s in file.tracks {
        let title = plain(&s.title, MAX_TEXT_CHARS);
        if title.is_empty() || !is_youtube(&s.key) || !seen.insert(s.key.clone()) {
            continue;
        }
        let artist = plain(&s.artist, MAX_TEXT_CHARS);
        songs.push(TrackDto {
            key: s.key,
            title,
            artist: if artist.is_empty() {
                pyxee_core::UNKNOWN_ARTIST.to_string()
            } else {
                artist
            },
            duration_ms: s.duration_ms.filter(|ms| *ms <= MAX_DURATION_MS),
            // A picture address from a file is not followed: the cover is filled in when the song plays.
            thumbnail: None,
            album: None,
        });
    }
    if songs.is_empty() {
        return Err("That file has no songs Pyxee can play.".into());
    }
    let name = plain(&file.name, MAX_NAME_CHARS);
    Ok(Imported {
        name: if name.is_empty() {
            "Imported playlist".to_string()
        } else {
            name
        },
        skipped: total - songs.len(),
        songs,
    })
}

/// The name a saved file is offered under: letters, digits, spaces, `-` and `_` only.
pub(crate) fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem: String = stem.trim().chars().take(60).collect();
    if stem.is_empty() {
        "playlist".to_string()
    } else {
        stem
    }
}

/// A provider owns its document handle. For filesystem paths commit only after a complete write.
pub(crate) fn write_export(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if pyxee_sources::content::is_content(path) {
        use std::io::Write as _;
        pyxee_sources::content::create(path)?.write_all(bytes)
    } else {
        pyxee_shell::atomic::write(path, bytes)
    }
}

/// A place on this computer: a network path would be contacted with the person's credentials just to look for it.
pub(crate) fn is_local(path: &Path) -> bool {
    key::parse(&key::file(path)).is_some()
}

/// The text of a file chosen by the listener, refusing anything that is not a plain, small text file.
fn read_capped(path: &Path) -> Result<String, String> {
    let file =
        pyxee_sources::content::open(path).map_err(|e| format!("Could not open the file: {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("That is not a file.".into());
    }
    let too_big = || "That file is too big to be a playlist.".to_string();
    if meta.len() > MAX_FILE_BYTES {
        return Err(too_big());
    }
    let mut text = String::new();
    // One byte more than the cap is read, so a file that grew meanwhile is noticed.
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "That file is not a text file.".to_string())?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(too_big());
    }
    Ok(text)
}

/// What a playlist file is, for the pickers.
static PLAYLIST_FILE: picker::Filter = picker::Filter {
    name: "Pyxee playlist",
    extensions: &["json"],
};

/// What can be imported: a Pyxee playlist or a song list.
static IMPORTABLE: picker::Filter = picker::Filter {
    name: "Playlist or song list",
    extensions: &["json", "csv", "txt", "m3u", "m3u8"],
    // Document providers label these files loosely (a CSV can come as text/plain, an M3U as application/octet-stream),
    // so the picker offers them all and the file's own first bytes decide.
};

/// Playlist > Export: writes the playlist to a `.json` file chosen in the system's save dialog. Resolves to what to
/// tell the listener, or `None` when the dialog was closed without a choice.
#[tauri::command]
pub async fn playlist_export(app: AppHandle, id: i64) -> Result<Option<String>, String> {
    let playlist = {
        let state = app.state::<AppState>();
        let lib = state
            .library
            .lock()
            .map_err(|_| "The library is unavailable.".to_string())?;
        lib.playlist(id)?
    };
    let songs: Vec<TrackDto> = playlist.entries.iter().map(|e| e.track.clone()).collect();
    let (text, skipped) = export_text(&playlist.name, &songs)?;
    if skipped == songs.len() {
        return Err(format!(
            "No song of this playlist can be exported: songs on {} are left out.",
            crate::THIS_DEVICE
        ));
    }
    let file_name = format!("{}.json", file_stem(&playlist.name));
    let Some(picked) = picker::save(&app, "Save the playlist", file_name, &PLAYLIST_FILE).await?
    else {
        return Ok(None);
    };
    if !is_local(&picked.path) {
        return Err(format!("Choose a place on {}.", crate::THIS_DEVICE));
    }
    let shown = picked.name;
    let path = picked.path;
    tauri::async_runtime::spawn_blocking(move || {
        crate::playlist_file::write_export(&path, text.as_bytes())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("Could not save the file: {e}"))?;
    let kept = songs.len() - skipped;
    let noun = if kept == 1 { "song" } else { "songs" };
    let left_out = if skipped > 0 {
        format!(" {skipped} on {} left out.", crate::THIS_DEVICE)
    } else {
        String::new()
    };
    Ok(Some(format!("Saved {kept} {noun} to {shown}.{left_out}")))
}

/// Library > Import playlist: asks for a playlist file in the system's dialog and makes a new playlist of it: a Pyxee
/// playlist as it was, or a song list (CSV, M3U, text) matched song by song on `YouTube` Music.
/// `None` when the dialog was closed without a choice.
#[tauri::command]
pub async fn playlist_import(app: AppHandle) -> Result<Option<ImportedPlaylistDto>, String> {
    let Some(picked) = picker::open(
        &app,
        "Choose a playlist file or a song list",
        &IMPORTABLE,
        false,
    )
    .await?
    else {
        return Ok(None);
    };
    if !is_local(&picked.path) {
        return Err(format!("Choose a file on {}.", crate::THIS_DEVICE));
    }
    let stem = Path::new(&picked.name)
        .file_stem()
        .map_or_else(String::new, |s| plain(&s.to_string_lossy(), MAX_NAME_CHARS));
    let path = picked.path;
    let text = tauri::async_runtime::spawn_blocking(move || read_capped(&path))
        .await
        .map_err(|e| e.to_string())??;
    if !text.trim_start().starts_with('{') {
        return import_list(&app, &text, &stem).await.map(Some);
    }
    let imported = import_text(&text)?;
    let id = with_library(&app, |l| {
        l.create_playlist(&imported.name, &imported.songs, now_ms())
    })?;
    Ok(Some(ImportedPlaylistDto {
        id,
        name: imported.name,
        songs: u32::try_from(imported.songs.len()).unwrap_or(u32::MAX),
        skipped: u32::try_from(imported.skipped).unwrap_or(u32::MAX),
        stopped: None,
        retryable: None,
    }))
}

/// A song list: every listed song is searched on `YouTube` Music (progress goes to the window as it goes) and the
/// ones that are clearly found become a new playlist, named by the list, else by the file.
async fn import_list(
    app: &AppHandle,
    text: &str,
    file_stem: &str,
) -> Result<ImportedPlaylistDto, String> {
    let list = songlist::parse(text);
    if list.songs.is_empty() {
        return Err("That file names no songs. A song list is a CSV with a title column (and an artist column), an M3U, or a text with one \"Artist - Title\" per line.".into());
    }
    import_song_list(app, list, file_stem).await
}

/// Matches every song of `list` on `YouTube` Music (progress goes to the window as it goes) and makes a new playlist of
/// the ones that are clearly found, named by the list, else `fallback_name`. Also what a Spotify import ends in.
pub async fn import_song_list(
    app: &AppHandle,
    list: songlist::SongList,
    fallback_name: &str,
) -> Result<ImportedPlaylistDto, String> {
    import_matches(app, list, fallback_name, None).await
}

#[derive(Default)]
pub struct ImportState {
    cancel: AtomicBool,
    running: AtomicBool,
    retry: Mutex<Option<(i64, songlist::SongList)>>,
}

struct ActiveImport<'a>(&'a ImportState);

impl Drop for ActiveImport<'_> {
    fn drop(&mut self) {
        self.0.running.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub fn import_cancel(state: tauri::State<ImportState>) {
    state.cancel.store(true, Ordering::Release);
}

#[tauri::command]
pub async fn import_retry(app: AppHandle, id: i64) -> Result<ImportedPlaylistDto, String> {
    let list = app
        .state::<ImportState>()
        .retry
        .lock()
        .map_err(|_| "Import is unavailable.")?
        .as_ref()
        .filter(|(target, _)| *target == id)
        .map(|(_, list)| list.clone())
        .ok_or("There are no remaining songs to retry for this playlist.")?;
    import_matches(&app, list, "Imported playlist", Some(id)).await
}

async fn import_matches(
    app: &AppHandle,
    list: songlist::SongList,
    fallback_name: &str,
    target: Option<i64>,
) -> Result<ImportedPlaylistDto, String> {
    let state = app.state::<ImportState>();
    if state.running.swap(true, Ordering::AcqRel) {
        return Err("Another import is still running.".into());
    }
    let _active = ActiveImport(&state);
    state.cancel.store(false, Ordering::Release);
    let source = app.state::<AppState>().source.clone();
    let events = app.clone();
    let wanted = list.clone();
    let matched = tauri::async_runtime::spawn_blocking(move || {
        let state = events.state::<ImportState>();
        let progress = |done, total| {
            let dto = crate::dto::ProgressDto { done, total };
            if let Err(e) =
                crate::shell::emit_noted(&events, list_import::IMPORT_PROGRESS_EVENT, dto)
            {
                log::warn!("could not send the import progress: {e}");
            }
        };
        progress(0, u32::try_from(wanted.songs.len()).unwrap_or(u32::MAX));
        list_import::match_until(&*source, &wanted, list_import::PAUSE, progress, || {
            state.cancel.load(Ordering::Acquire)
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    if matched.songs.is_empty() && target.is_none() {
        return Err(match matched.stopped {
            Some(why) => format!("Nothing was imported: {why}"),
            None => "None of those songs could be found on YouTube Music.".into(),
        });
    }
    let name = plain(
        list.name.as_deref().unwrap_or(fallback_name),
        MAX_NAME_CHARS,
    );
    let name = if name.is_empty() {
        "Imported playlist".to_string()
    } else {
        name
    };
    let (id, added) = if let Some(id) = target {
        let result = with_library(app, |l| l.add_to_playlist(id, &matched.songs, now_ms()))?;
        (id, u32::try_from(result.added).unwrap_or(u32::MAX))
    } else {
        let id = with_library(app, |l| l.create_playlist(&name, &matched.songs, now_ms()))?;
        (id, u32::try_from(matched.songs.len()).unwrap_or(u32::MAX))
    };
    let retryable = !matched.retry.is_empty();
    let skipped = u32::try_from(matched.retry.len() + list.cut).unwrap_or(u32::MAX);
    *state.retry.lock().map_err(|_| "Import is unavailable.")? = retryable.then(|| {
        (
            id,
            songlist::SongList {
                songs: matched.retry,
                name: Some(name.clone()),
                cut: 0,
            },
        )
    });
    Ok(ImportedPlaylistDto {
        id,
        name,
        songs: added,
        skipped,
        stopped: matched.stopped,
        retryable: retryable.then_some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn locked_exports_remain_intact() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("pyxee-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["backup.json", "playlist.json"] {
            let path = dir.join(name);
            let original = b"original document";
            std::fs::write(&path, original).unwrap();
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(&path)
                .unwrap();
            assert!(write_export(&path, b"replacement").is_err());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            drop(lock);
            write_export(&path, b"replacement").unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    fn song(key: &str, title: &str) -> TrackDto {
        TrackDto {
            key: key.into(),
            title: title.into(),
            artist: "Artist".into(),
            duration_ms: Some(1000),
            thumbnail: Some("https://i.ytimg.com/vi/x/mq.jpg".into()),
            album: None,
        }
    }

    #[test]
    fn songs_on_this_pc_stay_out_of_a_file_and_the_rest_comes_back() {
        let songs = [
            song("yt:abc", "One"),
            song("file:C:\\Music\\two.mp3", "Two"),
        ];
        let (text, skipped) = export_text("Road trip", &songs).unwrap();
        assert_eq!(skipped, 1);
        assert!(!text.contains("Music"));
        assert!(!text.contains("ytimg"));
        let back = import_text(&text).unwrap();
        assert_eq!(back.name, "Road trip");
        assert_eq!(back.songs.len(), 1);
        assert_eq!(back.songs[0].key, "yt:abc");
        assert_eq!(back.songs[0].thumbnail, None);
        assert_eq!(back.skipped, 0);
    }

    #[test]
    fn what_a_file_says_is_checked_and_cleaned() {
        let text = r#"{"format":"pyxee-playlist","version":1,"name":"  Mix\u0007  ","tracks":[
            {"key":"yt:good_ID-1","title":"Fine\u0000 song","artist":"","durationMs":999999999999},
            {"key":"yt:good_ID-1","title":"Again","artist":"x"},
            {"key":"yt:../x","title":"Path","artist":"x"},
            {"key":"file:/etc/passwd","title":"File","artist":"x"},
            {"key":"https://evil.example/a","title":"Address","artist":"x"},
            {"key":"yt:ok2","title":"   ","artist":"x"}]}"#;
        let got = import_text(text).unwrap();
        assert_eq!(got.name, "Mix");
        assert_eq!(got.songs.len(), 1);
        assert_eq!(got.songs[0].title, "Fine song");
        assert_eq!(got.songs[0].artist, pyxee_core::UNKNOWN_ARTIST);
        assert_eq!(got.songs[0].duration_ms, None);
        assert_eq!(got.skipped, 5);
    }

    #[test]
    fn a_file_of_another_kind_is_refused() {
        assert!(import_text("not json").is_err());
        assert!(import_text(r#"{"format":"other","version":1,"tracks":[]}"#).is_err());
        assert!(import_text(r#"{"format":"pyxee-playlist","version":2,"tracks":[]}"#).is_err());
        assert!(import_text(r#"{"format":"pyxee-playlist","version":1,"tracks":[]}"#).is_err());
    }

    #[test]
    fn a_saved_file_name_has_nothing_that_could_move_it() {
        assert_eq!(file_stem("../../Mix: 1"), "______Mix_ 1");
        assert_eq!(file_stem("   "), "playlist");
    }
}
