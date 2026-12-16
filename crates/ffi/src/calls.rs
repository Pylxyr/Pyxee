//! Every call the app can make, by name, with its arguments as a JSON object (camelCase, as the DTOs are written) and
//! its answer as JSON: `{"ok": <value>}` or `{"err": {"kind": .., "message": ..}}`. Each is one function of
//! `pyxee_runtime::api`, the same the desktop's commands call.

use crate::events::Events;
use pyxee_runtime::AppState;
use pyxee_runtime::api;
use pyxee_runtime::dto::{
    CommandDto, DeviceSongDto, HistoryItemDto, PlaylistSnapshotDto, RemovedEntryDto,
    SavedReleaseDto, SearchErrorDto, SearchFilterDto, TrackDto,
};
use pyxee_sources::local::LocalTrack;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// A failed call, as the app receives it.
#[derive(Debug, PartialEq)]
pub struct CallError {
    /// `network`, `rateLimited`, ... as `SearchErrorKind` writes them for a source error; `library`, `arguments` or
    /// `unknown` otherwise.
    pub kind: String,
    pub message: String,
}

impl CallError {
    fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.to_string(),
            message: message.into(),
        }
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({ "kind": self.kind, "message": self.message })
    }
}

impl From<SearchErrorDto> for CallError {
    fn from(e: SearchErrorDto) -> Self {
        let kind = serde_json::to_value(e.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "other".to_string());
        Self {
            kind,
            message: e.message,
        }
    }
}

fn library_error(message: String) -> CallError {
    CallError::new("library", message)
}

fn args<T: DeserializeOwned>(method: &str, value: Value) -> Result<T, CallError> {
    serde_json::from_value(value).map_err(|e| CallError::new("arguments", format!("{method}: {e}")))
}

fn ok<T: serde::Serialize>(value: T) -> Result<Value, CallError> {
    serde_json::to_value(value).map_err(|e| CallError::new("unknown", e.to_string()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    query: String,
    filter: SearchFilterDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LyricsAsk {
    key: String,
    title: String,
    artist: String,
    duration_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyCount {
    key: String,
    count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdText {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdCount {
    id: String,
    count: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Id {
    id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Command {
    command: CommandDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Liked {
    track: TrackDto,
    liked: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewPlaylist {
    name: String,
    #[serde(default)]
    tracks: Vec<TrackDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rename {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddTo {
    id: i64,
    tracks: Vec<TrackDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    entry_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveEntry {
    entry_id: i64,
    to: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limit {
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    token: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Percent {
    percent: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct On {
    on: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seconds {
    seconds: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lufs {
    lufs: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LimitMb {
    limit_mb: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Eq {
    enabled: bool,
    preamp: i32,
    gains: Vec<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tune {
    tempo: u32,
    pitch: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Country {
    country: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prefix {
    prefix: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    params: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Name {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Video {
    key: String,
    max_height: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    snapshot: PlaylistSnapshotDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Removed {
    removed: RemovedEntryDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    items: Vec<HistoryItemDto>,
}

/// The engine as the calls reach it: its state, the queue of events for the app, and the phone's own songs.
pub struct Engine {
    pub state: Arc<AppState>,
    pub events: Arc<Events>,
    /// The songs on the phone, as the app last read them from the media store (`setDeviceSongs`): what Library's
    /// Albums and Artists show besides the saved songs.
    pub device: Mutex<Vec<LocalTrack>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Songs {
    songs: Vec<DeviceSongDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntryIds {
    entry_ids: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemovedMany {
    removed: Vec<RemovedEntryDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Order {
    id: i64,
    entry_ids: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumOf {
    title: String,
    artist: String,
    release_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Release {
    id: String,
    title: String,
    artist: String,
    #[serde(default)]
    subtitle: String,
    thumbnail: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    release: SavedReleaseDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bounds {
    bounds: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Keep {
    list: String,
    keep: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metered {
    metered: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Text {
    text: String,
}

/// The names [`call`] answers to, for the app's tests and for a clear error.
pub const METHODS: &[&str] = &[
    "dispatch",
    "positionEvents",
    "state",
    "setVolume",
    "setLeveling",
    "setLevelTarget",
    "setCrossfade",
    "setAutomix",
    "setEq",
    "setTune",
    "audioCache",
    "audioCacheSetLimit",
    "audioCacheClear",
    "search",
    "searchFilters",
    "linkTrack",
    "suggest",
    "related",
    "videoStreams",
    "explore",
    "genres",
    "genre",
    "playlistTracks",
    "artist",
    "charts",
    "station",
    "artistFind",
    "library",
    "setLiked",
    "liked",
    "playlistCreate",
    "playlistRename",
    "playlistDelete",
    "playlistRestore",
    "playlistAdd",
    "playlist",
    "playlistRemoveEntry",
    "playlistRestoreEntry",
    "playlistMoveEntry",
    "history",
    "historyClear",
    "historyUndoClear",
    "historyRemove",
    "historyRestore",
    "home",
    "levels",
    "picksHide",
    "picksUnhide",
    "refreshCovers",
    "playlistRemoveEntries",
    "playlistRestoreEntries",
    "playlistSetOrder",
    "setDeviceSongs",
    "albums",
    "album",
    "artists",
    "albumPlaylist",
    "releaseSave",
    "releaseForget",
    "releaseRestore",
    "review",
    "smartLists",
    "offline",
    "offlineKeep",
    "setFetchAheadOnMetered",
    "setMetered",
    "saveSession",
    "lyrics",
    "backupMake",
    "restoreRead",
    "restoreCancel",
    "restoreApply",
    "restoreUndo",
];

/// Runs the call `method` with `arguments` (a JSON object; `null` for none).
///
/// `positionEvents` `{on}` is the app saying whether it shows the position: the queue drops position events while
/// nothing does ([`Events::set_positions`]).
pub fn call(engine: &Engine, method: &str, arguments: Value) -> Result<Value, CallError> {
    let state: &AppState = &engine.state;
    let events = &engine.events;
    let device = || {
        engine
            .device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    };
    let a = arguments;
    match method {
        "positionEvents" => {
            events.set_positions(args::<On>(method, a)?.on);
            ok(())
        }
        "dispatch" => {
            let c: Command = args(method, a)?;
            api::dispatch(state, c.command);
            ok(())
        }
        "state" => ok(api::player_state(state)),
        "setVolume" => {
            api::set_volume(state, args::<Percent>(method, a)?.percent);
            ok(())
        }
        "setLeveling" => {
            api::set_leveling(state, args::<On>(method, a)?.on);
            ok(())
        }
        "setLevelTarget" => {
            api::set_level_target(state, args::<Lufs>(method, a)?.lufs);
            ok(())
        }
        "setCrossfade" => {
            api::set_crossfade(state, args::<Seconds>(method, a)?.seconds);
            ok(())
        }
        "setAutomix" => {
            api::set_automix(state, args::<On>(method, a)?.on);
            ok(())
        }
        "setEq" => {
            let eq = args::<Eq>(method, a)?;
            api::set_eq(state, eq.enabled, eq.preamp, &eq.gains);
            ok(())
        }
        "setTune" => {
            let t = args::<Tune>(method, a)?;
            api::set_tune(state, t.tempo, t.pitch);
            ok(())
        }
        "audioCache" => ok(api::audio_cache(state)),
        "audioCacheSetLimit" => ok(api::audio_cache_set_limit(
            state,
            args::<LimitMb>(method, a)?.limit_mb,
        )
        .map_err(library_error)?),
        "audioCacheClear" => ok(api::audio_cache_clear(state)),
        "search" => {
            let s: Search = args(method, a)?;
            ok(api::search(state, &s.query, s.filter)?)
        }
        "searchFilters" => ok(api::search_filters(state)),
        "linkTrack" => ok(api::link_track(state, &args::<Key>(method, a)?.key)?),
        "suggest" => ok(api::suggest(state, &args::<Prefix>(method, a)?.prefix)),
        "related" => {
            let k: KeyCount = args(method, a)?;
            ok(api::related(state, &k.key, k.count)?)
        }
        "videoStreams" => {
            let v: Video = args(method, a)?;
            ok(api::video_streams(state, &v.key, v.max_height)?)
        }
        "explore" => ok(api::explore(state)?),
        "genres" => ok(api::genres(state)?),
        "genre" => ok(api::genre(state, &args::<Params>(method, a)?.params)?),
        "playlistTracks" => ok(api::playlist_tracks(state, &args::<IdText>(method, a)?.id)?),
        "artist" => ok(api::artist(state, &args::<IdText>(method, a)?.id)?),
        "charts" => ok(api::charts(
            state,
            args::<Country>(method, a)?.country.as_deref(),
        )?),
        "station" => {
            let s: IdCount = args(method, a)?;
            ok(api::station(state, &s.id, s.count)?)
        }
        "artistFind" => ok(api::artist_find(state, &args::<Name>(method, a)?.name)?),
        "library" => ok(api::library(state).map_err(library_error)?),
        "setLiked" => {
            let l: Liked = args(method, a)?;
            ok(api::set_liked(state, &l.track, l.liked).map_err(library_error)?)
        }
        "liked" => ok(api::liked(state).map_err(library_error)?),
        "playlistCreate" => {
            let p: NewPlaylist = args(method, a)?;
            ok(api::playlist_create(state, &p.name, &p.tracks).map_err(library_error)?)
        }
        "playlistRename" => {
            let r: Rename = args(method, a)?;
            ok(api::playlist_rename(state, r.id, &r.name).map_err(library_error)?)
        }
        "playlistDelete" => {
            ok(api::playlist_delete(state, args::<Id>(method, a)?.id).map_err(library_error)?)
        }
        "playlistRestore" => ok(api::playlist_restore(
            state,
            &args::<Snapshot>(method, a)?.snapshot,
        )
        .map_err(library_error)?),
        "playlistAdd" => {
            let p: AddTo = args(method, a)?;
            ok(api::playlist_add(state, p.id, &p.tracks).map_err(library_error)?)
        }
        "playlist" => ok(api::playlist(state, args::<Id>(method, a)?.id).map_err(library_error)?),
        "playlistRemoveEntry" => ok(api::playlist_remove_entry(
            state,
            args::<Entry>(method, a)?.entry_id,
        )
        .map_err(library_error)?),
        "playlistRestoreEntry" => ok(api::playlist_restore_entry(
            state,
            &args::<Removed>(method, a)?.removed,
        )
        .map_err(library_error)?),
        "playlistMoveEntry" => {
            let m: MoveEntry = args(method, a)?;
            ok(api::playlist_move_entry(state, m.entry_id, m.to).map_err(library_error)?)
        }
        "history" => {
            ok(api::history(state, args::<Limit>(method, a)?.limit).map_err(library_error)?)
        }
        "historyClear" => ok(api::history_clear(&engine.state).map_err(library_error)?),
        "historyUndoClear" => ok(
            api::history_undo_clear(state, args::<Token>(method, a)?.token)
                .map_err(library_error)?,
        ),
        "historyRemove" => {
            ok(api::history_remove(state, &args::<Key>(method, a)?.key).map_err(library_error)?)
        }
        "historyRestore" => ok(
            api::history_restore(state, &args::<Items>(method, a)?.items).map_err(library_error)?,
        ),
        "home" => ok(api::home(state).map_err(library_error)?),
        "levels" => ok(api::levels()),
        "picksHide" => {
            ok(api::picks_hide(state, &args::<Key>(method, a)?.key).map_err(library_error)?)
        }
        "picksUnhide" => {
            ok(api::picks_unhide(state, &args::<Key>(method, a)?.key).map_err(library_error)?)
        }
        "refreshCovers" => ok(api::refresh_covers(state).map_err(library_error)?),
        "playlistRemoveEntries" => ok(api::playlist_remove_entries(
            state,
            &args::<EntryIds>(method, a)?.entry_ids,
        )
        .map_err(library_error)?),
        "playlistRestoreEntries" => ok(api::playlist_restore_entries(
            state,
            &args::<RemovedMany>(method, a)?.removed,
        )
        .map_err(library_error)?),
        "playlistSetOrder" => {
            let o: Order = args(method, a)?;
            ok(api::playlist_set_order(state, o.id, &o.entry_ids).map_err(library_error)?)
        }
        "setDeviceSongs" => {
            let songs = args::<Songs>(method, a)?.songs;
            *engine
                .device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                songs.into_iter().map(LocalTrack::from).collect();
            ok(())
        }
        "albums" => ok(api::albums(state, &device()).map_err(library_error)?),
        "album" => ok(
            api::album(state, &args::<Key>(method, a)?.key, &device()).map_err(library_error)?
        ),
        "artists" => ok(api::artists(state, &device()).map_err(library_error)?),
        "albumPlaylist" => {
            let q: AlbumOf = args(method, a)?;
            ok(api::album_playlist(
                state,
                &q.title,
                &q.artist,
                q.release_id.as_deref(),
            )?)
        }
        "releaseSave" => {
            let r: Release = args(method, a)?;
            ok(
                api::release_save(state, r.id, r.title, r.artist, r.subtitle, r.thumbnail)
                    .map_err(library_error)?,
            )
        }
        "releaseForget" => ok(
            api::release_forget(state, &args::<IdText>(method, a)?.id).map_err(library_error)?
        ),
        "releaseRestore" => ok(
            api::release_restore(state, &args::<Saved>(method, a)?.release)
                .map_err(library_error)?,
        ),
        "review" => {
            ok(api::review(state, &args::<Bounds>(method, a)?.bounds).map_err(library_error)?)
        }
        "smartLists" => ok(api::smart_lists(state).map_err(library_error)?),
        "offline" => ok(api::offline(state)),
        "offlineKeep" => {
            let k: Keep = args(method, a)?;
            ok(api::offline_keep(state, &k.list, k.keep).map_err(library_error)?)
        }
        "lyrics" => {
            let l: LyricsAsk = args(method, a)?;
            ok(api::lyrics(
                state,
                &l.key,
                &l.title,
                &l.artist,
                l.duration_ms,
            ))
        }
        "saveSession" => {
            api::save_session(state);
            ok(())
        }
        "setMetered" => {
            api::set_metered(state, args::<Metered>(method, a)?.metered);
            ok(())
        }
        "setFetchAheadOnMetered" => {
            api::set_fetch_ahead_on_metered(state, args::<On>(method, a)?.on);
            ok(())
        }
        // The app writes the text to the file the listener chose (the document picker), and reads one back for a
        // restore: the engine never sees where the file is.
        "backupMake" => {
            let (text, holds) =
                pyxee_runtime::library_backup::make(state).map_err(library_error)?;
            ok(json!({ "text": text, "holds": holds }))
        }
        "restoreRead" => ok(pyxee_runtime::library_backup::restore_read(
            state,
            args::<Text>(method, a)?.text.as_bytes(),
        )
        .map_err(library_error)?),
        "restoreCancel" => {
            pyxee_runtime::library_backup::restore_cancel(state);
            ok(())
        }
        "restoreApply" => {
            ok(pyxee_runtime::library_backup::restore_apply(state).map_err(library_error)?)
        }
        "restoreUndo" => {
            ok(pyxee_runtime::library_backup::restore_undo(state).map_err(library_error)?)
        }
        _ => Err(CallError::new(
            "unknown",
            format!("no call named {method:?}"),
        )),
    }
}

/// [`call`] with its answer written as the app reads it.
#[must_use]
pub fn call_json(engine: &Engine, method: &str, arguments: &str) -> String {
    let parsed = if arguments.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str(arguments)
    };
    let answer = match parsed {
        Ok(a) => call(engine, method, a),
        Err(e) => Err(CallError::new("arguments", format!("{method}: {e}"))),
    };
    match answer {
        Ok(v) => json!({ "ok": v }).to_string(),
        Err(e) => json!({ "err": e.to_json() }).to_string(),
    }
}
