//! Last.fm scrobbling through Last.fm's official web API (<https://www.last.fm/api>): "now playing" when a song
//! starts, and a scrobble once it has been listened to long enough (half of it or four minutes, whichever comes
//! first; never a song of 30 seconds or less).
//!
//! Like Discord presence, everything that decides something is a pure function or struct (`Tracker`, `sign`,
//! `parse_credential`, `parse_response` ...) and the only part that talks to the network is the `pyxee-lastfm`
//! thread. `on_state` runs on whatever thread publishes player state, so it never touches the network: it only
//! hands small messages to that thread, which also keeps the scrobbles Last.fm could not take yet and retries them
//! with a bounded back-off.
//!
//! The application's key and shared secret are built into the release (`PYXEE_LASTFM_API_KEY` and
//! `PYXEE_LASTFM_API_SECRET` when it was built; there is no setting or variable for users), like the Discord
//! application ID. The user signs in with Last.fm's desktop flow: the browser opens, they allow Pyxee, and Last.fm
//! answers with a session key that does not expire. Only that key is kept (in the Windows Credential Manager or the Linux keyring, see
//! `vault`; an older version kept it in `shell.json`); the password never reaches Pyxee. The log never contains a key,
//! the secret, a token or a signature. No message to the listener does either, except one: when the browser cannot be
//! opened, they are shown the sign-in page's address (which holds the application key and the request token) so they can
//! open it themselves; that message is not logged.

use crate::dto::TrackDto;
use md5::{Digest, Md5};
use pyxee_core::UNKNOWN_ARTIST;
use pyxee_shell::progress::Phase;
use serde_json::Value;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The name of the session key's entry in the Windows Credential Manager. The uninstaller removes the same entry when
/// "Delete app data" is ticked (`installer/hooks.nsh`; a test keeps the two names alike).
const VAULT_TARGET: &str = "Pyxee Last.fm session";
const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const AUTH_URL: &str = "https://www.last.fm/api/auth/";

/// Last.fm only counts songs longer than this.
const MIN_SONG_MS: u64 = 30_000;
/// A song counts once half of it was heard, or this much of it, whichever comes first.
const MAX_LISTEN_MS: u64 = 4 * 60 * 1000;
/// A position that moved on by more than this between two states is a seek (or a stall), not listening.
const MAX_STEP_MS: u64 = 5_000;
/// A position back within the first seconds, from at least this far in, is the song starting over (repeat one, or
/// a seek to the start), which is a new listen.
const RESTART_WITHIN_MS: u64 = 5_000;
const RESTART_FROM_MS: u64 = 10_000;
/// Last.fm takes at most 50 scrobbles in one request.
const BATCH_MAX: usize = 50;
/// Scrobbles kept while Last.fm cannot be reached; the oldest go first.
const PENDING_MAX: usize = 500;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_MIN: Duration = Duration::from_secs(5);
const BACKOFF_MAX: Duration = Duration::from_mins(5);
/// How often Last.fm is asked whether the user has allowed Pyxee yet, and for how long.
const AUTH_POLL: Duration = Duration::from_secs(3);
const AUTH_WINDOW: Duration = Duration::from_mins(10);
/// Asking for the request token is tried this many times (a second apart) before signing in is given up.
const TOKEN_TRIES: u32 = 3;
const TOKEN_RETRY_WAIT: Duration = Duration::from_secs(1);
/// How long quitting waits for the last scrobbles to be sent before giving up on them.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------------------------------------------------------
// Pure decisions
// ---------------------------------------------------------------------------------------------------------------

/// A Last.fm API key or shared secret is 32 hexadecimal characters. Anything else is not one.
pub fn parse_credential(raw: &str) -> Option<String> {
    let v = raw.trim();
    (v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit())).then(|| v.to_owned())
}

/// The application's credentials. No `Debug`, so nothing can print them by accident.
#[derive(Clone)]
struct App {
    key: String,
    secret: String,
}

/// The credentials built into this release. A build without them has scrobbling unavailable; one with only one of
/// them, or an invalid one, is an error. The error never contains the values.
fn resolve_app(key: Option<&str>, secret: Option<&str>) -> Result<Option<App>, String> {
    fn given(v: Option<&str>) -> Option<&str> {
        v.filter(|s| !s.trim().is_empty())
    }
    match (given(key), given(secret)) {
        (None, None) => Ok(None),
        (Some(k), Some(s)) => match (parse_credential(k), parse_credential(s)) {
            (Some(key), Some(secret)) => Ok(Some(App { key, secret })),
            _ => Err(
                "the Last.fm application key or secret built into this release is not valid (32 hexadecimal characters each)"
                    .to_string(),
            ),
        },
        _ => Err("this release has only one of the Last.fm application key and secret".to_string()),
    }
}

/// Last.fm's request signature: the parameters sorted by name, each written as its name followed by its value,
/// then the shared secret, all hashed with MD5. `format` and `callback` are not part of it.
// Last.fm mandates MD5 over sorted parameters plus the shared secret. Finding a collision for
// two attacker-chosen inputs does not give the signature of a chosen request with that unknown suffix.
fn sign(params: &[(String, String)], secret: &str) -> String {
    let mut sorted: Vec<&(String, String)> = params
        .iter()
        .filter(|(k, _)| k != "format" && k != "callback")
        .collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = Md5::new();
    for (k, v) in sorted {
        hash.update(k.as_bytes());
        hash.update(v.as_bytes());
    }
    hash.update(secret.as_bytes());
    // md-5 0.11 digests no longer print as hex by themselves.
    hash.finalize().iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

/// Where the session key is kept: the Windows Credential Manager or the Linux keyring (see `super::vault`), under
/// `VAULT_TARGET`. Without one there is no vault: `store` says so and the caller keeps the key in the settings file.
pub mod vault {
    use super::VAULT_TARGET;

    /// Saves the key, replacing the one that was there.
    pub fn store(key: &str) -> Result<(), String> {
        crate::shell::vault::store(VAULT_TARGET, key)
    }

    /// The saved key, if there is one.
    pub fn load() -> Option<String> {
        crate::shell::vault::load(VAULT_TARGET)
    }

    /// Forgets the key (nothing happens when there is none).
    pub fn forget() -> Result<(), String> {
        crate::shell::vault::forget(VAULT_TARGET)
    }
}

/// What Last.fm is told about a song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
}

/// A song that was listened to, with the unix time (seconds) it started playing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scrobble {
    song: Song,
    timestamp: i64,
}

/// Last.fm does not accept a listen older than two weeks.
const MAX_AGE_SECS: i64 = 14 * 24 * 60 * 60;

/// How a waiting scrobble is kept on disk.
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedScrobble {
    title: String,
    artist: String,
    duration_ms: Option<u64>,
    timestamp: i64,
}

/// What was waiting when the app last ended (listens made offline, say), without what Last.fm would refuse as too
/// old, and never more than `PENDING_MAX`. A missing or unreadable file is an empty queue, not an error.
fn load_queue(path: &Path, now: i64) -> VecDeque<Scrobble> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return VecDeque::new();
    };
    let saved: Vec<SavedScrobble> = serde_json::from_str(&text).unwrap_or_default();
    let mut queue: VecDeque<Scrobble> = saved
        .into_iter()
        .filter(|s| s.timestamp > now - MAX_AGE_SECS && s.timestamp <= now + 60)
        .map(|s| Scrobble {
            song: Song {
                title: s.title,
                artist: s.artist,
                duration_ms: s.duration_ms,
            },
            timestamp: s.timestamp,
        })
        .collect();
    while queue.len() > PENDING_MAX {
        queue.pop_front();
    }
    queue
}

/// Writes the waiting scrobbles (an empty queue removes the file).
fn save_queue(path: &Path, queue: &VecDeque<Scrobble>) {
    if queue.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let saved: Vec<SavedScrobble> = queue
        .iter()
        .map(|s| SavedScrobble {
            title: s.song.title.clone(),
            artist: s.song.artist.clone(),
            duration_ms: s.song.duration_ms,
            timestamp: s.timestamp,
        })
        .collect();
    let Ok(json) = serde_json::to_vec(&saved) else {
        return;
    };
    if let Err(e) = pyxee_shell::atomic::write(path, &json) {
        log::debug!("last.fm: could not save the waiting scrobbles: {e}");
    }
}

/// The song for a track, or `None` when Last.fm should not hear about it: no title, no known artist (it would
/// become an "Unknown artist" in the listener's history), or a length of 30 seconds or less.
fn song_of(t: &TrackDto) -> Option<Song> {
    let title = t.title.trim();
    let artist = t.artist.trim();
    if title.is_empty() || artist.is_empty() || artist.eq_ignore_ascii_case(UNKNOWN_ARTIST) {
        return None;
    }
    let duration_ms = t.duration_ms.filter(|d| *d > 0);
    if duration_ms.is_some_and(|d| d <= MIN_SONG_MS) {
        return None;
    }
    let (title, artist) = clean_song(title, artist);
    Some(Song {
        title,
        artist,
        duration_ms,
    })
}

/// What `YouTube` adds after a channel's name that is not part of the artist's (compared without regard to case).
const CHANNEL_SUFFIXES: &[&str] = &[
    " - Topic",
    " Official YouTube Channel",
    " Official YouTube",
    " Official Channel",
    " Official",
    " VEVO",
    "VEVO",
];
/// What an uploader adds after a song's title.
const TITLE_SUFFIXES: &[&str] = &[
    " Official Music Video",
    " Official Video",
    " Official MV",
    " Official Audio",
    " Official Lyric Video",
    " Lyric Video",
    " Music Video",
    " MV",
];
/// Words that mark `Title - Other` as a version of the song (so it is kept) and not a second name for it.
const VERSION_WORDS: &[&str] = &[
    "remix",
    "ver",
    "version",
    "live",
    "acoustic",
    "instrumental",
    "edit",
    "mix",
    "cover",
    "reprise",
    "remaster",
];

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(suffix.len())?;
    if !s.is_char_boundary(at) {
        return None;
    }
    let (head, tail) = s.split_at(at);
    tail.eq_ignore_ascii_case(suffix).then_some(head)
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix.is_empty() || s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    let (head, tail) = s.split_at(prefix.len());
    head.eq_ignore_ascii_case(prefix).then_some(tail)
}

/// The name Last.fm knows an artist by: the first of `A / B`, without a channel's " - Topic" or "Official `YouTube`
/// Channel". Falls back to what was given when nothing is left.
fn clean_artist(raw: &str) -> String {
    let mut name = raw.split(" / ").next().unwrap_or(raw).trim();
    loop {
        let before = name.len();
        for suffix in CHANNEL_SUFFIXES {
            if let Some(rest) = strip_suffix_ci(name, suffix) {
                name = rest.trim_end();
            }
        }
        if name.len() == before {
            break;
        }
    }
    if name.is_empty() {
        raw.trim().to_owned()
    } else {
        name.to_owned()
    }
}

/// Whether text in brackets is something an uploader adds ("Official Video", "MV", "Lyric Video") and not part of the
/// song's name ("feat. ...", "Remix").
fn is_noise(inner: &str) -> bool {
    let lower = inner.to_lowercase();
    [
        "official",
        "music video",
        "lyric",
        "audio",
        "visualizer",
        "m/v",
    ]
    .iter()
    .any(|w| lower.contains(w))
        || lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w == "mv")
}

/// `title` without brackets that only hold noise.
fn without_noise_brackets(title: &str) -> String {
    const PAIRS: [(char, char); 4] = [
        ('(', ')'),
        ('[', ']'),
        ('\u{3010}', '\u{3011}'),
        ('\u{ff08}', '\u{ff09}'),
    ];
    let mut out = title.to_owned();
    'again: loop {
        for (open, close) in PAIRS {
            let Some(start) = out.find(open) else {
                continue;
            };
            let after = start + open.len_utf8();
            let Some(len) = out[after..].find(close) else {
                continue;
            };
            if is_noise(&out[after..after + len]) {
                out.replace_range(start..after + len + close.len_utf8(), "");
                continue 'again;
            }
        }
        return out;
    }
}

/// Whether one name is (part of) the other, ignoring case.
fn names_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase());
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

/// The title and artist as Last.fm will know them. `YouTube` titles carry the uploader's decoration: the artist
/// again ("natori - Overdose"), a romanisation ("はいよろこんで - Hai Yorokonde"), a tag ("(Official Video)", "【MV】"),
/// or the song inside brackets ("YOASOBI「アンコール」Official MV"). Last.fm matches a song by exact names, so all of
/// that is taken off; a title that would be left empty is kept as it was.
fn clean_song(title: &str, artist: &str) -> (String, String) {
    let mut artist_out = clean_artist(artist);
    let mut names: Vec<&str> = artist.split(" / ").map(str::trim).collect();
    names.push(artist.trim());
    let mut t = title.trim().to_owned();

    // "Artist「Song」Official MV": the song is what is inside the brackets, the artist what is before them.
    if let (Some(open), Some(close)) = (t.find('\u{300c}'), t.find('\u{300d}')) {
        let inner_start = open + '\u{300c}'.len_utf8();
        if inner_start < close {
            let outside = t[..open].trim().to_owned();
            if outside.is_empty() || names_overlap(&outside, artist) {
                let inner = t[inner_start..close].trim().to_owned();
                if !inner.is_empty() {
                    if !outside.is_empty() {
                        artist_out = outside;
                    }
                    t = inner;
                }
            }
        }
    }

    t = without_noise_brackets(&t);
    loop {
        let before = t.len();
        for suffix in TITLE_SUFFIXES {
            if let Some(rest) = strip_suffix_ci(t.trim_end(), suffix) {
                t = rest
                    .trim_end()
                    .trim_end_matches(['-', '\u{2013}', '|', '/', '\u{ff5c}', ' '])
                    .to_owned();
            }
        }
        if t.len() == before {
            break;
        }
    }

    // "Artist - Song" (also with a dash, colon or bar): the artist is already known.
    for name in names
        .iter()
        .copied()
        .chain(std::iter::once(artist_out.as_str()))
    {
        if let Some(rest) = strip_prefix_ci(&t, name) {
            let rest = rest.trim_start();
            if let Some(song) =
                rest.strip_prefix(['-', '\u{2013}', '\u{2014}', ':', '|', '\u{ff5c}'])
                && !song.trim().is_empty()
            {
                t = song.trim().to_owned();
                break;
            }
        }
    }

    // "はいよろこんで - Hai Yorokonde": the same name twice, in Japanese and in letters; Last.fm has the first.
    if let Some((left, right)) = t.split_once(" - ") {
        let lower = right.to_lowercase();
        let is_version = lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| VERSION_WORDS.contains(&w));
        if !left.is_ascii() && right.is_ascii() && !is_version && !left.trim().is_empty() {
            t = left.trim().to_owned();
        }
    }

    let t = t.trim();
    let title_out = if t.is_empty() { title.trim() } else { t };
    (title_out.to_owned(), artist_out)
}

/// How much of the song has to be heard before it is scrobbled.
fn threshold_ms(song: &Song) -> u64 {
    song.duration_ms
        .map_or(MAX_LISTEN_MS, |d| (d / 2).min(MAX_LISTEN_MS))
}

/// What the tracker decides the worker should send.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    NowPlaying(Song),
    Scrobble(Scrobble),
}

/// One listen in progress.
struct Current {
    id: u64,
    /// Unix seconds when it started playing.
    started: i64,
    listened_ms: u64,
    last_pos: u64,
    announced: bool,
    scrobbled: bool,
}

/// Turns the player states `shell::on_state` receives into "now playing" and scrobbles. Time heard only counts
/// while the song is audible and the position moves on normally, so pausing, buffering and seeking add nothing.
#[derive(Default)]
struct Tracker {
    current: Option<Current>,
}

impl Tracker {
    /// `id` is the queue entry that is current (so the same song twice in a row is two listens), `now` is unix
    /// seconds.
    fn observe(
        &mut self,
        phase: Phase,
        id: Option<u64>,
        track: Option<&TrackDto>,
        position_ms: u64,
        now: i64,
    ) -> Vec<Action> {
        let (Some(id), Some(track), true) = (
            id,
            track,
            matches!(phase, Phase::Loading | Phase::Playing | Phase::Paused),
        ) else {
            self.current = None;
            return Vec::new();
        };
        if phase == Phase::Loading {
            // Resolving or buffering says nothing about listening; only another song ends the listen in progress.
            if self.current.as_ref().is_some_and(|c| c.id != id) {
                self.current = None;
            }
            return Vec::new();
        }
        let same_listen = self.current.as_ref().is_some_and(|c| {
            c.id == id && !(c.last_pos >= RESTART_FROM_MS && position_ms <= RESTART_WITHIN_MS)
        });
        if !same_listen {
            self.current = None;
        }
        let playing = phase == Phase::Playing;
        if self.current.is_none() {
            if !playing {
                return Vec::new(); // a listen starts when the song becomes audible
            }
            self.current = Some(Current {
                id,
                started: now.saturating_sub(i64::try_from(position_ms / 1000).unwrap_or(0)),
                listened_ms: 0,
                last_pos: position_ms,
                announced: false,
                scrobbled: false,
            });
        }
        let Some(cur) = self.current.as_mut() else {
            return Vec::new();
        };
        if playing && position_ms > cur.last_pos && position_ms - cur.last_pos <= MAX_STEP_MS {
            cur.listened_ms += position_ms - cur.last_pos;
        }
        cur.last_pos = position_ms;

        let mut out = Vec::new();
        if let Some(song) = song_of(track) {
            if playing && !cur.announced {
                cur.announced = true;
                out.push(Action::NowPlaying(song.clone()));
            }
            if !cur.scrobbled && cur.listened_ms >= threshold_ms(&song) {
                cur.scrobbled = true;
                out.push(Action::Scrobble(Scrobble {
                    song,
                    timestamp: cur.started,
                }));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Talking to Last.fm
// ---------------------------------------------------------------------------------------------------------------

/// Why a request did not work.
#[derive(Debug, PartialEq, Eq)]
enum ApiError {
    /// Last.fm answered with an error code (<https://www.last.fm/api/errorcodes>).
    Api { code: u32, message: String },
    /// Last.fm could not be reached, or answered with a server error.
    Network(String),
    /// The answer was not what the API documents.
    Parse(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Api { code, message } => write!(f, "Last.fm error {code}: {message}"),
            Self::Network(why) => write!(f, "Last.fm could not be reached ({why})"),
            Self::Parse(why) => write!(f, "unexpected answer from Last.fm ({why})"),
        }
    }
}

/// What to do about a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Probably temporary: try again later.
    Retry,
    /// Last.fm no longer accepts the saved session: the user has to sign in again.
    SessionLost,
    /// Trying again cannot help (a wrong or suspended application key, a bad signature, ...).
    Fatal,
}

impl ApiError {
    fn outcome(&self) -> Outcome {
        match self {
            // Api codes 8 operation failed, 11 service offline, 16 temporarily unavailable, 29 rate limit exceeded.
            Self::Network(_)
            | Self::Parse(_)
            | Self::Api {
                code: 8 | 11 | 16 | 29,
                ..
            } => Outcome::Retry,
            // 9 invalid session key.
            Self::Api { code: 9, .. } => Outcome::SessionLost,
            Self::Api { .. } => Outcome::Fatal,
        }
    }
}

/// The JSON of an answer, or why there is none. Last.fm reports errors as `{"error": 9, "message": "..."}`, with
/// an HTTP status that is not always 200.
fn parse_response(status: u16, body: &str) -> Result<Value, ApiError> {
    let value: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) if status >= 500 || status == 429 => {
            return Err(ApiError::Network(format!("HTTP {status}, {e}")));
        }
        Err(e) => return Err(ApiError::Parse(e.to_string())),
    };
    // Last.fm sends a number. A numeric string is read the same way, and any other `error` still counts as a failure
    // (code 0), so its message reaches the log instead of the answer being mistaken for a good one.
    if let Some(err) = value.get("error").filter(|e| !e.is_null()) {
        let code = err
            .as_u64()
            .or_else(|| err.as_str().and_then(|s| s.trim().parse().ok()))
            .unwrap_or(0);
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("no message")
            .to_owned();
        return Err(ApiError::Api {
            code: u32::try_from(code).unwrap_or(u32::MAX),
            message,
        });
    }
    if status >= 400 {
        return Err(ApiError::Network(format!("HTTP {status}")));
    }
    Ok(value)
}

/// An unauthorized request token. Last.fm documents 32 hexadecimal characters, but anything printable without
/// spaces is taken (it is percent-encoded where it goes into an address), so an unusual token does not stop the
/// sign-in. The error says what was wrong with it, never what it was.
fn parse_token(v: &Value) -> Result<String, ApiError> {
    let raw = match v.get("token") {
        None => {
            return Err(ApiError::Parse(format!(
                "no request token; the answer holds: {}",
                shape(v)
            )));
        }
        Some(Value::String(s)) => s.trim(),
        Some(_) => return Err(ApiError::Parse("the request token is not text".into())),
    };
    let chars = raw.chars().count();
    if raw.is_empty() {
        Err(ApiError::Parse("the request token is empty".into()))
    } else if raw.len() > 128 {
        Err(ApiError::Parse(format!(
            "the request token is too long ({chars} characters)"
        )))
    } else if !raw.bytes().all(|b| b.is_ascii_graphic()) {
        Err(ApiError::Parse(format!(
            "the request token has spaces or characters that are not plain ASCII ({chars} characters)"
        )))
    } else {
        Ok(raw.to_owned())
    }
}

/// `s` written for the query part of an address: everything but letters, digits and `-_.~` becomes `%XX`.
fn encode_component(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0f)]));
        }
    }
    out
}

/// What an answer looked like, for the log: an object's key names, never its values (they can hold tokens and keys).
fn shape(v: &Value) -> String {
    match v {
        Value::Object(m) if m.is_empty() => "an empty object".into(),
        Value::Object(m) => m
            .keys()
            .take(8)
            .map(|k| k.chars().take(30).collect::<String>())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(_) => "an array".into(),
        _ => "something that is not an object".into(),
    }
}

/// The session key and the user's name from `auth.getSession`.
fn parse_session(v: &Value) -> Result<(String, String), ApiError> {
    let text = |p: &str| {
        v.pointer(p)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    match (text("/session/key"), text("/session/name")) {
        (Some(key), Some(name)) => Ok((key.to_owned(), name.to_owned())),
        _ => Err(ApiError::Parse("no session".into())),
    }
}

/// How many scrobbles Last.fm accepted and ignored, from a `track.scrobble` answer.
fn parse_scrobbles(v: &Value) -> Result<(u64, u64), ApiError> {
    let count = |name: &str| {
        let n = v.pointer(&format!("/scrobbles/@attr/{name}"))?;
        n.as_u64()
            .or_else(|| n.as_str().and_then(|s| s.trim().parse().ok()))
    };
    match (count("accepted"), count("ignored")) {
        (Some(accepted), Some(ignored)) => Ok((accepted, ignored)),
        _ => Err(ApiError::Parse("no scrobble counts".into())),
    }
}

/// The address where the user allows Pyxee to use their Last.fm account.
fn auth_page(app: &App, token: &str) -> String {
    format!(
        "{AUTH_URL}?api_key={}&token={}",
        app.key,
        encode_component(token)
    )
}

fn param(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_owned(), value.into())
}

/// The Last.fm calls the worker makes: the real web API, or a fake in the tests.
trait Service {
    fn get_token(&self) -> Result<String, ApiError>;
    fn get_session(&self, token: &str) -> Result<(String, String), ApiError>;
    fn now_playing(&self, session: &str, song: &Song) -> Result<(), ApiError>;
    fn scrobble(&self, session: &str, batch: &[&Scrobble]) -> Result<(u64, u64), ApiError>;
    fn auth_page(&self, token: &str) -> String;
    /// Opens the sign-in page in the browser.
    fn open(&self, url: &str) -> Result<(), String>;
}

struct Api {
    app: App,
    endpoint: String,
    agent: ureq::Agent,
}

impl Api {
    fn new(app: App) -> Self {
        Self {
            app,
            endpoint: API_URL.to_owned(),
            agent: pyxee_net::agent_config()
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .timeout_global(Some(HTTP_TIMEOUT))
                .user_agent(concat!("Pyxee/", env!("CARGO_PKG_VERSION")))
                // An error status is an answer too: Last.fm explains its errors in the body.
                .http_status_as_error(false)
                .build()
                .into(),
        }
    }

    /// One signed call. Everything goes in the body of a POST, so no key or signature ends up in an address.
    fn call(
        &self,
        method: &str,
        mut params: Vec<(String, String)>,
        session: Option<&str>,
    ) -> Result<Value, ApiError> {
        params.push(param("method", method));
        params.push(param("api_key", self.app.key.as_str()));
        if let Some(sk) = session {
            params.push(param("sk", sk));
        }
        let signature = sign(&params, &self.app.secret);
        params.push(param("api_sig", signature));
        params.push(param("format", "json"));
        let form: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        match self.agent.post(&self.endpoint).send_form(form) {
            Ok(r) => {
                let status = r.status().as_u16();
                // A body that cannot be read counts as no body: for an error status the code alone says enough.
                let body = r.into_body().read_to_string();
                match body {
                    Ok(body) => parse_response(status, &body),
                    Err(e) if status < 400 => Err(ApiError::Network(e.to_string())),
                    Err(_) => parse_response(status, ""),
                }
            }
            Err(e) => Err(ApiError::Network(e.to_string())),
        }
    }
}

impl Service for Api {
    fn get_token(&self) -> Result<String, ApiError> {
        parse_token(&self.call("auth.getToken", Vec::new(), None)?)
    }

    fn get_session(&self, token: &str) -> Result<(String, String), ApiError> {
        parse_session(&self.call("auth.getSession", vec![param("token", token)], None)?)
    }

    fn now_playing(&self, session: &str, song: &Song) -> Result<(), ApiError> {
        let mut params = vec![param("artist", &*song.artist), param("track", &*song.title)];
        if let Some(ms) = song.duration_ms {
            params.push(param("duration", (ms / 1000).to_string()));
        }
        self.call("track.updateNowPlaying", params, Some(session))
            .map(drop)
    }

    /// Sends up to `BATCH_MAX` scrobbles; returns how many Last.fm accepted and how many it ignored.
    fn scrobble(&self, session: &str, batch: &[&Scrobble]) -> Result<(u64, u64), ApiError> {
        let mut params = Vec::with_capacity(batch.len() * 4);
        for (i, s) in batch.iter().enumerate() {
            params.push(param(&format!("artist[{i}]"), &*s.song.artist));
            params.push(param(&format!("track[{i}]"), &*s.song.title));
            params.push(param(&format!("timestamp[{i}]"), s.timestamp.to_string()));
            if let Some(ms) = s.song.duration_ms {
                params.push(param(&format!("duration[{i}]"), (ms / 1000).to_string()));
            }
        }
        parse_scrobbles(&self.call("track.scrobble", params, Some(session))?)
    }

    fn auth_page(&self, token: &str) -> String {
        auth_page(&self.app, token)
    }

    fn open(&self, url: &str) -> Result<(), String> {
        crate::opener::open_url(url)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The worker thread
// ---------------------------------------------------------------------------------------------------------------

/// What the worker tells the rest of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Something the listener should read.
    Notice(String),
    /// The browser would not open: the sign-in page's address, for the listener to open. Not for the log (it holds the
    /// application key and the request token).
    OpenYourself(String),
    /// The user allowed Pyxee: keep this session key for the next start.
    Session(String),
    /// Last.fm no longer accepts the saved session key: forget it.
    SessionLost,
}

enum Msg {
    NowPlaying(Song),
    Scrobble(Scrobble),
    /// The app quits (desktop only: Android ends the process without asking, and what waits is on disk anyway).
    Shutdown(Sender<()>),
    /// Scrobbling was turned off: drop what is waiting, on disk too, and stop.
    Forget(Sender<()>),
}

/// Waiting for the user to allow Pyxee in the browser.
struct PendingAuth {
    token: String,
    deadline: Instant,
    next_poll: Instant,
}

struct Worker<F: Fn(Event), S: Service = Api> {
    api: S,
    emit: F,
    session: Option<String>,
    auth: Option<PendingAuth>,
    pending: VecDeque<Scrobble>,
    /// Where `pending` is kept between runs, so scrobbles made offline survive closing the app.
    queue_file: Option<PathBuf>,
    retry_at: Option<Instant>,
    backoff: Duration,
    /// After a failure that trying again cannot fix, nothing is sent until the next start. What is waiting stays
    /// in the queue file, so it goes out then.
    stopped: bool,
    /// Scrobbling was turned off: nothing is queued or written any more.
    forgotten: bool,
    /// How many of the waiting scrobbles go one per request: those of a batch Last.fm refused as invalid, sent
    /// again one at a time to find the song it does not take. 0: batches of up to `BATCH_MAX`.
    one_by_one: usize,
    /// Only the first failure of a streak is a warning; the rest would fill the log.
    warned: bool,
}

impl<F: Fn(Event)> Worker<F> {
    fn new(app: App, session: Option<String>, emit: F, queue_file: Option<PathBuf>) -> Self {
        Worker::with_service(Api::new(app), session, emit, queue_file)
    }
}

impl<F: Fn(Event), S: Service> Worker<F, S> {
    fn with_service(api: S, session: Option<String>, emit: F, queue_file: Option<PathBuf>) -> Self {
        let pending = queue_file
            .as_deref()
            .map_or_default(|p| load_queue(p, now_secs()));
        if !pending.is_empty() {
            log::info!(
                "last.fm: {} scrobbles were waiting from the last run",
                pending.len()
            );
        }
        Self {
            api,
            emit,
            session,
            auth: None,
            pending,
            queue_file,
            retry_at: None,
            backoff: BACKOFF_MIN,
            stopped: false,
            forgotten: false,
            one_by_one: 0,
            warned: false,
        }
    }

    fn notice(&self, message: impl Into<String>) {
        (self.emit)(Event::Notice(message.into()));
    }

    /// Stops for good (until the next start) and tells the listener why.
    fn give_up(&mut self, why: &str) {
        log::warn!("last.fm: stopped ({why})");
        self.notice(format!(
            "{why} Turn Last.fm scrobbling off and on in Settings to try again."
        ));
        self.stopped = true;
        self.auth = None;
    }

    fn save_pending(&self) {
        if let Some(path) = &self.queue_file {
            save_queue(path, &self.pending);
        }
    }

    /// Asks for a request token, again after a short wait when the failure may be temporary.
    fn fetch_token(&self) -> Result<String, ApiError> {
        let mut tries = 1;
        loop {
            match self.api.get_token() {
                Err(e) if e.outcome() == Outcome::Retry && tries < TOKEN_TRIES => {
                    log::debug!("last.fm: no request token yet ({e}); asking again");
                    tries += 1;
                    std::thread::sleep(TOKEN_RETRY_WAIT);
                }
                other => return other,
            }
        }
    }

    /// Asks Last.fm for a request token and opens the page where the user allows Pyxee.
    fn begin_auth(&mut self) {
        let token = match self.fetch_token() {
            Ok(t) => t,
            Err(e) => {
                log::warn!("last.fm: could not start signing in: {e}");
                self.give_up(match e {
                    ApiError::Network(_) => "Last.fm could not be reached to sign in.",
                    ApiError::Parse(_) => {
                        "Last.fm answered in a way Pyxee could not use to sign in."
                    }
                    ApiError::Api { .. } => "Last.fm refused the request to sign in.",
                });
                return;
            }
        };
        let url = self.api.auth_page(&token);
        match self.api.open(&url) {
            Ok(()) => self.notice(
                "Last.fm: allow Pyxee in the page that opened in your browser. Scrobbling starts once you have.",
            ),
            Err(e) => {
                log::warn!("last.fm: could not open the browser: {e}");
                (self.emit)(Event::OpenYourself(url));
            }
        }
        let now = Instant::now();
        self.auth = Some(PendingAuth {
            token,
            deadline: now + AUTH_WINDOW,
            next_poll: now + AUTH_POLL,
        });
    }

    /// Asks whether the user has allowed Pyxee yet.
    fn poll_auth(&mut self) {
        let Some((token, deadline)) = self.auth.as_ref().map(|a| (a.token.clone(), a.deadline))
        else {
            return;
        };
        match self.api.get_session(&token) {
            Ok((key, name)) => {
                log::info!("last.fm: signed in");
                self.auth = None;
                self.session = Some(key.clone());
                (self.emit)(Event::Session(key));
                self.notice(format!("Last.fm is connected as {name}."));
            }
            // 4 invalid token, 15 token expired.
            Err(ApiError::Api { code: 4 | 15, .. }) => {
                self.give_up("The Last.fm sign-in link expired.");
            }
            Err(e) => {
                // 14 is "not allowed yet"; a network problem is probably temporary. Keep asking until the time is up.
                let waiting =
                    matches!(e, ApiError::Api { code: 14, .. }) || e.outcome() == Outcome::Retry;
                if !waiting {
                    log::warn!("last.fm: sign-in failed: {e}");
                    self.give_up("Last.fm refused the sign-in.");
                } else if Instant::now() >= deadline {
                    self.give_up("The Last.fm sign-in was not finished.");
                } else {
                    log::debug!("last.fm: not signed in yet: {e}");
                    if let Some(a) = self.auth.as_mut() {
                        a.next_poll = Instant::now() + AUTH_POLL;
                    }
                }
            }
        }
    }

    fn enqueue(&mut self, s: Scrobble) {
        if self.forgotten {
            return;
        }
        if self.pending.len() >= PENDING_MAX {
            self.pending.pop_front();
        }
        self.pending.push_back(s);
        self.save_pending();
    }

    fn now_playing(&mut self, song: &Song) {
        let (false, Some(session)) = (self.stopped, self.session.as_deref()) else {
            return;
        };
        match self.api.now_playing(session, song) {
            Ok(()) => log::debug!("last.fm: now playing sent"),
            // Stale a moment later, so it is not retried.
            Err(e) => match e.outcome() {
                Outcome::Retry => log::debug!("last.fm: now playing not sent: {e}"),
                other => self.failed(&e, other),
            },
        }
    }

    /// Sends what is waiting, unless a back-off is still running.
    fn flush(&mut self) {
        let (false, Some(session)) = (self.stopped, self.session.clone()) else {
            return;
        };
        if self.pending.is_empty() || self.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let count = if self.one_by_one > 0 {
            1
        } else {
            self.pending.len().min(BATCH_MAX)
        };
        let result = {
            let batch: Vec<&Scrobble> = self.pending.iter().take(count).collect();
            self.api.scrobble(&session, &batch)
        };
        match result {
            Ok((accepted, ignored)) => {
                self.pending.drain(..count);
                self.save_pending();
                self.one_by_one = self.one_by_one.saturating_sub(1);
                self.backoff = BACKOFF_MIN;
                self.warned = false;
                self.retry_at = None;
                log::info!("last.fm: scrobbled {accepted}, ignored {ignored}");
            }
            Err(e) => match e.outcome() {
                Outcome::Retry => {
                    if self.warned {
                        log::debug!(
                            "last.fm: scrobbles not sent ({e}); retrying in {:?}",
                            self.backoff
                        );
                    } else {
                        self.warned = true;
                        log::warn!("last.fm: scrobbles not sent ({e}); will retry");
                    }
                    self.retry_at = Some(Instant::now() + self.backoff);
                    self.backoff = (self.backoff * 2).min(BACKOFF_MAX);
                }
                // 6 invalid parameters: Last.fm will not take something in this batch. Sent again one at a time, the
                // song it refuses is dropped and the rest still go out.
                _ if matches!(e, ApiError::Api { code: 6, .. }) => {
                    if count > 1 {
                        log::warn!("last.fm: a batch was refused ({e}); sending it one at a time");
                        self.one_by_one = count;
                    } else {
                        log::warn!("last.fm: a scrobble was refused and dropped ({e})");
                        self.pending.pop_front();
                        self.save_pending();
                        self.one_by_one = self.one_by_one.saturating_sub(1);
                    }
                }
                other => self.failed(&e, other),
            },
        }
    }

    /// A failure that waiting does not fix.
    fn failed(&mut self, e: &ApiError, outcome: Outcome) {
        if outcome == Outcome::SessionLost {
            log::warn!("last.fm: the saved sign-in is no longer valid ({e})");
            self.session = None;
            (self.emit)(Event::SessionLost);
            self.give_up("Last.fm no longer accepts the saved sign-in.");
        } else {
            log::warn!("last.fm: {e}");
            let why = match e {
                ApiError::Api { message, .. } => format!("Last.fm refused a request ({message})."),
                _ => "Last.fm refused a request.".to_string(),
            };
            self.give_up(&why);
        }
    }

    /// How long until something is due: the next sign-in check, or the next try at sending what is waiting.
    fn due_in(&self, now: Instant) -> Option<Duration> {
        let mut at = self.auth.as_ref().map(|a| a.next_poll);
        if !self.stopped && self.session.is_some() && !self.pending.is_empty() {
            let t = self.retry_at.unwrap_or(now);
            at = Some(at.map_or(t, |a| a.min(t)));
        }
        at.map(|t| t.saturating_duration_since(now))
    }

    fn tick(&mut self) {
        if self
            .auth
            .as_ref()
            .is_some_and(|a| Instant::now() >= a.next_poll)
        {
            self.poll_auth();
        }
        self.flush();
    }

    /// Scrobbling was turned off: what is waiting is not kept, not even for a later start. Done by this thread, in the
    /// order of its messages, so a listen that was queued behind a slow request cannot write the file again after it
    /// has been removed.
    fn forget(&mut self) {
        self.stopped = true;
        self.forgotten = true;
        self.auth = None;
        self.pending.clear();
        if let Some(path) = &self.queue_file {
            let _ = std::fs::remove_file(path);
        }
    }

    /// One last try at sending what is waiting, before the app quits.
    fn finish(&mut self) {
        self.retry_at = None;
        self.flush();
    }
}

fn run(
    app: App,
    session: Option<String>,
    emit: impl Fn(Event),
    queue_file: Option<PathBuf>,
    rx: &Receiver<Msg>,
) {
    let mut worker = Worker::new(app, session, emit, queue_file);
    if worker.session.is_none() {
        worker.begin_auth();
    }
    loop {
        let msg = match worker.due_in(Instant::now()) {
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            },
        };
        match msg {
            Some(Msg::NowPlaying(song)) => worker.now_playing(&song),
            Some(Msg::Scrobble(s)) => worker.enqueue(s),
            Some(Msg::Shutdown(done)) => {
                worker.finish();
                let _ = done.send(());
                return;
            }
            Some(Msg::Forget(done)) => {
                worker.forget();
                let _ = done.send(());
                return;
            }
            None => {}
        }
        worker.tick();
    }
    worker.finish();
}

// ---------------------------------------------------------------------------------------------------------------
// What the rest of the app sees
// ---------------------------------------------------------------------------------------------------------------

pub struct Lastfm {
    tx: Sender<Msg>,
    tracker: Mutex<Tracker>,
}

/// Starts the scrobbling thread. `session` is the key saved by an earlier sign-in; without one the browser opens
/// for the user to allow Pyxee. The error says, in words for the listener, why scrobbling is not available.
/// Never fails the app.
pub fn init(
    session: Option<String>,
    queue_file: Option<PathBuf>,
    emit: impl Fn(Event) + Send + 'static,
) -> Result<Lastfm, String> {
    let app = resolve_app(
        option_env!("PYXEE_LASTFM_API_KEY"),
        option_env!("PYXEE_LASTFM_API_SECRET"),
    )
    .map_err(|e| {
        log::warn!("last.fm: off ({e})");
        "Last.fm scrobbling is not available in this build of Pyxee.".to_string()
    })?
    .ok_or_else(|| {
        log::info!("last.fm: off (this build has no Last.fm application)");
        "Last.fm scrobbling is not available in this build of Pyxee.".to_string()
    })?;
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("pyxee-lastfm".into())
        .spawn(move || run(app, session, emit, queue_file, &rx))
        .map_err(|e| {
            log::warn!("last.fm: off (could not start its thread: {e})");
            "Last.fm scrobbling could not be started.".to_string()
        })?;
    log::info!("last.fm: on");
    Ok(Lastfm {
        tx,
        tracker: Mutex::new(Tracker::default()),
    })
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl Lastfm {
    /// Called with every player state. Cheap and non-blocking: most states send nothing.
    pub fn on_state(
        &self,
        phase: Phase,
        id: Option<u64>,
        track: Option<&TrackDto>,
        position_ms: u64,
    ) {
        let actions = match self.tracker.lock() {
            Ok(mut t) => t.observe(phase, id, track, position_ms, now_secs()),
            Err(_) => return,
        };
        for action in actions {
            let _ = self.tx.send(match action {
                Action::NowPlaying(song) => Msg::NowPlaying(song),
                Action::Scrobble(s) => Msg::Scrobble(s),
            });
        }
    }

    /// Stops the thread and has it delete the waiting scrobbles (scrobbling was turned off).
    pub fn forget(&self) -> bool {
        let (done_tx, done_rx) = mpsc::channel();
        self.tx.send(Msg::Forget(done_tx)).is_err() || done_rx.recv_timeout(SHUTDOWN_WAIT).is_ok()
    }

    /// Sends what is still waiting before the app exits, waiting only briefly.
    pub fn shutdown(&self) {
        let (done_tx, done_rx) = mpsc::channel();
        if self.tx.send(Msg::Shutdown(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(SHUTDOWN_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn scrobble(title: &str, timestamp: i64) -> Scrobble {
        Scrobble {
            song: Song {
                title: title.into(),
                artist: "Artist".into(),
                duration_ms: Some(200_000),
            },
            timestamp,
        }
    }

    fn queue_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyxee-lfm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("lastfm-queue.json")
    }

    #[test]
    fn waiting_scrobbles_survive_a_restart_in_order() {
        let path = queue_path("roundtrip");
        let now = 1_800_000_000;
        let q: VecDeque<Scrobble> = [scrobble("a", now - 300), scrobble("b", now - 200)].into();
        save_queue(&path, &q);
        assert_eq!(load_queue(&path, now), q);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn what_last_fm_would_refuse_as_too_old_is_not_brought_back() {
        let path = queue_path("old");
        let now = 1_800_000_000;
        let q: VecDeque<Scrobble> = [
            scrobble("three weeks ago", now - 21 * 24 * 3600),
            scrobble("yesterday", now - 24 * 3600),
            scrobble("from the future", now + 3 * 3600),
        ]
        .into();
        save_queue(&path, &q);
        let back = load_queue(&path, now);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].song.title, "yesterday");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_empty_queue_removes_the_file_and_a_damaged_or_missing_one_is_just_empty() {
        let path = queue_path("empty");
        save_queue(&path, &[scrobble("a", 1_800_000_000 - 5)].into());
        assert!(path.exists());
        save_queue(&path, &VecDeque::new());
        assert!(!path.exists(), "nothing waiting, nothing kept");
        assert!(load_queue(&path, 1_800_000_000).is_empty(), "missing file");
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(load_queue(&path, 1_800_000_000).is_empty(), "damaged file");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_saved_queue_longer_than_the_limit_keeps_the_newest() {
        let path = queue_path("cap");
        let now = 1_800_000_000;
        let q: VecDeque<Scrobble> = (0..PENDING_MAX as i64 + 10)
            .map(|i| scrobble(&format!("s{i}"), now - 10_000 + i))
            .collect();
        // `save_queue` keeps what it is given; the limit is enforced on loading.
        save_queue(&path, &q);
        let back = load_queue(&path, now);
        assert_eq!(back.len(), PENDING_MAX);
        assert_eq!(
            back.back().unwrap().song.title,
            format!("s{}", PENDING_MAX + 9)
        );
        assert_eq!(back.front().unwrap().song.title, "s10");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_error_code_is_read_as_a_number_or_a_numeric_string() {
        for body in [
            r#"{"error":10,"message":"bad key"}"#,
            r#"{"error":"10","message":"bad key"}"#,
        ] {
            assert_eq!(
                parse_response(200, body),
                Err(ApiError::Api {
                    code: 10,
                    message: "bad key".into()
                }),
                "{body}"
            );
        }
    }

    #[test]
    fn an_error_of_another_kind_is_still_a_failure_with_its_message() {
        let got = parse_response(200, r#"{"error":"nope","message":"why"}"#);
        assert_eq!(
            got,
            Err(ApiError::Api {
                code: 0,
                message: "why".into()
            })
        );
        assert!(parse_response(200, r#"{"error":null,"token":"abc"}"#).is_ok());
    }

    #[test]
    fn a_missing_token_names_the_keys_of_the_answer_and_not_their_values() {
        let v: Value = serde_json::from_str(r#"{"status":"ok","data":"secret123"}"#).unwrap();
        let msg = parse_token(&v).unwrap_err().to_string();
        assert!(msg.contains("status") && msg.contains("data"), "{msg}");
        assert!(!msg.contains("secret123"), "{msg}");
        let ok: Value =
            serde_json::from_str(r#"{"token":"cf45fe5a3e3cebe168480a086d7fe481"}"#).unwrap();
        assert_eq!(
            parse_token(&ok).unwrap(),
            "cf45fe5a3e3cebe168480a086d7fe481"
        );
    }

    #[test]
    fn an_unusual_token_is_taken_and_a_bad_one_is_described_without_its_value() {
        let token = |t: &str| parse_token(&serde_json::json!({ "token": t }));
        assert_eq!(token("ab-_.12").unwrap(), "ab-_.12");
        assert_eq!(token(" abc ").unwrap(), "abc");
        let long = "a".repeat(129);
        for bad in ["", "a b", "caf\u{e9}", long.as_str()] {
            let msg = token(bad).unwrap_err().to_string();
            assert!(msg.contains("request token"), "{msg}");
            assert!(!bad.is_empty() || msg.contains("empty"), "{msg}");
            assert!(bad.len() < 3 || !msg.contains(bad), "{msg}");
        }
        let msg = parse_token(&serde_json::json!({ "token": 5 }))
            .unwrap_err()
            .to_string();
        assert!(msg.contains("not text"), "{msg}");
    }

    #[test]
    fn the_token_is_encoded_in_the_address_the_browser_opens() {
        let app = App {
            key: "0123456789abcdef0123456789abcdef".into(),
            secret: "fedcba9876543210fedcba9876543210".into(),
        };
        assert_eq!(
            auth_page(&app, "cf45fe5a"),
            "https://www.last.fm/api/auth/?api_key=0123456789abcdef0123456789abcdef&token=cf45fe5a"
        );
        assert!(auth_page(&app, "a&b=c d").ends_with("token=a%26b%3Dc%20d"));
    }

    #[test]
    fn titles_and_artists_are_cleaned_the_way_last_fm_knows_them() {
        let clean = |title: &str, artist: &str| clean_song(title, artist);
        let want = |title: &str, artist: &str| (title.to_owned(), artist.to_owned());
        // The artist twice: in the title, and as "Name / romanised name" for the channel.
        assert_eq!(
            clean("natori - Overdose", "\u{306a}\u{3068}\u{308a} / natori"),
            want("Overdose", "\u{306a}\u{3068}\u{308a}")
        );
        // The same name in Japanese and in letters.
        assert_eq!(
            clean(
                "\u{306f}\u{3044}\u{3088}\u{308d}\u{3053}\u{3093}\u{3067} - Hai Yorokonde",
                "Kocchi no Kento"
            ),
            want(
                "\u{306f}\u{3044}\u{3088}\u{308d}\u{3053}\u{3093}\u{3067}",
                "Kocchi no Kento"
            )
        );
        // The song inside brackets, the artist before them.
        assert_eq!(
            clean(
                "YOASOBI\u{300c}\u{30a2}\u{30f3}\u{30b3}\u{30fc}\u{30eb}\u{300d}Official Music Video",
                "YOASOBI and Echoes"
            ),
            want("\u{30a2}\u{30f3}\u{30b3}\u{30fc}\u{30eb}", "YOASOBI")
        );
        // Tags and channel decoration.
        assert_eq!(
            clean("Gurenge (Official Video)", "LiSA Official YouTube"),
            want("Gurenge", "LiSA")
        );
        assert_eq!(
            clean(
                "Silhouette\u{3010}MV\u{3011}",
                "KANA-BOON Official YouTube Channel"
            ),
            want("Silhouette", "KANA-BOON")
        );
        assert_eq!(clean("Idol", "YOASOBI - Topic"), want("Idol", "YOASOBI"));
        // What is part of the song stays.
        assert_eq!(
            clean("Neon Harbor", "Lowtide"),
            want("Neon Harbor", "Lowtide")
        );
        assert_eq!(
            clean("Neon Harbor (feat. Ana)", "Lowtide"),
            want("Neon Harbor (feat. Ana)", "Lowtide")
        );
        assert_eq!(
            clean("\u{591c}\u{306b}\u{99c6}\u{3051}\u{308b} - Live", "Band"),
            want("\u{591c}\u{306b}\u{99c6}\u{3051}\u{308b} - Live", "Band")
        );
        // A title that would be left empty is kept.
        assert_eq!(
            clean("(Official Video)", "Lowtide"),
            want("(Official Video)", "Lowtide")
        );
        assert_eq!(clean("Lowtide - ", "Lowtide"), want("Lowtide -", "Lowtide"));
    }

    #[test]
    fn turning_scrobbling_off_forgets_the_waiting_scrobbles_and_nothing_writes_them_back() {
        let path = queue_path("forget");
        let now = now_secs();
        save_queue(&path, &[scrobble("waiting", now - 60)].into());
        let app = App {
            key: "0".repeat(32),
            secret: "1".repeat(32),
        };
        let mut w = Worker::new(app, Some("session".into()), |_| {}, Some(path.clone()));
        assert_eq!(w.pending.len(), 1, "it was brought back from the file");
        w.forget();
        assert!(!path.exists());
        // A listen that was queued behind a slow request is handled after the others: it must not recreate the file.
        w.enqueue(scrobble("late", now));
        assert!(w.pending.is_empty());
        assert!(!path.exists(), "nothing is kept after the listener said no");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// A Last.fm the test scripts: scrobbles whose title is in `refused` get `error(code)`, sign-in answers come from
    /// `sessions` in turn, and what was sent or opened is recorded.
    #[derive(Default)]
    struct Fake {
        refused: Vec<&'static str>,
        code: u32,
        sessions: RefCell<VecDeque<Result<(String, String), ApiError>>>,
        now_playing_code: Option<u32>,
        browser_fails: bool,
        sent: RefCell<Vec<String>>,
        opened: RefCell<Vec<String>>,
    }

    fn error(code: u32) -> ApiError {
        if code == 0 {
            ApiError::Network("offline".into())
        } else {
            ApiError::Api {
                code,
                message: "no".into(),
            }
        }
    }

    impl Service for Fake {
        fn get_token(&self) -> Result<String, ApiError> {
            Ok("token".into())
        }
        fn get_session(&self, _: &str) -> Result<(String, String), ApiError> {
            self.sessions
                .borrow_mut()
                .pop_front()
                .expect("no answer left")
        }
        fn now_playing(&self, _: &str, _: &Song) -> Result<(), ApiError> {
            self.now_playing_code.map_or(Ok(()), |c| Err(error(c)))
        }
        fn scrobble(&self, _: &str, batch: &[&Scrobble]) -> Result<(u64, u64), ApiError> {
            if batch.iter().any(|s| self.refused.contains(&&*s.song.title)) {
                return Err(error(self.code));
            }
            let mut sent = self.sent.borrow_mut();
            sent.extend(batch.iter().map(|s| s.song.title.clone()));
            Ok((batch.len() as u64, 0))
        }
        fn auth_page(&self, token: &str) -> String {
            format!("page?{token}")
        }
        fn open(&self, url: &str) -> Result<(), String> {
            self.opened.borrow_mut().push(url.into());
            if self.browser_fails {
                Err("no browser".into())
            } else {
                Ok(())
            }
        }
    }

    type Events = Rc<RefCell<Vec<Event>>>;

    fn worker_of(
        fake: Fake,
        session: Option<&str>,
        path: &Path,
    ) -> (Worker<impl Fn(Event), Fake>, Events) {
        let events = Events::default();
        let sink = events.clone();
        let w = Worker::with_service(
            fake,
            session.map(Into::into),
            move |e| sink.borrow_mut().push(e),
            Some(path.to_path_buf()),
        );
        (w, events)
    }

    fn worker_with(
        refused: Vec<&'static str>,
        code: u32,
        path: &Path,
    ) -> Worker<impl Fn(Event), Fake> {
        let fake = Fake {
            refused,
            code,
            ..Fake::default()
        };
        worker_of(fake, Some("session"), path).0
    }

    #[test]
    fn a_refusal_waiting_cannot_fix_stops_sending_but_keeps_the_waiting_scrobbles() {
        let path = queue_path("fatal");
        let now = now_secs();
        let mut w = worker_with(vec!["b"], 26, &path); // 26: the application key was suspended
        w.enqueue(scrobble("a", now - 60));
        w.enqueue(scrobble("b", now - 30));
        w.flush();
        assert!(w.stopped);
        assert_eq!(w.pending.len(), 2, "nothing is thrown away");
        w.enqueue(scrobble("c", now));
        assert_eq!(load_queue(&path, now).len(), 3, "the next start sends them");
        w.flush();
        assert!(w.api.sent.borrow().is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_batch_refused_as_invalid_goes_again_one_by_one_and_only_the_bad_song_is_dropped() {
        let path = queue_path("invalid");
        let now = now_secs();
        let mut w = worker_with(vec!["b"], 6, &path);
        for title in ["a", "b", "c"] {
            w.enqueue(scrobble(title, now));
        }
        for _ in 0..4 {
            w.flush();
        }
        assert!(!w.stopped);
        assert_eq!(*w.api.sent.borrow(), ["a", "c"]);
        assert!(w.pending.is_empty());
        assert_eq!(w.one_by_one, 0, "back to batches");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn signing_in_opens_the_page_waits_for_the_listener_and_keeps_the_session() {
        let path = queue_path("signin");
        let fake = Fake {
            sessions: RefCell::new([Err(error(14)), Ok(("key".into(), "Ren".into()))].into()),
            ..Fake::default()
        };
        let (mut w, events) = worker_of(fake, None, &path);
        w.begin_auth();
        assert_eq!(*w.api.opened.borrow(), ["page?token"]);
        w.poll_auth();
        assert!(
            w.auth.is_some() && w.session.is_none(),
            "not allowed yet: still waiting"
        );
        w.poll_auth();
        assert!(w.auth.is_none());
        assert_eq!(w.session.as_deref(), Some("key"));
        let events = events.borrow();
        assert!(events.contains(&Event::Session("key".into())));
        assert!(events.contains(&Event::Notice("Last.fm is connected as Ren.".into())));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn without_a_browser_the_page_is_handed_to_the_listener_and_an_expired_link_stops_signing_in() {
        let path = queue_path("nobrowser");
        let fake = Fake {
            browser_fails: true,
            sessions: RefCell::new([Err(error(15))].into()),
            ..Fake::default()
        };
        let (mut w, events) = worker_of(fake, None, &path);
        w.begin_auth();
        assert!(
            events
                .borrow()
                .contains(&Event::OpenYourself("page?token".into()))
        );
        w.poll_auth();
        assert!(w.stopped && w.auth.is_none() && w.session.is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_saved_sign_in_that_is_no_longer_valid_is_forgotten_but_the_scrobbles_are_kept() {
        let path = queue_path("lost");
        let fake = Fake {
            now_playing_code: Some(9),
            ..Fake::default()
        };
        let (mut w, events) = worker_of(fake, Some("old"), &path);
        w.enqueue(scrobble("a", now_secs()));
        w.now_playing(&scrobble("b", now_secs()).song);
        assert!(events.borrow().contains(&Event::SessionLost));
        assert!(w.stopped && w.session.is_none());
        assert_eq!(load_queue(&path, now_secs()).len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn offline_scrobbles_wait_longer_each_time_and_all_go_once_last_fm_answers() {
        let path = queue_path("offline");
        let (mut w, _) = worker_of(
            Fake {
                refused: vec!["a"],
                code: 0,
                ..Fake::default()
            },
            Some("session"),
            &path,
        );
        w.enqueue(scrobble("a", now_secs()));
        w.enqueue(scrobble("b", now_secs()));
        w.flush();
        assert!(w.retry_at.is_some() && !w.stopped);
        assert_eq!(w.backoff, BACKOFF_MIN * 2);
        w.flush();
        assert!(
            w.api.sent.borrow().is_empty(),
            "nothing is sent before the wait is over"
        );
        w.api.refused.clear();
        w.finish();
        assert_eq!(*w.api.sent.borrow(), ["a", "b"]);
        assert_eq!(w.backoff, BACKOFF_MIN);
        assert!(!path.exists(), "an empty queue leaves no file");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_uninstaller_removes_the_same_credential_that_signing_in_saves() {
        let hooks = include_str!("../../installer/hooks.nsh");
        let call = format!("advapi32::CredDeleteW(w \"{VAULT_TARGET}\", i 1, i 0)");
        assert!(
            hooks.contains(&call),
            "hooks.nsh must delete {VAULT_TARGET:?}"
        );
        let config: Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("valid JSON");
        assert_eq!(
            config["bundle"]["windows"]["nsis"]["installerHooks"],
            "installer/hooks.nsh"
        );
    }
}
