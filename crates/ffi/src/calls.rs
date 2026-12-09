//! Every call the app can make, by name, with its arguments as a JSON object (camelCase, as the DTOs are written) and
//! its answer as JSON: `{"ok": <value>}` or `{"err": {"kind": .., "message": ..}}`. Each is one function of
//! `pyxee_runtime::api`, the same the desktop's commands call.

use crate::events::Events;
use pyxee_runtime::AppState;
use pyxee_runtime::api;
use pyxee_runtime::dto::{
    CommandDto, HistoryItemDto, PlaylistSnapshotDto, RemovedEntryDto, SearchErrorDto,
    SearchFilterDto, TrackDto,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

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
    "historyRemove",
    "historyRestore",
    "home",
    "refreshCovers",
];

/// Runs the call `method` with `arguments` (a JSON object; `null` for none).
///
/// `positionEvents` `{on}` is the app saying whether it shows the position: the queue drops position events while
/// nothing does ([`Events::set_positions`]).
pub fn call(
    state: &AppState,
    events: &Events,
    method: &str,
    arguments: Value,
) -> Result<Value, CallError> {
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
        "audioCache" => ok(api::audio_cache(state)),
        "audioCacheSetLimit" => ok(api::audio_cache_set_limit(
            state,
            args::<LimitMb>(method, a)?.limit_mb,
        )),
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
        "historyClear" => ok(api::history_clear(state).map_err(library_error)?),
        "historyRemove" => {
            ok(api::history_remove(state, &args::<Key>(method, a)?.key).map_err(library_error)?)
        }
        "historyRestore" => ok(
            api::history_restore(state, &args::<Items>(method, a)?.items).map_err(library_error)?,
        ),
        "home" => ok(api::home(state).map_err(library_error)?),
        "refreshCovers" => ok(api::refresh_covers(state).map_err(library_error)?),
        _ => Err(CallError::new(
            "unknown",
            format!("no call named {method:?}"),
        )),
    }
}

/// [`call`] with its answer written as the app reads it.
#[must_use]
pub fn call_json(state: &AppState, events: &Events, method: &str, arguments: &str) -> String {
    let parsed = if arguments.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str(arguments)
    };
    let answer = match parsed {
        Ok(a) => call(state, events, method, a),
        Err(e) => Err(CallError::new("arguments", format!("{method}: {e}"))),
    };
    match answer {
        Ok(v) => json!({ "ok": v }).to_string(),
        Err(e) => json!({ "err": e.to_json() }).to_string(),
    }
}
