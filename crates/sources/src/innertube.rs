//! Stream addresses straight from `YouTube`'s own `player` endpoint, with no yt-dlp run.
//!
//! Why: every song that plays needs its audio address, and until now only yt-dlp could find it. That made yt-dlp the
//! one thing between the listener and a song: a rate limit, a bot check, an extractor that broke overnight or a missing
//! JavaScript runtime each stopped playback. Asking the endpoint directly is one HTTPS request made inside this
//! process, with the same pacing gate as every other request.
//!
//! Which client to ask as is the part `YouTube` keeps changing. The web client needs a proof-of-origin token and the
//! player's JavaScript to read the address; the Android VR client was refused by the media host (August 2026);
//! `VISIONOS` (the Vision Pro app) answers anonymously with plain, un-ciphered addresses, so it needs neither. That is
//! also what yt-dlp and `NewPipeExtractor` moved to, and the constants below follow yt-dlp's `INNERTUBE_CLIENTS` table
//! (`yt_dlp/extractor/youtube/_base.py`). When `YouTube` retires them the fix is this one table, and until then nothing
//! stops working: any failure but a rate limit makes the caller use yt-dlp, which keeps its own client list up to date.
//!
//! The same idea (call the app's own API, keep the extractor as the fallback) is what Spotube and the other
//! multi-source players do; here the second source is the tool the app already ships, so there is no instance list to
//! keep alive and no third party that learns what is being played.

use crate::gate::{Gate, GateConfig};
use crate::ytmusic::parse_switch;
use crate::{SourceError, StreamInfo, StreamMeta};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use ureq::http::header::{CONTENT_TYPE, COOKIE, RANGE, USER_AGENT};

pub const ENDPOINT: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
/// The setting (environment variable) that turns the direct stream requests of this module off: every song is then
/// resolved by yt-dlp alone, as before.
pub const ENV_VAR: &str = "PYXEE_DIRECT_STREAMS";

const TIMEOUT: Duration = Duration::from_secs(10);

/// Whether Pyxee may ask `YouTube` for stream addresses itself. On unless the setting says off; an empty or unreadable
/// value keeps the default, which is on.
pub fn direct_streams_allowed(setting: Option<&str>) -> bool {
    match setting.map(str::trim).filter(|v| !v.is_empty()) {
        None => true,
        Some(v) => parse_switch(v).unwrap_or_else(|e| {
            log::warn!("{ENV_VAR}: {e}; leaving the direct stream requests on");
            true
        }),
    }
}

/// [`direct_streams_allowed`] for the environment.
#[must_use]
pub fn direct_streams_allowed_from_env() -> bool {
    direct_streams_allowed(std::env::var(ENV_VAR).ok().as_deref())
}

/// Who the request says is asking.
#[derive(Debug)]
pub struct Client {
    /// What the setting [`CLIENTS_VAR`] and the probe tool call it: unique, upper case, no spaces.
    pub key: &'static str,
    /// `clientName` in the request.
    pub name: &'static str,
    pub version: &'static str,
    /// `X-YouTube-Client-Name`.
    pub id: &'static str,
    /// Also sent when the stream is fetched: the media host checks it. Empty parts are left out of the request.
    pub user_agent: &'static str,
    pub os_name: &'static str,
    pub os_version: &'static str,
    pub device_make: &'static str,
    pub device_model: &'static str,
    pub android_sdk: &'static str,
    /// Asked at `music.youtube.com` instead of `www.youtube.com`.
    pub music_host: bool,
    /// Plain stream candidates. Add JS and token clients only when their requirements are met.
    pub ladder: bool,
    pub javascript: bool,
    pub token: TokenContext,
    pub cookies_required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenContext {
    None,
    Player,
    Streaming,
    Both,
}

impl Client {
    fn eligible(&self, tokens: bool) -> bool {
        !self.cookies_required && (self.token == TokenContext::None || tokens)
    }
}
const EMPTY: Client = Client {
    key: "",
    name: "",
    version: "",
    id: "",
    user_agent: "",
    os_name: "",
    os_version: "",
    device_make: "",
    device_model: "",
    android_sdk: "",
    music_host: false,
    ladder: true,
    javascript: false,
    token: TokenContext::None,
    cookies_required: false,
};

const UA_WEB: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";

/// yt-dlp's `visionos` client.
const VISIONOS: Client = Client {
    key: "VISIONOS",
    name: "VISIONOS",
    version: "1.02",
    id: "101",
    device_make: "Apple",
    device_model: "RealityDevice17,1",
    os_name: "visionOS",
    os_version: "26.5.23O471",
    user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
    ..EMPTY
};

/// Every client the app and the probe know, in the order the app tries them. The first is the one that answers
/// anonymously with plain addresses; the others follow `YumaPlayer`'s fallback list (its `YouTubeClient.kt`), each of
/// which is a guess until the probe tool (`probeclients`) has shown it still answers.
pub const CLIENTS: &[Client] = &[
    VISIONOS,
    Client {
        key: "IOS",
        token: TokenContext::Both,
        name: "IOS",
        version: "21.26.4",
        id: "5",
        device_make: "Apple",
        device_model: "iPhone16,2",
        os_name: "iOS",
        os_version: "17.5.1.21F90",
        user_agent: "com.google.ios.youtube/21.26.4 (iPhone16,2; U; CPU iOS 17_5_1 like Mac OS X;)",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "ANDROID",
        token: TokenContext::Both,
        name: "ANDROID",
        version: "21.26.364",
        id: "3",
        device_make: "Google",
        device_model: "Pixel 9 Pro",
        os_name: "Android",
        os_version: "15",
        android_sdk: "35",
        user_agent: "com.google.android.youtube/21.26.364 (Linux; U; Android 15; en_US; Pixel 9 Pro; Build/AP4A.250205.002; Cronet/132.0.6834.79) gzip",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "ANDROID_MUSIC",
        javascript: false,
        cookies_required: false,
        token: TokenContext::Both,
        name: "ANDROID_MUSIC",
        version: "7.27.52",
        id: "21",
        device_make: "Google",
        device_model: "Pixel 9 Pro",
        os_name: "Android",
        os_version: "15",
        android_sdk: "35",
        user_agent: "com.google.android.apps.youtube.music/7.27.52 (Linux; U; Android 15; en_US; Pixel 9 Pro; Build/AP4A.250205.002; Cronet/132.0.6834.79) gzip",
        music_host: true,
        ladder: false,
    },
    Client {
        key: "IOS_MUSIC",
        token: TokenContext::Both,
        name: "IOS_MUSIC",
        version: "7.27.0",
        id: "26",
        device_make: "Apple",
        device_model: "iPhone16,2",
        os_name: "iOS",
        os_version: "17.5.1.21F90",
        user_agent: "com.google.ios.youtubemusic/7.27.0 (iPhone16,2; U; CPU iOS 17_5_1 like Mac OS X;)",
        music_host: true,
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "VISIONOS_0_1",
        name: "VISIONOS",
        version: "0.1",
        id: "101",
        device_make: "Apple",
        device_model: "RealityDevice14,1",
        os_name: "visionOS",
        os_version: "1.3.21O771",
        user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
        ..EMPTY
    },
    Client {
        key: "ANDROID_VR_1_61_48",
        name: "ANDROID_VR",
        version: "1.61.48",
        id: "28",
        device_make: "Oculus",
        device_model: "Quest 3",
        os_name: "Android",
        os_version: "12",
        android_sdk: "32",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.61.48 (Linux; U; Android 12; en_US; Quest 3; Build/SQ3A.220605.009.A1; Cronet/132.0.6808.3)",
        ..EMPTY
    },
    Client {
        key: "ANDROID_VR_1_37",
        name: "ANDROID_VR",
        version: "1.37",
        id: "28",
        device_make: "Oculus",
        device_model: "Quest 3",
        os_name: "Android",
        os_version: "12",
        android_sdk: "32",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.37 (Linux; U; Android 12; en_US; Quest 3; Build/SQ3A.220605.009.A1; Cronet/107.0.5284.2)",
        ..EMPTY
    },
    Client {
        key: "ANDROID_VR_1_43_32",
        name: "ANDROID_VR",
        version: "1.43.32",
        id: "28",
        device_make: "Oculus",
        device_model: "Quest 3",
        os_name: "Android",
        os_version: "12",
        android_sdk: "32",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.43.32 (Linux; U; Android 12; en_US; Quest 3; Build/SQ3A.220605.009.A1; Cronet/107.0.5284.2)",
        ..EMPTY
    },
    Client {
        key: "ANDROID_CREATOR",
        token: TokenContext::Both,
        cookies_required: true,
        name: "ANDROID_CREATOR",
        version: "23.47.101",
        id: "14",
        device_make: "Google",
        device_model: "Pixel 9 Pro Fold",
        os_name: "Android",
        os_version: "15",
        android_sdk: "35",
        user_agent: "com.google.android.apps.youtube.creator/23.47.101 (Linux; U; Android 15; en_US; Pixel 9 Pro Fold; Build/AP3A.241005.015.A2; Cronet/132.0.6779.0)",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "ANDROID_TESTSUITE",
        token: TokenContext::Both,
        name: "ANDROID_TESTSUITE",
        version: "1.9",
        id: "30",
        device_make: "Google",
        device_model: "Pixel 9 Pro",
        os_name: "Android",
        os_version: "15",
        android_sdk: "35",
        user_agent: "com.google.android.youtube/1.9 (Linux; U; Android 15; en_US; Pixel 9 Pro; Build/AP4A.250205.002) gzip",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "ANDROID_UNPLUGGED",
        token: TokenContext::Both,
        name: "ANDROID_UNPLUGGED",
        version: "8.49.0",
        id: "29",
        device_make: "Google",
        device_model: "Pixel 9 Pro",
        os_name: "Android",
        os_version: "15",
        android_sdk: "35",
        user_agent: "com.google.android.apps.youtube.unplugged/8.49.0 (Linux; U; Android 15; en_US; Pixel 9 Pro; Build/AP4A.250205.002; Cronet/132.0.6834.79) gzip",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "IPADOS",
        token: TokenContext::Both,
        name: "IOS",
        version: "19.22.3",
        id: "5",
        device_make: "Apple",
        device_model: "iPad7,6",
        os_name: "iPadOS",
        os_version: "17.7.10.21H450",
        user_agent: "com.google.ios.youtube/19.22.3 (iPad7,6; U; CPU iPadOS 17_7_10 like Mac OS X; en-US)",
        ladder: false,
        ..EMPTY
    },
    // The clients below are not tried when a song plays; see `Client::ladder`.
    Client {
        key: "WEB",
        javascript: true,
        token: TokenContext::Streaming,
        name: "WEB",
        version: "2.20260708.00.00",
        id: "1",
        user_agent: UA_WEB,
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "WEB_REMIX",
        javascript: true,
        token: TokenContext::Streaming,
        name: "WEB_REMIX",
        version: "1.20260707.12.00",
        id: "67",
        user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0",
        music_host: true,
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "WEB_CREATOR",
        javascript: true,
        token: TokenContext::Streaming,
        cookies_required: true,
        name: "WEB_CREATOR",
        version: "1.20260708.06.00",
        id: "62",
        user_agent: UA_WEB,
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "TVHTML5",
        javascript: true,
        name: "TVHTML5",
        version: "7.20260707.07.00",
        id: "7",
        user_agent: "Mozilla/5.0(SMART-TV; Linux; Tizen 4.0.0.2) AppleWebkit/605.1.15 (KHTML, like Gecko) SamsungBrowser/9.2 TV Safari/605.1.15",
        ladder: false,
        ..EMPTY
    },
    Client {
        key: "TVHTML5_SIMPLY_EMBEDDED_PLAYER",
        javascript: true,
        name: "TVHTML5_SIMPLY_EMBEDDED_PLAYER",
        version: "2.0",
        id: "85",
        user_agent: "Mozilla/5.0 (PlayStation; PlayStation 4/12.02) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/15.4 Safari/605.1.15",
        ladder: false,
        ..EMPTY
    },
];

/// The ask at `music.youtube.com`, for the clients that are the music app's.
pub const MUSIC_ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/player?prettyPrint=false";
/// The setting (environment variable) that narrows the clients tried when a song plays to the ones it lists, in the
/// order given: `VISIONOS,IOS`. The probe tool prints the line to use. Empty or unset: every client of the ladder.
pub const CLIENTS_VAR: &str = "PYXEE_STREAM_CLIENTS";
/// A client that was refused is not asked again for this long.
const COOLDOWN: Duration = Duration::from_mins(30);
/// The client asked for a song's loudness when the one that gave the stream does not state it: `VISIONOS` does not,
/// this one does for every song (though it gives no stream a player can open).
const LOUDNESS_CLIENT: &str = "ANDROID";

/// How far above the reference level the song `id` is, as `LOUDNESS_CLIENT` states it; `None` when it does not.
#[cfg(test)]
fn loudness_from(endpoint: &str, id: &str) -> Option<f64> {
    let client = CLIENTS.iter().find(|c| c.key == LOUDNESS_CLIENT)?;
    let (code, body) = post_raw(client, endpoint, id).ok()?;
    if !(200..300).contains(&code) {
        return None;
    }
    loudness_of(&serde_json::from_str(&body).ok()?)
}

/// The clients [`CLIENTS_VAR`] names, in its order; the whole ladder when it is empty. Unknown names are logged and
/// skipped, and a list with no known name is the whole ladder.
#[must_use]
pub fn ladder_from(setting: Option<&str>) -> Vec<&'static Client> {
    let all = || CLIENTS.iter().filter(|c| c.ladder).collect::<Vec<_>>();
    let Some(list) = setting.map(str::trim).filter(|v| !v.is_empty()) else {
        return all();
    };
    let named: Vec<&'static Client> = list
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .filter_map(|k| {
            let found = CLIENTS.iter().find(|c| c.key.eq_ignore_ascii_case(k));
            if found.is_none() {
                log::warn!("{CLIENTS_VAR}: no client called {k:?}; skipped");
            }
            found
        })
        .collect();
    if named.is_empty() { all() } else { named }
}

/// What the app remembers between songs: the client that last gave a stream, and when each refused one may be
/// asked again.
#[derive(Default)]
struct Memory {
    last_good: Option<&'static str>,
    strikes: std::collections::HashMap<&'static str, (u32, Instant)>,
    cooling: Vec<(&'static str, Instant)>,
}

impl Memory {
    /// `key` gave a stream.
    fn served(&mut self, key: &'static str) {
        self.strikes.remove(key);
        self.cooling.retain(|(k, _)| *k != key);
        self.last_good = Some(key);
    }

    /// `key` was refused: it rests until `until`, and is no longer the one tried first.
    fn refused(&mut self, key: &'static str, until: Instant) {
        self.cooling.retain(|(k, _)| *k != key);
        let now = until.checked_sub(COOLDOWN).unwrap_or(until);
        let entry = self.strikes.entry(key).or_insert((0, now));
        if now.saturating_duration_since(entry.1) > Duration::from_hours(2) {
            entry.0 = 0;
        }
        let delay = Duration::from_mins((2u64 << entry.0).min(30));
        *entry = ((entry.0 + 1).min(4), now);
        self.cooling.push((key, now + delay));
        if self.last_good == Some(key) {
            self.last_good = None;
        }
    }
}

fn memory() -> &'static Mutex<Memory> {
    static M: OnceLock<Mutex<Memory>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Memory::default()))
}

/// The clients to try for one song: the one that worked last first, then the ladder in order, without the ones
/// still cooling down. Every one of them is asked before the song is handed to the next option (yt-dlp, then the
/// last resort): a client that is not asked can not help.
fn plan(
    ladder: &[&'static Client],
    last_good: Option<&str>,
    cooling: &[(&'static str, Instant)],
    now: Instant,
) -> Vec<&'static Client> {
    let cold = |c: &&&'static Client| !cooling.iter().any(|(k, until)| *k == c.key && *until > now);
    let first = ladder.iter().find(|c| Some(c.key) == last_good);
    first
        .into_iter()
        .chain(ladder.iter().filter(|c| Some(c.key) != last_good))
        .filter(cold)
        .copied()
        .collect()
}

#[must_use]
pub fn request_body_as(c: &Client, id: &str) -> String {
    request_body_with(c, id, None)
}

/// [`request_body_as`] as a visitor: `visitor` is the id `YouTube` gave this browser-less session (see [`visitor_data`]).
#[must_use]
pub fn request_body_with(c: &Client, id: &str, visitor: Option<&str>) -> String {
    let mut client = json!({
        "clientName": c.name,
        "clientVersion": c.version,
        "userAgent": c.user_agent,
        "hl": "en",
    });
    for (key, value) in [
        ("deviceMake", c.device_make),
        ("deviceModel", c.device_model),
        ("osName", c.os_name),
        ("osVersion", c.os_version),
        ("androidSdkVersion", c.android_sdk),
    ] {
        if !value.is_empty() {
            client[key] = json!(value);
        }
    }
    if let Some(v) = visitor {
        client["visitorData"] = json!(v);
    }
    json!({
        "context": { "client": client },
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    })
    .to_string()
}

#[must_use]
pub fn request_body(id: &str) -> String {
    request_body_as(&VISIONOS, id)
}

/// The page that hands out a visitor id: the website's service-worker data, which any browser fetches first.
const VISITOR_URL: &str = "https://music.youtube.com/sw.js_data";
static VISITOR_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();

pub(crate) fn persist_visitor(dir: &std::path::Path) {
    let path = dir.join("youtube-visitor");
    let mut kept = VISITOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if VISITOR_PATH.set(path.clone()).is_ok()
        && path.metadata().is_ok_and(|m| m.len() <= 300)
        && let Ok(v) = std::fs::read_to_string(path)
        && is_visitor_id(&v)
    {
        *kept = Some((v, Instant::now()));
    }
}

fn save_visitor(value: &str) {
    if let Some(path) = VISITOR_PATH.get() {
        let _ = std::fs::write(path, value);
    }
}

static VISITOR: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static VISITOR_OFF: AtomicBool = AtomicBool::new(false);
/// Why the last attempt to get a visitor id failed, and when (so a failing page is not asked again for every request).
static VISITOR_FAILED: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// How long after a failed attempt the next one waits.
const VISITOR_RETRY: Duration = Duration::from_secs(60);
/// The other page that hands out a visitor id, asked when the first one gives none.
const VISITOR_ID_URL: &str = "https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false";

/// Turns asking as a visitor off or on (on at start). The probe tool compares the two.
pub fn use_visitor_data(on: bool) {
    VISITOR_OFF.store(!on, Ordering::SeqCst);
}

/// Forgets the visitor id, so the next request gets a new one (after `YouTube` asked this one to prove it is not a bot).
pub fn forget_visitor_data() {
    if let Some(path) = VISITOR_PATH.get() {
        let _ = std::fs::remove_file(path);
    }
    *VISITOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    *VISITOR_FAILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// A line for the probe report: whether a visitor id is in use, and if not, why.
#[must_use]
pub fn visitor_status() -> String {
    if VISITOR_OFF.load(Ordering::SeqCst) {
        return "off".into();
    }
    if VISITOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
    {
        return "used".into();
    }
    VISITOR_FAILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map_or_else(
            || "not asked for yet".into(),
            |(why, _)| format!("none ({why})"),
        )
}

/// Keeps the visitor id `YouTube` names in one of its own answers (`responseContext.visitorData`) when none is held:
/// every answer carries one, so a request that went out without an id still gives the next an identity.
fn note_visitor_in(answer: &str) {
    if VISITOR_OFF.load(Ordering::SeqCst) {
        return;
    }
    let Some(v) = visitor_in_answer(answer) else {
        return;
    };
    let mut kept = VISITOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if kept.is_none() {
        save_visitor(&v);
        *kept = Some((v, Instant::now()));
    }
}

/// The value of the first `"visitorData":"..."` in an answer that looks like a visitor id.
fn visitor_in_answer(answer: &str) -> Option<String> {
    const KEY: &str = "\"visitorData\":\"";
    let start = answer.find(KEY)? + KEY.len();
    let id = &answer[start..answer[start..].find('"').map(|n| start + n)?];
    is_visitor_id(id).then(|| id.to_string())
}

fn is_visitor_id(s: &str) -> bool {
    (s.starts_with("Cgt") || s.starts_with("Cgs"))
        && (11..=300).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'%' | b'='))
}

/// The visitor id of this session: the identity `YouTube` expects with every request, which an anonymous app that sends
/// none looks like a script for. Fetched once from [`VISITOR_URL`] and kept until a bot check; `None` when it cannot
/// be had (the request is then made without it, as before).
#[must_use]
pub fn visitor_data() -> Option<String> {
    if VISITOR_OFF.load(Ordering::SeqCst) {
        return None;
    }
    let mut kept = VISITOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((v, _)) = kept.as_ref() {
        return Some(v.clone());
    }
    let mut failed = VISITOR_FAILED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if failed
        .as_ref()
        .is_some_and(|(_, at)| at.elapsed() < VISITOR_RETRY)
    {
        return None;
    }
    match fetch_visitor(VISITOR_URL).or_else(|first| {
        fetch_visitor_id(VISITOR_ID_URL)
            .map_err(|second| SourceError::Failed(format!("{first}; then {second}")))
    }) {
        Ok(v) => {
            *failed = None;
            save_visitor(&v);
            *kept = Some((v.clone(), Instant::now()));
            Some(v)
        }
        Err(e) => {
            let why = crate::scrub(&e.to_string());
            log::info!("visitor data: none ({why})");
            *failed = Some((why, Instant::now()));
            None
        }
    }
}

/// A visitor id from the `visitor_id` endpoint: a `WEB` context in, `responseContext.visitorData` out.
fn fetch_visitor_id(url: &str) -> Result<String, SourceError> {
    let web = CLIENTS
        .iter()
        .find(|c| c.key == "WEB")
        .unwrap_or(&CLIENTS[0]);
    let body = serde_json::json!({"context": {"client": {
        "clientName": web.name, "clientVersion": web.version, "hl": "en", "gl": "US",
    }}})
    .to_string();
    let agent = crate::net::agent();
    let answer = pyxee_net::retry_stale(|| {
        agent
            .post(url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .build()
            .header(USER_AGENT, UA_WEB)
            .header(CONTENT_TYPE, "application/json")
            .header(COOKIE, "SOCS=CAI")
            .send(&body)
    });
    let mut r = answer.map_err(|_| SourceError::Offline)?;
    let code = r.status().as_u16();
    let text = r
        .body_mut()
        .with_config()
        .limit(crate::net::MAX_ANSWER_BYTES)
        .read_to_string()
        .map_err(|e| SourceError::Failed(e.to_string()))?;
    if !(200..300).contains(&code) {
        return Err(SourceError::Failed(format!(
            "visitor id endpoint failed (HTTP {code})"
        )));
    }
    visitor_in_answer(&text)
        .ok_or_else(|| SourceError::Parse("no visitor data in the visitor id answer".into()))
}

fn fetch_visitor(url: &str) -> Result<String, SourceError> {
    let agent = crate::net::agent();
    let answer = pyxee_net::retry_stale(|| {
        agent
            .get(url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .header(USER_AGENT, UA_WEB)
            .header(COOKIE, "SOCS=CAI")
            .call()
    });
    let mut r = answer.map_err(|e| match e {
        ureq::Error::StatusCode(c) => {
            SourceError::Failed(format!("visitor data failed (HTTP {c})"))
        }
        _ => SourceError::Offline,
    })?;
    let body = r
        .body_mut()
        .with_config()
        .limit(crate::net::MAX_ANSWER_BYTES)
        .read_to_string()
        .map_err(|e| SourceError::Failed(e.to_string()))?;
    parse_visitor(&body).ok_or_else(|| SourceError::Parse("no visitor data in the answer".into()))
}

/// The visitor id in a `sw.js_data` answer: a `)]}'` guard line, then JSON somewhere in which the id is a string that
/// starts `Cgt` or `Cgs`. Where it sits has changed before, so every string is looked at.
fn parse_visitor(body: &str) -> Option<String> {
    let json = body.trim_start().strip_prefix(")]}'")?;
    let v: Value = serde_json::from_str(json.trim_start()).ok()?;
    find_visitor(&v)
}

fn find_visitor(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => is_visitor_id(s).then(|| s.clone()),
        Value::Array(items) => items.iter().find_map(find_visitor),
        Value::Object(map) => map.values().find_map(find_visitor),
        _ => None,
    }
}

/// Where `c` is asked, given the endpoint the source was built with (the real one, or a test server's).
fn endpoint_for<'a>(c: &Client, endpoint: &'a str) -> &'a str {
    if c.music_host && endpoint == ENDPOINT {
        MUSIC_ENDPOINT
    } else {
        endpoint
    }
}

/// What the `player` endpoint answered `c` for the video `id`, whatever the status: the status and the body. `Err` only
/// when no answer came at all (offline). The probe tool reads error bodies with this; playing goes through [`post_as`].
pub fn post_raw(c: &Client, endpoint: &str, id: &str) -> Result<(u16, String), SourceError> {
    post_with_gate(c, endpoint, id, None)
}

fn post_with_gate(
    c: &Client,
    endpoint: &str,
    id: &str,
    gate: Option<&Gate>,
) -> Result<(u16, String), SourceError> {
    post_authorized(c, endpoint, id, gate, None)
}

fn player_token(body: String, token: Option<&str>) -> Result<String, SourceError> {
    let Some(token) = token else { return Ok(body) };
    let mut data: Value =
        serde_json::from_str(&body).map_err(|_| SourceError::Parse("player request".into()))?;
    data["serviceIntegrityDimensions"] = json!({"poToken":token});
    Ok(data.to_string())
}

fn post_authorized(
    c: &Client,
    endpoint: &str,
    id: &str,
    gate: Option<&Gate>,
    token: Option<&str>,
) -> Result<(u16, String), SourceError> {
    // A test server is asked as it is; YouTube is asked as a visitor.
    let visitor = (endpoint == ENDPOINT).then(visitor_data).flatten();
    let body = player_token(request_body_with(c, id, visitor.as_deref()), token)?;
    // A question, not an action: a connection the server closed while it sat idle is simply tried again.
    let agent = crate::net::agent();
    let url = endpoint_for(c, endpoint);
    let answer = pyxee_net::retry_stale(|| {
        let mut req = agent
            .post(url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .build()
            .header(USER_AGENT, c.user_agent)
            .header(CONTENT_TYPE, "application/json")
            .header("X-YouTube-Client-Name", c.id)
            .header("X-YouTube-Client-Version", c.version)
            // The consent cookie the website sets once its banner is answered.
            .header(COOKIE, "SOCS=CAI");
        if let Some(v) = &visitor {
            req = req.header("X-Goog-Visitor-Id", v.as_str());
        }
        req.send(&body)
    });
    match answer {
        Ok(mut r) => {
            let status = r.status().as_u16();
            if status == 429
                && let Some(gate) = gate
            {
                // Without a `Retry-After`, two minutes: this holds back direct requests only, never yt-dlp or media.
                let seconds = pyxee_net::retry_after(r.headers()).unwrap_or(120);
                gate.retry_after(seconds);
                return Err(SourceError::RateLimited);
            }
            let text = r
                .body_mut()
                .with_config()
                .limit(crate::net::MAX_ANSWER_BYTES)
                .read_to_string()
                .map_err(|e| SourceError::Failed(e.to_string()))?;
            if endpoint == ENDPOINT {
                note_visitor_in(&text);
            }
            Ok((status, text))
        }
        Err(_) => Err(SourceError::Offline),
    }
}

/// The body of the `player` endpoint's answer to `c` for the video `id`. Only a real "slow down" stops the caller from
/// using yt-dlp; any other refusal may be this client alone.
pub fn post_as(c: &Client, endpoint: &str, id: &str) -> Result<String, SourceError> {
    post_checked(c, endpoint, id, None)
}

fn post_checked(
    c: &Client,
    endpoint: &str,
    id: &str,
    gate: Option<&Gate>,
) -> Result<String, SourceError> {
    authorized_answer(c, endpoint, id, gate, None)
}

fn authorized_answer(
    c: &Client,
    endpoint: &str,
    id: &str,
    gate: Option<&Gate>,
    token: Option<&str>,
) -> Result<String, SourceError> {
    match post_authorized(c, endpoint, id, gate, token)? {
        (200..=299, body) => Ok(body),
        (429, _) => Err(SourceError::RateLimited),
        (code, _) => Err(SourceError::Failed(format!(
            "YouTube's player endpoint failed (HTTP {code})"
        ))),
    }
}

/// The host of an `https` URL (no port), lower-cased; `None` for anything else.
fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// A stream address that may be handed to the player: `https`, on `YouTube`'s media hosts. The answer is trusted, but
/// not so far that whatever it names gets fetched.
pub(crate) fn is_media_url(url: &str) -> bool {
    https_host(url).is_some_and(|h| h.ends_with(".googlevideo.com"))
}

/// `(container, codec)` of a format's `mimeType` (`audio/webm; codecs="opus"`).
fn mime_parts(mime: &str) -> Option<(&str, &str)> {
    let (container, rest) = mime.split_once(';')?;
    let codec = rest.split_once("codecs=")?.1.trim().trim_matches('"');
    Some((container.trim(), codec))
}

/// One audio format the built-in decoder plays, ranked like `ytdlp::FORMAT_SELECTOR` ranks them.
struct Pick<'a> {
    url: &'a str,
    /// 0: Opus in `WebM` (the best quality per bit), 1: AAC-LC in M4A.
    tier: u8,
    ext: &'static str,
    acodec: &'static str,
    kbps: f64,
    /// The size of the stream in bytes, when the answer says.
    bytes: Option<u64>,
}

/// A number the answer gives as a string (`"213"`) or as a number.
fn number_of(v: &Value, key: &str) -> Option<u64> {
    let n = v.get(key)?;
    n.as_u64().or_else(|| n.as_str()?.trim().parse().ok())
}

/// Whether the format is the short preview of a song (a clip of at most 90 seconds, or a tenth less than the whole)
/// that `YouTube` serves when the full stream is withheld, such as for a premium-only song. The song's length is
/// `length_ms`; a format that does not say how long it is, or a short song, is never taken for a preview.
fn is_preview(format: &Value, length_ms: Option<u64>) -> bool {
    let (Some(approx), Some(whole)) = (number_of(format, "approxDurationMs"), length_ms) else {
        return false;
    };
    whole >= 90_000 && (1..=(whole * 9 / 10).min(90_000)).contains(&approx)
}

/// What `ytdlp::FORMAT_SELECTOR` asks for, over the answer's `adaptiveFormats`: Opus in `WebM`, else AAC-LC in M4A,
/// stereo or mono, the best bitrate of the best kind. Formats without a plain `url` (a `signatureCipher` needs the
/// player's JavaScript), the loudness-boosted copies and the dubbed audio tracks are left out. Anything else the build
/// could decode is not offered by `YouTube` in practice, and yt-dlp is there if it ever is.
pub(crate) fn best_url(formats: &[Value], ms: Option<u64>) -> Option<&str> {
    choose(formats, ms).map(|p| p.url)
}

fn choose(formats: &[Value], length_ms: Option<u64>) -> Option<Pick<'_>> {
    let mut picks: Vec<Pick<'_>> = formats
        .iter()
        .filter_map(|f| {
            let url = f.get("url").and_then(Value::as_str)?;
            let (container, codec) = mime_parts(f.get("mimeType").and_then(Value::as_str)?)?;
            let (tier, ext, acodec) = match (container, codec) {
                ("audio/webm", "opus") => (0, "webm", "opus"),
                ("audio/mp4", "mp4a.40.2") => (1, "m4a", "mp4a.40.2"),
                _ => return None,
            };
            if f.get("isDrc").and_then(Value::as_bool) == Some(true)
                || f.pointer("/audioTrack/audioIsDefault")
                    .and_then(Value::as_bool)
                    == Some(false)
                || f.get("audioChannels").and_then(Value::as_u64) > Some(2)
            {
                return None;
            }
            if is_preview(f, length_ms) {
                return None;
            }
            let bits = f
                .get("averageBitrate")
                .or_else(|| f.get("bitrate"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            Some(Pick {
                url,
                tier,
                ext,
                acodec,
                kbps: bits / 1000.0,
                bytes: number_of(f, "contentLength"),
            })
        })
        .collect();
    picks.sort_by(|a, b| a.tier.cmp(&b.tier).then(b.kbps.total_cmp(&a.kbps)));
    picks.into_iter().next()
}

/// The text of a `playabilityStatus` that is not `OK`: its reason, else its status.
fn refusal(status: &Value) -> String {
    let reason = status
        .get("reason")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
        .or_else(|| status.get("status").and_then(Value::as_str))
        .unwrap_or("no reason given");
    crate::scrub(reason)
}

/// Whether the refusal is `YouTube` asking the visitor to prove it is not a bot. That is about the song, the network and
/// the visitor, not about the client: every other client would be told the same, so asking them is only more requests.
#[must_use]
pub fn is_bot_check(e: &SourceError) -> bool {
    matches!(e, SourceError::Unavailable(r) if r.to_lowercase().contains("not a bot"))
}

/// Reads a `player` answer for the video `id`, asked as `client`: the best stream the decoder plays, and what the
/// answer says about the song. A video that is not playable, or has no plain address to offer, is an error the caller
/// answers with the next client, or yt-dlp.
pub fn parse_player_as(client: &Client, body: &str, id: &str) -> Result<StreamInfo, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let status = v.get("playabilityStatus").unwrap_or(&Value::Null);
    if status.get("status").and_then(Value::as_str) != Some("OK") {
        let reason = refusal(status);
        let lower = reason.to_ascii_lowercase();
        if lower.contains("try again later") || lower.contains("too many requests") {
            return Err(SourceError::RateLimited);
        }
        if lower.contains("client") && (lower.contains("no longer") || lower.contains("update")) {
            return Err(SourceError::Unsupported("outdated player client".into()));
        }
        return Err(SourceError::Unavailable(reason));
    }
    let details = v.get("videoDetails").unwrap_or(&Value::Null);
    // An answer about another video is never played under this one's name.
    if details.get("videoId").and_then(Value::as_str) != Some(id) {
        return Err(SourceError::Failed(
            "the player endpoint answered for another video".into(),
        ));
    }
    let formats = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let duration_secs = details
        .get("lengthSeconds")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| *d > 0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length_ms = duration_secs.map(|d| (d * 1000.0) as u64);
    let pick = choose(formats, length_ms)
        .ok_or_else(|| SourceError::Failed("no plain audio stream in the answer".into()))?;
    if !is_media_url(pick.url) {
        return Err(SourceError::Failed(
            "the stream address is not on YouTube's media hosts".into(),
        ));
    }
    let artist = details
        .get("author")
        .and_then(Value::as_str)
        .map(|a| a.strip_suffix(" - Topic").unwrap_or(a).trim())
        .filter(|a| !a.is_empty())
        .map(str::to_string);
    // The title is what names a song behind a pasted link; playing a song never needs it.
    let title = details
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    Ok(StreamInfo {
        url: pick.url.to_string(),
        ext: pick.ext.to_string(),
        acodec: Some(pick.acodec.to_string()),
        abr_kbps: Some(pick.kbps).filter(|k| *k > 0.0),
        headers: vec![("User-Agent".to_string(), client.user_agent.to_string())],
        meta: StreamMeta {
            title,
            artist,
            duration_secs,
            thumbnail: crate::ytdlp::thumbnail(
                details.get("thumbnail").unwrap_or(&Value::Null),
                Some(id),
            ),
            loudness_db: loudness_of(&v),
        },
    })
}

/// [`parse_player_as`] for the first client.
pub fn parse_player(body: &str, id: &str) -> Result<StreamInfo, SourceError> {
    parse_player_as(&VISIONOS, body, id)
}

/// How much louder than the reference level `YouTube` says the song is (`playerConfig.audioConfig.loudnessDb`; a
/// negative number is a quiet song). Not every client reports it.
fn loudness_of(answer: &Value) -> Option<f64> {
    answer
        .pointer("/playerConfig/audioConfig/loudnessDb")
        .and_then(Value::as_f64)
        .filter(|d| d.is_finite() && d.abs() <= 60.0)
}

/// One ranged GET of `url` with `headers`: whether the media host hands out those bytes.
fn range_get(url: &str, headers: &[(String, String)], range: &str) -> Result<(), SourceError> {
    let agent = crate::net::agent();
    let answer = pyxee_net::retry_stale(|| {
        let mut req = agent
            .get(url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .build();
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        pyxee_net::media_get(url, req.header(RANGE, range), true)
    });
    match answer {
        Ok(_) => Ok(()),
        Err(ureq::Error::StatusCode(429)) => Err(SourceError::RateLimited),
        Err(ureq::Error::StatusCode(c)) => Err(SourceError::Failed(format!(
            "the media host refused the stream address (HTTP {c})"
        ))),
        Err(_) => Err(SourceError::Offline),
    }
}

/// What the media host said to the one-byte check of a stream (see [`probe`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Probe {
    /// It handed out the byte: the stream plays.
    Fine,
    /// It is limiting requests (HTTP 429), or a limit it set a moment ago still holds. That says nothing about the
    /// client or its stream: the next client is asked, and this stream is kept in case none does better.
    Limited,
    /// No answer from the media host. The player endpoint did answer, so the network is up: the next client is asked.
    Unreachable,
    /// It refused the address (this client's URLs need something this network does not have): the client rests.
    Refused(String),
}

impl Probe {
    /// The stream as one client's answer, for a caller that asks one client only.
    fn into_result(self, stream: StreamInfo) -> Result<StreamInfo, SourceError> {
        match self {
            Self::Fine => Ok(stream),
            Self::Limited => Err(SourceError::RateLimited),
            Self::Unreachable => Err(SourceError::Offline),
            Self::Refused(why) => Err(SourceError::Failed(why)),
        }
    }
}

/// Asks the media host for the first byte of `stream`, which is what opening it does. An address the host refuses
/// (this client's URLs need something this network does not have, or the answer was stale) must not be handed to the
/// player: it would fail there, where yt-dlp can no longer be asked. Refused here, the caller asks the next client.
fn probe(stream: &StreamInfo) -> Probe {
    match range_get(&stream.url, &stream.headers, "bytes=0-0") {
        Ok(()) => Probe::Fine,
        Err(SourceError::RateLimited) => Probe::Limited,
        Err(SourceError::Offline) => Probe::Unreachable,
        Err(e) => Probe::Refused(e.to_string()),
    }
}

/// How a client fared for one video, as the probe tool reports it. The stream address is kept private: it carries a
/// signature and is never printed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diagnosis {
    pub client: &'static str,
    /// What the `player` request came to: `HTTP 200`, `HTTP 403`, `rate limited`, `offline`.
    pub answer: String,
    /// `OK`, or the status and reason the answer refused with.
    pub playability: Option<String>,
    /// Audio formats the answer offers with a plain address, and those that need the player's cipher.
    pub audio_plain: usize,
    pub audio_ciphered: usize,
    /// The format Pyxee would play: `webm/opus 135 kbps`.
    pub pick: Option<String>,
    pub length_secs: Option<f64>,
    /// The longest `approxDurationMs` any audio format claims, in milliseconds.
    pub approx_ms: Option<u64>,
    /// Every format Pyxee could play is the short clip `YouTube` serves instead of a withheld song.
    pub preview: bool,
    pub loudness_db: Option<f64>,
    /// What the answer's `streamingData` holds besides the audio the probe counted: `adaptive 11, muxed 2, SABR`.
    pub streaming: Option<String>,
    /// The request was made as a visitor.
    pub visitor: bool,
    /// The media host's answer to the first byte of the stream, and to one from the middle of it.
    pub first_byte: Option<String>,
    pub mid_stream: Option<String>,
    pub millis: u128,
    url: Option<String>,
    bytes: Option<u64>,
}

/// The verdict on one client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A stream that opens at both ends: use it.
    Pass,
    /// A stream that opens at the start but is refused in the middle (or could not be tried there): a song may stop.
    Partial,
    /// No stream.
    Fail,
}

impl Diagnosis {
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        let ok = |t: &Option<String>| t.as_deref().is_some_and(|t| t.starts_with("ok"));
        match (ok(&self.first_byte), ok(&self.mid_stream)) {
            (true, true) => Verdict::Pass,
            (true, false) => Verdict::Partial,
            _ => Verdict::Fail,
        }
    }

    /// Why a client that failed did, in a few words.
    #[must_use]
    pub fn why(&self) -> String {
        if self.answer != "HTTP 200" {
            return self.answer.clone();
        }
        match self.playability.as_deref() {
            Some("OK") | None => {}
            Some(p) => return p.to_string(),
        }
        if self.preview {
            return "only the short preview".into();
        }
        if self.pick.is_none() {
            return if self.audio_ciphered > 0 && self.audio_plain == 0 {
                "formats need the cipher".into()
            } else {
                "no playable audio format".into()
            };
        }
        self.first_byte
            .iter()
            .chain(self.mid_stream.iter())
            .find(|t| !t.starts_with("ok"))
            .cloned()
            .unwrap_or_default()
    }
}

/// The parts of `streamingData`, in a few words: what formats there are and whether the address is one the server
/// builds as the player goes (SABR, which needs a protocol Pyxee does not speak) or a manifest.
fn streaming_shape(data: Option<&Value>) -> String {
    let Some(data) = data.filter(|d| d.is_object()) else {
        return "none".into();
    };
    let count = |k: &str| data.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    let mut parts = vec![
        format!("adaptive {}", count("adaptiveFormats")),
        format!("muxed {}", count("formats")),
    ];
    for (key, name) in [
        ("serverAbrStreamingUrl", "SABR"),
        ("hlsManifestUrl", "HLS"),
        ("dashManifestUrl", "DASH"),
    ] {
        if data.get(key).is_some() {
            parts.push(name.into());
        }
    }
    parts.join(", ")
}

/// What `YouTube` says went wrong in an error answer (`{"error":{"code":400,"message":"..."}}`), scrubbed and short.
fn error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let m = v.pointer("/error/message")?.as_str()?;
    Some(crate::scrub(&m.chars().take(120).collect::<String>()))
}

/// Reads one `player` answer as the probe tool reports it: what it offers and what Pyxee would take from it. It
/// touches no network.
#[must_use]
pub fn analyse(client: &Client, body: &str, id: &str) -> Diagnosis {
    let mut d = Diagnosis {
        client: client.key,
        answer: "HTTP 200".into(),
        ..Diagnosis::default()
    };
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        d.playability = Some("the answer is not JSON".into());
        return d;
    };
    let status = v.get("playabilityStatus").unwrap_or(&Value::Null);
    let state = status.get("status").and_then(Value::as_str).unwrap_or("?");
    d.playability = Some(if state == "OK" {
        "OK".into()
    } else {
        format!("{state}: {}", refusal(status))
    });
    let details = v.get("videoDetails").unwrap_or(&Value::Null);
    d.length_secs = details
        .get("lengthSeconds")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|l| *l > 0.0);
    d.loudness_db = loudness_of(&v);
    d.streaming = Some(streaming_shape(v.get("streamingData")));
    let formats = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let audio: Vec<&Value> = formats
        .iter()
        .filter(|f| {
            f.get("mimeType")
                .and_then(Value::as_str)
                .is_some_and(|m| m.starts_with("audio/"))
        })
        .collect();
    d.audio_plain = audio.iter().filter(|f| f.get("url").is_some()).count();
    d.audio_ciphered = audio
        .iter()
        .filter(|f| f.get("url").is_none() && f.get("signatureCipher").is_some())
        .count();
    d.approx_ms = audio
        .iter()
        .filter_map(|f| number_of(f, "approxDurationMs"))
        .max();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length_ms = d.length_secs.map(|l| (l * 1000.0) as u64);
    let candidates = choose(formats, None);
    let pick = choose(formats, length_ms);
    d.preview =
        pick.is_none() && candidates.is_some() && formats.iter().any(|f| is_preview(f, length_ms));
    if state == "OK"
        && details.get("videoId").and_then(Value::as_str) == Some(id)
        && let Some(p) = pick
        && is_media_url(p.url)
    {
        d.pick = Some(format!(
            "{}/{} {:.0} kbps",
            p.ext,
            p.acodec.split('.').next().unwrap_or(p.acodec),
            p.kbps
        ));
        d.url = Some(p.url.to_string());
        d.bytes = p.bytes;
    }
    d
}

/// Asks as `client` for the video `id` and tries the stream it gives, at its start and in its middle. One request
/// for the answer and two for the bytes: the probe tool's whole cost per client and song.
#[must_use]
pub fn diagnose(client: &Client, id: &str) -> Diagnosis {
    let started = Instant::now();
    let visitor = visitor_data().is_some();
    let mut d = match post_raw(client, ENDPOINT, id) {
        Ok((200..=299, body)) => analyse(client, &body, id),
        Ok((code, body)) => Diagnosis {
            client: client.key,
            answer: match (code, error_message(&body)) {
                (429, _) => "rate limited".into(),
                (code, Some(m)) => format!("HTTP {code}: {m}"),
                (code, None) => format!("HTTP {code}"),
            },
            ..Diagnosis::default()
        },
        Err(_) => Diagnosis {
            client: client.key,
            answer: "offline".into(),
            ..Diagnosis::default()
        },
    };
    d.visitor = visitor;
    if let Some(url) = d.url.clone() {
        let headers = [("User-Agent".to_string(), client.user_agent.to_string())];
        let say = |r: Result<(), SourceError>| match r {
            Ok(()) => "ok".to_string(),
            Err(SourceError::RateLimited) => "rate limited".to_string(),
            Err(SourceError::Offline) => "offline".to_string(),
            Err(e) => crate::scrub(&e.to_string()),
        };
        d.first_byte = Some(say(range_get(&url, &headers, "bytes=0-0")));
        d.mid_stream = Some(match d.bytes {
            Some(n) if n > 2 => {
                let at = n / 2;
                say(range_get(&url, &headers, &format!("bytes={at}-{at}")))
            }
            _ => "skipped (the answer gives no size)".into(),
        });
    }
    d.millis = started.elapsed().as_millis();
    d
}

/// The audio stream of the video `id`, asked of `endpoint` (see [`ENDPOINT`]) as `client` and checked to be
/// fetchable.
pub fn fetch_stream_as(
    client: &Client,
    endpoint: &str,
    id: &str,
) -> Result<StreamInfo, SourceError> {
    let stream = parse_player_as(client, &post_as(client, endpoint, id)?, id)?;
    probe(&stream).into_result(stream)
}

/// The audio stream of the video `id`: every eligible client of the ladder in turn (see [`plan`] and [`run_ladder`])
/// until one gives a stream the media host hands out.
pub fn fetch_stream(endpoint: &str, id: &str) -> Result<StreamInfo, SourceError> {
    let gate = Gate::new(GateConfig::NONE);
    let mut stream = fetch_counted(endpoint, id, &gate)?;
    if endpoint == ENDPOINT && stream.meta.loudness_db.is_none() {
        stream.meta.loudness_db = extra_level(endpoint, id, &gate);
    }
    Ok(stream)
}

pub(crate) fn extra_level(endpoint: &str, id: &str, gate: &Gate) -> Option<f64> {
    let client = CLIENTS.iter().find(|c| c.key == LOUDNESS_CLIENT)?;
    let body = gate
        .player("loudness", 1, || {
            post_checked(client, endpoint, id, Some(gate))
        })
        .ok()?;
    loudness_of(&serde_json::from_str(&body).ok()?)
}

/// Whether `YouTube` refused the video for a reason no client and no yt-dlp run can get past: it is blocked where the
/// listener is, private, or must be bought. A refusal that a sign-in may lift (an age check, members only, premium,
/// the bot check) is not one: another client, or yt-dlp with the listener's cookies, may still play it.
pub(crate) fn unplayable_anywhere(e: &SourceError) -> bool {
    matches!(e, SourceError::Unavailable(reason) if {
        let r = reason.to_ascii_lowercase();
        ["country", "region", "private video", "purchase", "rent this"].iter().any(|s| r.contains(s))
    })
}

pub(crate) fn fetch_counted(
    endpoint: &str,
    id: &str,
    gate: &Gate,
) -> Result<StreamInfo, SourceError> {
    fetch_stream_from(gate, &eligible(endpoint), endpoint, id)
}

/// The clients a song may be asked of at `endpoint`, in the order of the ladder (see [`CLIENTS_VAR`]).
fn eligible(endpoint: &str) -> Vec<&'static Client> {
    let setting = std::env::var(CLIENTS_VAR).ok();
    let mut clients = ladder_from(setting.as_deref());
    if endpoint == ENDPOINT
        && setting.as_deref().is_none_or(|v| v.trim().is_empty())
        && let Some(tv) = CLIENTS.iter().find(|c| c.key == "TVHTML5")
    {
        clients.insert(2, tv);
    }
    if endpoint == ENDPOINT && crate::po::provider().is_some() {
        if setting.as_deref().is_none_or(|v| v.trim().is_empty())
            && let Some(android) = CLIENTS.iter().find(|c| c.key == "ANDROID")
        {
            clients.push(android);
        }
        clients.retain(|c| c.eligible(true));
    } else {
        clients.retain(|c| c.eligible(false));
    }
    clients
}

/// The last option for the video `id`, once every client that was not resting and yt-dlp gave no stream: the client
/// that was refused longest ago (before `since`, when this song was first looked for) is asked again although its rest
/// is not over. `None` when no client is resting, so there is nothing left to try.
pub(crate) fn last_resort(
    endpoint: &str,
    id: &str,
    gate: &Gate,
    since: Instant,
) -> Option<Result<StreamInfo, SourceError>> {
    let memory = memory_for(endpoint);
    let pick = oldest_resting(
        &memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        &eligible(endpoint),
        since,
        Instant::now(),
    )?;
    log::info!(
        "resolve: last resort: asking {} again, the client refused longest ago (its rest is not over)",
        pick.key
    );
    Some(run_ladder(endpoint, &[pick], memory, |_, c| {
        ask(gate, c, endpoint, id, "retry")
    }))
}

/// Of `clients`, the one still resting at `now` that was refused longest ago, before `since`.
fn oldest_resting(
    m: &Memory,
    clients: &[&'static Client],
    since: Instant,
    now: Instant,
) -> Option<&'static Client> {
    clients
        .iter()
        .filter(|c| {
            m.cooling
                .iter()
                .any(|(k, until)| *k == c.key && *until > now)
        })
        .filter_map(|c| m.strikes.get(c.key).map(|(_, at)| (*at, *c)))
        .filter(|(at, _)| *at < since)
        .min_by_key(|(at, _)| *at)
        .map(|(_, c)| c)
}

/// What is remembered about the clients at `endpoint`: `YouTube`'s for the real one; each test server has its own.
fn memory_for(endpoint: &str) -> &'static Mutex<Memory> {
    static OTHERS: OnceLock<Mutex<std::collections::HashMap<String, &'static Mutex<Memory>>>> =
        OnceLock::new();
    if endpoint == ENDPOINT {
        return memory();
    }
    let mut others = OTHERS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    others
        .entry(endpoint.to_owned())
        .or_insert_with(|| Box::leak(Box::new(Mutex::new(Memory::default()))))
}

fn proofs(
    c: &Client,
    endpoint: &str,
    id: &str,
) -> Result<(Option<String>, Option<String>), SourceError> {
    use TokenContext::{Both, Player, Streaming};
    if c.token == TokenContext::None {
        return Ok((None, None));
    }
    let missing = || SourceError::Failed("The optional playback helper is unavailable".into());
    if endpoint != ENDPOINT {
        return Err(missing());
    }
    let provider = crate::po::provider().ok_or_else(missing)?;
    let session = if matches!(c.token, Streaming | Both) {
        Some(
            provider
                .session(&visitor_data().ok_or_else(missing)?)
                .ok_or_else(missing)?
                .value,
        )
    } else {
        None
    };
    let content = if matches!(c.token, Player | Both) {
        Some(provider.content(id).ok_or_else(missing)?.value)
    } else {
        None
    };
    Ok((content, session))
}

fn fetch_stream_from(
    gate: &Gate,
    ladder: &[&'static Client],
    endpoint: &str,
    id: &str,
) -> Result<StreamInfo, SourceError> {
    let memory = memory_for(endpoint);
    let tries = {
        let m = memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        let (plain, protected): (Vec<_>, Vec<_>) = ladder
            .iter()
            .copied()
            .partition(|c| c.token == TokenContext::None);
        let mut ordered = plan(&plain, m.last_good, &m.cooling, now);
        // Plain clients first: a token client costs the playback helper a run.
        ordered.extend(plan(&protected, m.last_good, &m.cooling, now));
        let resting: Vec<_> = ladder
            .iter()
            .filter(|c| !ordered.iter().any(|o| o.key == c.key))
            .map(|c| c.key)
            .collect();
        if !resting.is_empty() {
            log::info!(
                "resolve: skipping {} (refused a short while ago, still resting)",
                resting.join(", ")
            );
        }
        ordered
    };
    run_ladder(endpoint, &tries, memory, |attempt, client| {
        ask(
            gate,
            client,
            endpoint,
            id,
            if attempt == 0 { "resolve" } else { "retry" },
        )
    })
}

/// One client's answer for a song: its stream and what the media host said to it, or why there is none.
type Attempt = Result<(StreamInfo, Probe), SourceError>;

/// Asks `client` for the stream of the video `id`, in the gate's turn for player requests.
fn ask(gate: &Gate, client: &'static Client, endpoint: &str, id: &str, what: &str) -> Attempt {
    gate.player(what, 1, || {
        let (content, session) = proofs(client, endpoint, id)?;
        let body = authorized_answer(client, endpoint, id, Some(gate), content.as_deref())?;
        let body = if client.javascript {
            if endpoint != ENDPOINT {
                return Err(SourceError::Parse("Local player script disabled".into()));
            }
            crate::player_js::prepare(&body, id, VISITOR_PATH.get().and_then(|p| p.parent()))?
        } else {
            body
        };
        let mut stream = parse_player_as(client, &body, id)?;
        if let Some(value) = session {
            stream.url = crate::player_js::replace(&stream.url, "pot", &value);
        }
        let verdict = probe(&stream);
        Ok((stream, verdict))
    })
}

/// Asks the clients `tries` in turn, through `attempt`, until one gives a stream the media host hands out, and logs
/// one line for every client: what it answered and what is tried next.
///
/// - A refused stream or a failing client: the client rests for a while (see [`Memory::refused`]), the next is asked.
/// - A media host limiting requests (HTTP 429): the stream is kept, in case no client does better, and the client
///   does not rest; the next is asked.
/// - A host that does not answer: the clients that ask the same host are skipped, the others are asked.
/// - A bot check: the visitor id is renewed once and the next client is asked; it says nothing about the client.
/// - A video that is blocked where the listener is, private or for sale: no client can play it; the ladder ends.
/// - A rate limit of the player endpoint itself: every other client would meet it too; the ladder ends, and the
///   caller tries yt-dlp, which that limit does not hold back.
fn run_ladder(
    endpoint: &str,
    tries: &[&'static Client],
    memory: &Mutex<Memory>,
    mut attempt: impl FnMut(usize, &'static Client) -> Attempt,
) -> Result<StreamInfo, SourceError> {
    let lock = || {
        memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let mut last: Option<SourceError> = None;
    let mut held: Option<StreamInfo> = None;
    let mut unreachable: Vec<String> = Vec::new();
    let mut visitor_renewed = false;
    let mut asked = 0;
    for (i, client) in tries.iter().copied().enumerate() {
        let host = host_of(endpoint_for(client, endpoint));
        if unreachable.contains(&host) {
            log::info!("resolve: skipping {} ({host} did not answer)", client.key);
            continue;
        }
        let found = attempt(asked, client);
        asked += 1;
        if matches!(found, Err(SourceError::Offline)) {
            unreachable.push(host.clone());
        }
        let next = tries[i + 1..]
            .iter()
            .find(|c| !unreachable.contains(&host_of(endpoint_for(c, endpoint))))
            .map_or_else(
                || "no client left".to_owned(),
                |c| format!("trying {}", c.key),
            );
        match found {
            Ok((stream, Probe::Fine)) => {
                lock().served(client.key);
                return Ok(stream);
            }
            Ok((stream, Probe::Limited)) => {
                log::info!(
                    "resolve: {} gave a stream but its media host is limiting requests (HTTP 429); stream kept; {next}",
                    client.key
                );
                held.get_or_insert(stream);
            }
            Ok((_, Probe::Unreachable)) => {
                log::info!(
                    "resolve: {} gave a stream but its media host did not answer the check; {next}",
                    client.key
                );
                last.get_or_insert(SourceError::Offline);
            }
            Ok((_, Probe::Refused(why))) => {
                log::info!(
                    "resolve: {} gave a stream its media host refused ({}); it rests; {next}",
                    client.key,
                    crate::scrub(&why)
                );
                lock().refused(client.key, Instant::now() + COOLDOWN);
                last = Some(SourceError::Failed(why));
            }
            Err(SourceError::RateLimited) => {
                let then = if held.is_some() {
                    "the stream kept earlier is used"
                } else {
                    "next: yt-dlp"
                };
                log::info!(
                    "resolve: {} was rate limited; every other client would be refused too; {then}",
                    client.key
                );
                return held.ok_or(SourceError::RateLimited);
            }
            Err(SourceError::Offline) => {
                log::info!("resolve: {} could not reach {host}; {next}", client.key);
                last.get_or_insert(SourceError::Offline);
            }
            Err(e) if unplayable_anywhere(&e) => {
                log::info!(
                    "resolve: {} says no client can play it ({}); the ladder ends",
                    client.key,
                    crate::scrub(&e.to_string())
                );
                return held.ok_or(e);
            }
            Err(e) => {
                let bot = is_bot_check(&e);
                // An unavailable video, a bot check or a busy script worker says nothing about this client: it does
                // not rest.
                let rests = !bot
                    && !matches!(e, SourceError::Unavailable(_))
                    && !crate::player_js::is_busy(&e);
                if bot && !visitor_renewed && endpoint == ENDPOINT {
                    forget_visitor_data();
                    visitor_renewed = true;
                }
                log::info!(
                    "resolve: {} gave no stream ({}){}; {next}",
                    client.key,
                    crate::scrub(&e.to_string()),
                    if rests { "; it rests" } else { "" }
                );
                if rests {
                    lock().refused(client.key, Instant::now() + COOLDOWN);
                }
                last = Some(e);
            }
        }
    }
    if let Some(stream) = held {
        log::info!(
            "resolve: no client did better; using the stream whose media host was limiting requests"
        );
        return Ok(stream);
    }
    Err(last.unwrap_or_else(|| SourceError::Failed("no client to ask".into())))
}

/// The host of `url` (without scheme or path), or `url` itself when it has none.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?']).next().unwrap_or(rest).to_owned()
}

/// One video-only stream of a video, for the picture behind Now Playing (muted: it carries no sound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoStream {
    pub url: String,
    /// The whole `mimeType`, codecs included, for the window to ask whether it can play it.
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// Codecs in the order they are offered at the same height: VP9 (`WebView2` plays it in hardware on most PCs, and it is
/// what `YouTube` has above 1080p), then H.264, then AV1 (not every PC decodes it).
fn video_rank(mime: &str) -> Option<u8> {
    let (container, codec) = mime_parts(mime)?;
    match (container, codec.split('.').next().unwrap_or(codec)) {
        ("video/webm", "vp9" | "vp09") => Some(0),
        ("video/mp4", "avc1") => Some(1),
        ("video/mp4", "av01") => Some(2),
        _ => None,
    }
}

/// The video-only streams of a `player` answer's `adaptiveFormats` that are at most `max_height` tall, on `YouTube`'s
/// media hosts and with a plain address: tallest first, then by codec (see [`video_rank`]), then the smoother. HDR
/// copies are left out (they look washed out on a plain screen).
#[must_use]
pub fn choose_videos(formats: &[Value], max_height: u32) -> Vec<VideoStream> {
    let mut found: Vec<(u8, VideoStream)> = formats
        .iter()
        .filter_map(|f| {
            let url = f.get("url").and_then(Value::as_str)?;
            let mime = f.get("mimeType").and_then(Value::as_str)?;
            let rank = video_rank(mime)?;
            let height = u32::try_from(f.get("height").and_then(Value::as_u64)?).ok()?;
            let hdr = f
                .get("colorInfo")
                .and_then(|c| c.get("transferCharacteristics"))
                .and_then(Value::as_str)
                .is_some_and(|t| t.contains("SMPTEST2084") || t.contains("ARIB_STD_B67"));
            if height == 0 || height > max_height || hdr || !is_media_url(url) {
                return None;
            }
            Some((
                rank,
                VideoStream {
                    url: url.to_owned(),
                    mime: mime.to_owned(),
                    width: f
                        .get("width")
                        .and_then(Value::as_u64)
                        .and_then(|w| u32::try_from(w).ok())
                        .unwrap_or(0),
                    height,
                    fps: f
                        .get("fps")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        .unwrap_or(0),
                },
            ))
        })
        .collect();
    found.sort_by(|(ra, a), (rb, b)| {
        b.height
            .cmp(&a.height)
            .then(ra.cmp(rb))
            .then(b.fps.cmp(&a.fps))
    });
    found.into_iter().map(|(_, v)| v).collect()
}

/// Reads a `player` answer for the video `id`: its video-only streams up to `max_height`.
pub fn parse_videos(
    body: &str,
    id: &str,
    max_height: u32,
) -> Result<Vec<VideoStream>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let status = v.get("playabilityStatus").unwrap_or(&Value::Null);
    if status.get("status").and_then(Value::as_str) != Some("OK") {
        return Err(SourceError::Unavailable(refusal(status)));
    }
    if v.pointer("/videoDetails/videoId").and_then(Value::as_str) != Some(id) {
        return Err(SourceError::Failed(
            "the player endpoint answered for another video".into(),
        ));
    }
    let formats = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    Ok(choose_videos(formats, max_height))
}

/// The video streams of `id` (for the picture behind Now Playing): the clients of the ladder in turn until one lists
/// some. One request each; a rate limit or being offline ends it at once. Nothing is learned about the clients here
/// (that is the audio's business), and nothing is probed: the window tries the next stream if one will not play.
pub fn fetch_videos(
    endpoint: &str,
    id: &str,
    max_height: u32,
) -> Result<Vec<VideoStream>, SourceError> {
    counted_videos(endpoint, id, max_height, &Gate::new(GateConfig::NONE))
}

pub(crate) fn counted_videos(
    endpoint: &str,
    id: &str,
    max_height: u32,
    gate: &Gate,
) -> Result<Vec<VideoStream>, SourceError> {
    let mut last = SourceError::Failed("no client to ask".into());
    for (index, client) in ladder_from(std::env::var(CLIENTS_VAR).ok().as_deref())
        .into_iter()
        .enumerate()
    {
        match gate
            .player(if index == 0 { "video" } else { "retry" }, 1, || {
                post_checked(client, endpoint, id, Some(gate))
            })
            .and_then(|body| parse_videos(&body, id, max_height))
        {
            Ok(found) if !found.is_empty() => return Ok(found),
            Ok(_) => last = SourceError::Failed("no video stream in the answer".into()),
            Err(
                e @ (SourceError::RateLimited | SourceError::Offline | SourceError::Unavailable(_)),
            ) => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
// The JSON fixtures take their formats by value so that the call sites read like the literals they build.
#[allow(clippy::needless_pass_by_value)]
mod tests {
    use super::*;
    use crate::ytmusic::testserver;
    use serde_json::json;

    const ID: &str = "abc12345678";

    fn video(mime: &str, height: u64, fps: u64, extra: Value) -> Value {
        let mut f = json!({
            "url": format!("https://rr1---sn-x.googlevideo.com/videoplayback?h={height}&m={}", mime.len()),
            "mimeType": mime,
            "width": height * 16 / 9,
            "height": height,
            "fps": fps,
        });
        if let (Some(f), Some(e)) = (f.as_object_mut(), extra.as_object()) {
            f.extend(e.clone());
        }
        f
    }

    #[test]
    fn video_streams_are_the_tallest_allowed_first_then_vp9_then_h264_then_av1() {
        let formats = vec![
            video("video/mp4; codecs=\"avc1.640028\"", 1080, 30, json!({})),
            video("video/webm; codecs=\"vp9\"", 1080, 30, json!({})),
            video("video/webm; codecs=\"vp9\"", 2160, 60, json!({})),
            video("video/mp4; codecs=\"av01.0.08M.08\"", 1080, 30, json!({})),
            video(
                "video/webm; codecs=\"vp9.2\"",
                1440,
                30,
                json!({"colorInfo": {"transferCharacteristics": "COLOR_TRANSFER_CHARACTERISTICS_SMPTEST2084"}}),
            ),
            video("video/webm; codecs=\"vp9\"", 720, 60, json!({})),
            video("video/webm; codecs=\"vp9\"", 720, 30, json!({})),
            audio(251, "audio/webm; codecs=\"opus\"", 130, &json!({})),
            json!({"url": "https://evil.example/v", "mimeType": "video/webm; codecs=\"vp9\"", "height": 480}),
            json!({"signatureCipher": "s=x", "mimeType": "video/webm; codecs=\"vp9\"", "height": 480}),
        ];
        let picked: Vec<(u32, String, u32)> = choose_videos(&formats, 1080)
            .into_iter()
            .map(|v| {
                (
                    v.height,
                    v.mime.split(';').next().unwrap().to_owned()
                        + &v.mime[v.mime.find('"').unwrap()..],
                    v.fps,
                )
            })
            .collect();
        assert_eq!(
            picked,
            vec![
                (1080, "video/webm\"vp9\"".into(), 30),
                (1080, "video/mp4\"avc1.640028\"".into(), 30),
                (1080, "video/mp4\"av01.0.08M.08\"".into(), 30),
                (720, "video/webm\"vp9\"".into(), 60),
                (720, "video/webm\"vp9\"".into(), 30),
            ]
        );
        assert_eq!(choose_videos(&formats, 2160)[0].height, 2160);
        assert_eq!(choose_videos(&formats, 360), Vec::new());
    }

    #[test]
    fn a_player_answer_gives_its_videos_or_says_why_not() {
        let ok = json!({
            "playabilityStatus": {"status": "OK"},
            "videoDetails": {"videoId": ID},
            "streamingData": {"adaptiveFormats": [video("video/webm; codecs=\"vp9\"", 720, 30, json!({}))]},
        });
        assert_eq!(parse_videos(&ok.to_string(), ID, 1080).unwrap().len(), 1);
        let other =
            json!({"playabilityStatus": {"status": "OK"}, "videoDetails": {"videoId": "zzz"}});
        assert!(parse_videos(&other.to_string(), ID, 1080).is_err());
        let refused =
            json!({"playabilityStatus": {"status": "UNPLAYABLE", "reason": "Video unavailable"}});
        assert!(matches!(
            parse_videos(&refused.to_string(), ID, 1080),
            Err(SourceError::Unavailable(_))
        ));
    }

    fn audio(itag: u32, mime: &str, kbps: u32, extra: &Value) -> Value {
        let mut f = json!({
            "itag": itag,
            "url": format!("https://rr1---sn-x.googlevideo.com/videoplayback?itag={itag}"),
            "mimeType": mime,
            "bitrate": kbps * 1000 + 5000,
            "averageBitrate": kbps * 1000,
            "audioChannels": 2,
        });
        f.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        f
    }

    fn opus(itag: u32, kbps: u32) -> Value {
        audio(itag, "audio/webm; codecs=\"opus\"", kbps, &json!({}))
    }

    fn aac(itag: u32, kbps: u32) -> Value {
        audio(itag, "audio/mp4; codecs=\"mp4a.40.2\"", kbps, &json!({}))
    }

    fn answer(formats: Vec<Value>) -> String {
        json!({
            "playabilityStatus": { "status": "OK" },
            "videoDetails": {
                "videoId": ID,
                "title": "Neon Harbor",
                "author": "Lowtide - Topic",
                "lengthSeconds": "213",
                "thumbnail": { "thumbnails": [
                    { "url": "https://i.ytimg.com/vi/abc12345678/default.jpg", "width": 120, "height": 90 },
                    { "url": "https://i.ytimg.com/vi/abc12345678/hq720.jpg", "width": 1280, "height": 720 },
                ] },
            },
            "streamingData": { "adaptiveFormats": formats },
        })
        .to_string()
    }

    #[test]
    fn opus_in_webm_wins_and_the_song_details_are_reported() {
        let s = parse_player(
            &answer(vec![
                aac(140, 129),
                opus(250, 70),
                opus(251, 135),
                opus(249, 50),
            ]),
            ID,
        )
        .unwrap();
        assert!(s.url.contains("itag=251"), "{}", s.url);
        assert_eq!(
            (s.ext.as_str(), s.acodec.as_deref(), s.abr_kbps),
            ("webm", Some("opus"), Some(135.0))
        );
        assert_eq!(s.meta.title.as_deref(), Some("Neon Harbor"));
        assert_eq!(s.meta.artist.as_deref(), Some("Lowtide"));
        assert_eq!(s.meta.duration_secs, Some(213.0));
        assert_eq!(
            s.meta.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/abc12345678/hq720.jpg")
        );
        assert_eq!(s.headers.len(), 1);
        assert_eq!(s.headers[0].0, "User-Agent");
        assert_eq!(s.headers[0].1, VISIONOS.user_agent);
    }

    #[test]
    fn aac_lc_is_the_fallback_and_the_best_bitrate_of_a_kind_wins() {
        let s = parse_player(&answer(vec![aac(139, 48), aac(140, 129)]), ID).unwrap();
        assert!(s.url.contains("itag=140"), "{}", s.url);
        assert_eq!(
            (s.ext.as_str(), s.acodec.as_deref()),
            ("m4a", Some("mp4a.40.2"))
        );
    }

    #[test]
    fn formats_the_player_cannot_use_are_left_out() {
        let heaac = audio(139, "audio/mp4; codecs=\"mp4a.40.5\"", 48, &json!({}));
        let surround = audio(
            258,
            "audio/mp4; codecs=\"mp4a.40.2\"",
            384,
            &json!({ "audioChannels": 6 }),
        );
        let boosted = audio(
            251,
            "audio/webm; codecs=\"opus\"",
            140,
            &json!({ "isDrc": true }),
        );
        let dubbed = audio(
            251,
            "audio/webm; codecs=\"opus\"",
            140,
            &json!({ "audioTrack": { "audioIsDefault": false } }),
        );
        let ciphered = json!({
            "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 140_000,
            "signatureCipher": "s=abc&url=https%3A%2F%2Fx",
        });
        let video = audio(137, "video/mp4; codecs=\"avc1.640028\"", 4000, &json!({}));
        let only_junk = vec![heaac, surround, boosted, dubbed, ciphered, video];
        assert!(matches!(
            parse_player(&answer(only_junk.clone()), ID),
            Err(SourceError::Failed(m)) if m.contains("no plain audio stream")
        ));
        // With one good format among them, that one is chosen.
        let mut with_good = only_junk;
        with_good.push(aac(140, 129));
        let s = parse_player(&answer(with_good), ID).unwrap();
        assert!(s.url.contains("itag=140"), "{}", s.url);
        // The original audio track is kept when a language is marked as the default one.
        let original = audio(
            251,
            "audio/webm; codecs=\"opus\"",
            140,
            &json!({ "audioTrack": { "audioIsDefault": true } }),
        );
        assert!(parse_player(&answer(vec![original]), ID).is_ok());
    }

    #[test]
    fn an_unplayable_video_is_unavailable_with_its_reason() {
        let body =
            json!({ "playabilityStatus": { "status": "ERROR", "reason": "Video unavailable" } })
                .to_string();
        assert_eq!(
            parse_player(&body, ID),
            Err(SourceError::Unavailable("Video unavailable".into()))
        );
        let body = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED" } }).to_string();
        assert_eq!(
            parse_player(&body, ID),
            Err(SourceError::Unavailable("LOGIN_REQUIRED".into()))
        );
    }

    #[test]
    fn an_answer_about_another_video_or_off_the_media_hosts_is_refused() {
        assert!(matches!(
            parse_player(&answer(vec![opus(251, 135)]), "zzz12345678"),
            Err(SourceError::Failed(m)) if m.contains("another video")
        ));
        for bad in [
            "http://rr1---sn-x.googlevideo.com/videoplayback",
            "https://evil.example/videoplayback",
            "https://googlevideo.com.evil.example/videoplayback",
            "https://user@evil.example/?x=.googlevideo.com",
            "ftp://rr1---sn-x.googlevideo.com/x",
        ] {
            let mut f = opus(251, 135);
            f["url"] = json!(bad);
            assert!(
                matches!(
                    parse_player(&answer(vec![f]), ID),
                    Err(SourceError::Failed(_))
                ),
                "{bad}"
            );
        }
        assert!(is_media_url(
            "https://rr1---sn-x.googlevideo.com:443/videoplayback?a=b"
        ));
    }

    #[test]
    fn answers_in_an_unexpected_shape_are_errors_and_never_panics() {
        for body in [
            "<html>",
            "{}",
            "[]",
            "null",
            r#"{"playabilityStatus":{"status":"OK"}}"#,
            r#"{"playabilityStatus":{"status":"OK"},"videoDetails":{"videoId":"abc12345678"}}"#,
            r#"{"playabilityStatus":{"status":"OK"},"videoDetails":{"videoId":"abc12345678"},"streamingData":{"adaptiveFormats":[1,"x",null,{"url":5,"mimeType":7}]}}"#,
        ] {
            assert!(parse_player(body, ID).is_err(), "{body}");
        }
    }

    #[test]
    fn the_request_is_the_visionos_clients() {
        let body: Value = serde_json::from_str(&request_body(ID)).unwrap();
        let c = &body["context"]["client"];
        assert_eq!(c["clientName"], "VISIONOS");
        assert_eq!(c["clientVersion"], VISIONOS.version);
        assert_eq!(c["osName"], "visionOS");
        assert_eq!(body["videoId"], ID);
    }

    #[test]
    fn asking_sends_the_client_headers_and_tells_http_failures_apart() {
        let (url, request) = testserver::once(200, "<html>");
        assert!(matches!(post_as(&VISIONOS, &url, ID), Ok(b) if b == "<html>"));
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        let low = sent.to_lowercase();
        assert!(sent.starts_with("POST /youtubei/v1/search"), "{sent}");
        assert!(low.contains("x-youtube-client-name: 101"), "{sent}");
        assert!(low.contains("x-youtube-client-version: 1.02"), "{sent}");
        assert!(low.contains("user-agent: mozilla/5.0 (macintosh"), "{sent}");
        assert!(low.contains("socs=cai") && sent.contains(ID), "{sent}");

        let (url, _) = testserver::once(429, "{}");
        assert_eq!(post_as(&VISIONOS, &url, ID), Err(SourceError::RateLimited));
        let (url, _) = testserver::once(403, "{}");
        assert!(matches!(
            post_as(&VISIONOS, &url, ID),
            Err(SourceError::Failed(_))
        ));
        let gone = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/", l.local_addr().unwrap())
        };
        assert_eq!(post_as(&VISIONOS, &gone, ID), Err(SourceError::Offline));
    }

    #[test]
    fn a_stream_address_is_checked_with_a_one_byte_request_that_carries_the_headers() {
        let stream = |url: String| StreamInfo {
            url,
            headers: vec![("User-Agent".into(), "UA/1".into())],
            ..StreamInfo::default()
        };
        let (url, request) = testserver::once(206, "x");
        assert_eq!(probe(&stream(url)), Probe::Fine);
        let sent = request
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .to_lowercase();
        assert!(sent.starts_with("get "), "{sent}");
        assert!(sent.contains("range: bytes=0-0"), "{sent}");
        assert!(sent.contains("user-agent: ua/1"), "{sent}");

        let (url, _) = testserver::once(403, "");
        assert!(matches!(probe(&stream(url)), Probe::Refused(m) if m.contains("HTTP 403")));
        let (url, _) = testserver::once(429, "");
        assert_eq!(probe(&stream(url)), Probe::Limited);
    }

    #[test]
    fn the_direct_streams_switch_is_on_unless_it_says_off() {
        assert!(direct_streams_allowed(None));
        assert!(direct_streams_allowed(Some("")));
        assert!(direct_streams_allowed(Some("1")));
        assert!(direct_streams_allowed(Some("maybe")));
        for off in ["0", "off", "FALSE", " no "] {
            assert!(!direct_streams_allowed(Some(off)), "{off}");
        }
    }

    fn client(key: &str) -> &'static Client {
        CLIENTS.iter().find(|c| c.key == key).unwrap()
    }

    #[test]
    fn the_table_has_every_client_once_with_what_a_request_needs() {
        assert_eq!(CLIENTS.len(), 18);
        let mut keys: Vec<&str> = CLIENTS.iter().map(|c| c.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), CLIENTS.len(), "a key is used twice");
        for c in CLIENTS {
            assert!(
                !c.name.is_empty() && !c.version.is_empty() && !c.id.is_empty(),
                "{}",
                c.key
            );
            assert!(c.user_agent.len() > 10, "{}", c.key);
        }
        // The first client of the ladder is the one that was used before the ladder existed.
        assert_eq!(CLIENTS[0].key, VISIONOS.key);
        // The ladder is what the probe found to open streams (see dev:docs/engine.md); the rest are for the probe only.
        let ladder: Vec<&str> = CLIENTS.iter().filter(|c| c.ladder).map(|c| c.key).collect();
        assert_eq!(
            ladder,
            [
                "VISIONOS",
                "VISIONOS_0_1",
                "ANDROID_VR_1_61_48",
                "ANDROID_VR_1_37",
                "ANDROID_VR_1_43_32",
            ]
        );
    }

    #[test]
    fn a_request_names_its_client_and_leaves_out_what_it_does_not_have() {
        let body: Value = serde_json::from_str(&request_body_as(client("IOS"), ID)).unwrap();
        let c = &body["context"]["client"];
        assert_eq!(c["clientName"], "IOS");
        assert_eq!(c["osName"], "iOS");
        assert!(c.get("androidSdkVersion").is_none());
        let body: Value =
            serde_json::from_str(&request_body_as(client("ANDROID_MUSIC"), ID)).unwrap();
        assert_eq!(body["context"]["client"]["clientName"], "ANDROID_MUSIC");
        let body: Value = serde_json::from_str(&request_body_as(client("WEB"), ID)).unwrap();
        assert!(body["context"]["client"].get("deviceModel").is_none());
        assert_eq!(body["videoId"], ID);
    }

    #[test]
    fn the_music_clients_ask_the_music_host_and_only_for_the_player_endpoint() {
        assert_eq!(endpoint_for(client("IOS_MUSIC"), ENDPOINT), MUSIC_ENDPOINT);
        assert_eq!(endpoint_for(client("IOS"), ENDPOINT), ENDPOINT);
        // A test server (or any other endpoint) is asked as given.
        assert_eq!(
            endpoint_for(client("IOS_MUSIC"), "http://127.0.0.1:1/"),
            "http://127.0.0.1:1/"
        );
    }

    #[test]
    fn another_client_is_asked_with_its_own_headers_and_its_user_agent_goes_to_the_player() {
        let c = client("IOS");
        let (url, request) = testserver::once(200, "{}");
        post_as(c, &url, ID).unwrap();
        let low = request
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .to_lowercase();
        assert!(
            low.contains(&format!("x-youtube-client-name: {}", c.id)),
            "{low}"
        );
        assert!(
            low.contains(&format!("user-agent: {}", c.user_agent.to_lowercase())),
            "{low}"
        );
        let s = parse_player_as(c, &answer(vec![opus(251, 135)]), ID).unwrap();
        assert_eq!(s.headers[0].1, c.user_agent);
    }

    #[test]
    fn the_ladder_follows_the_setting_and_falls_back_to_all_of_it() {
        let all = ladder_from(None);
        assert_eq!(all.len(), CLIENTS.iter().filter(|c| c.ladder).count());
        assert!(all.iter().all(|c| c.ladder));
        assert_eq!(ladder_from(Some("  ")).len(), all.len());
        let keys = |l: Vec<&Client>| l.iter().map(|c| c.key).collect::<Vec<_>>();
        assert_eq!(
            keys(ladder_from(Some("ios, visionos"))),
            ["IOS", "VISIONOS"]
        );
        assert_eq!(keys(ladder_from(Some("nope,IOS"))), ["IOS"]);
        // A client outside the default ladder can be asked for by name.
        assert_eq!(keys(ladder_from(Some("WEB"))), ["WEB"]);
        assert_eq!(ladder_from(Some("nope,also-nope")).len(), all.len());
    }

    #[test]
    fn the_plan_puts_the_last_good_client_first_skips_resting_ones_and_keeps_every_other() {
        let ladder = ladder_from(None);
        let now = Instant::now();
        let later = now + Duration::from_secs(60);
        let keys = |p: Vec<&Client>| p.iter().map(|c| c.key).collect::<Vec<_>>();
        let fresh = keys(plan(&ladder, None, &[], now));
        assert_eq!(
            fresh.len(),
            ladder.len(),
            "every client that is not resting"
        );
        assert_eq!(fresh[0], ladder[0].key);
        let good = ladder[4].key;
        let p = keys(plan(&ladder, Some(good), &[], now));
        assert_eq!(p[0], good);
        assert_eq!(p.len(), ladder.len());
        assert!(!p[1..].contains(&good));
        let resting = [(ladder[0].key, later), (ladder[1].key, later)];
        assert_eq!(keys(plan(&ladder, None, &resting, now))[0], ladder[2].key);
        // A rest that is over no longer counts.
        let over = [(
            ladder[0].key,
            now.checked_sub(Duration::from_secs(1)).unwrap(),
        )];
        assert_eq!(keys(plan(&ladder, None, &over, now))[0], ladder[0].key);
        // A resting last-good client is not tried first either.
        let p = keys(plan(
            &ladder,
            Some(ladder[0].key),
            &[(ladder[0].key, later)],
            now,
        ));
        assert_eq!(p[0], ladder[1].key);
    }

    #[test]
    fn a_refused_client_rests_and_loses_its_place_and_a_served_one_gets_it() {
        let mut m = Memory::default();
        let until = Instant::now() + COOLDOWN;
        m.served("IOS");
        assert_eq!(m.last_good, Some("IOS"));
        m.refused("IOS", until);
        assert_eq!(m.last_good, None);
        m.refused("IOS", until);
        assert_eq!(m.cooling.len(), 1, "one entry per client");
        m.served("ANDROID");
        m.refused("IOS", until);
        assert_eq!(m.last_good, Some("ANDROID"));
    }

    fn with_approx(ms: &str) -> Value {
        audio(
            251,
            "audio/webm; codecs=\"opus\"",
            135,
            &json!({ "approxDurationMs": ms }),
        )
    }

    #[test]
    fn a_short_clip_of_a_long_song_is_a_preview_and_is_not_played() {
        // 213 s song: 30 s and 90 s clips are previews, the whole song and a slightly short one are not.
        for clip in ["30000", "89999", "90000"] {
            assert!(is_preview(&with_approx(clip), Some(213_000)), "{clip}");
            assert!(
                parse_player(&answer(vec![with_approx(clip)]), ID).is_err(),
                "{clip}"
            );
        }
        for whole in ["213000", "205000", "191701"] {
            assert!(!is_preview(&with_approx(whole), Some(213_000)), "{whole}");
            assert!(
                parse_player(&answer(vec![with_approx(whole)]), ID).is_ok(),
                "{whole}"
            );
        }
        // Without a length on either side nothing is judged; a song under 90 s is never a preview.
        assert!(!is_preview(&with_approx("30000"), None));
        assert!(!is_preview(&opus(251, 135), Some(213_000)));
        assert!(!is_preview(&with_approx("30000"), Some(60_000)));
        // Another format of the same answer that is whole is still played.
        let s = parse_player(&answer(vec![with_approx("30000"), aac(140, 129)]), ID).unwrap();
        assert!(s.url.contains("itag=140"), "{}", s.url);
    }

    #[test]
    fn the_loudness_the_answer_reports_is_kept_when_it_is_believable() {
        let with = |db: Value| {
            let mut a: Value = serde_json::from_str(&answer(vec![opus(251, 135)])).unwrap();
            a["playerConfig"] = json!({ "audioConfig": { "loudnessDb": db } });
            a.to_string()
        };
        let db = |body: String| parse_player(&body, ID).unwrap().meta.loudness_db;
        assert_eq!(db(with(json!(-6.9))), Some(-6.9));
        assert_eq!(db(with(json!(1.5))), Some(1.5));
        assert_eq!(db(with(json!(900.0))), None);
        assert_eq!(db(with(json!("loud"))), None);
        assert_eq!(db(answer(vec![opus(251, 135)])), None);
    }

    #[test]
    fn the_diagnosis_counts_formats_and_says_why_a_client_failed() {
        let c = client("IOS");
        let mut ciphered = opus(251, 135);
        ciphered.as_object_mut().unwrap().remove("url");
        ciphered["signatureCipher"] = json!("s=x&url=https%3A%2F%2Fy");
        let d = analyse(c, &answer(vec![ciphered.clone(), aac(140, 129)]), ID);
        assert_eq!((d.audio_plain, d.audio_ciphered), (1, 1));
        assert_eq!(d.pick.as_deref(), Some("m4a/mp4a 129 kbps"));
        assert_eq!(d.length_secs, Some(213.0));
        assert_eq!(d.playability.as_deref(), Some("OK"));
        // Nothing was tried yet: not a pass.
        assert_eq!(d.verdict(), Verdict::Fail);

        assert_eq!(
            analyse(c, &answer(vec![ciphered]), ID).why(),
            "formats need the cipher"
        );

        let d = analyse(c, &answer(vec![with_approx("30000")]), ID);
        assert!(d.preview && d.pick.is_none());
        assert_eq!(d.approx_ms, Some(30_000));
        assert_eq!(d.why(), "only the short preview");

        let body =
            json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in" } })
                .to_string();
        assert_eq!(analyse(c, &body, ID).why(), "LOGIN_REQUIRED: Sign in");
        assert!(analyse(c, "<html>", ID).playability.is_some());
        assert_eq!(
            analyse(c, &answer(vec![opus(251, 135)]), "zzz12345678").pick,
            None
        );
    }

    #[test]
    fn the_verdict_needs_both_ends_of_the_stream() {
        let refused = "the media host refused the stream address (HTTP 403)";
        let with = |a: &str, b: &str| Diagnosis {
            first_byte: Some(a.into()),
            mid_stream: Some(b.into()),
            pick: Some("webm/opus 135 kbps".into()),
            answer: "HTTP 200".into(),
            ..Diagnosis::default()
        };
        assert_eq!(with("ok", "ok").verdict(), Verdict::Pass);
        assert_eq!(with("ok", refused).verdict(), Verdict::Partial);
        assert_eq!(with("ok", refused).why(), refused);
        assert_eq!(with("offline", "ok").verdict(), Verdict::Fail);
        assert_eq!(Diagnosis::default().verdict(), Verdict::Fail);
        let no_answer = Diagnosis {
            answer: "offline".into(),
            ..Diagnosis::default()
        };
        assert_eq!(no_answer.why(), "offline");
    }

    const SW_JS: &str = ")]}'\n[[null,null,[\"en\",\"US\",\"CgtYWJjZGVmZ2hpag%3D%3D\",\"x\"]]]";

    #[test]
    fn the_visitor_id_is_found_in_the_service_worker_data() {
        assert_eq!(
            parse_visitor(SW_JS).as_deref(),
            Some("CgtYWJjZGVmZ2hpag%3D%3D")
        );
        assert_eq!(
            parse_visitor(&SW_JS.replace("Cgt", "Cgs")).as_deref(),
            Some("CgsYWJjZGVmZ2hpag%3D%3D")
        );
        for bad in [
            "",
            "[[null,null,[\"CgtYWJjZGVmZ2hpag\"]]]",
            ")]}'\n[[null,null,[\"nothing\"]]]",
            ")]}'\n[[null,null,[\"Cgt bad id with spaces\"]]]",
            ")]}'\n[[null,null,[\"Cgt\"]]]",
            ")]}'\n{}",
            ")]}'\nnot json",
        ] {
            assert_eq!(parse_visitor(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_visitor_id_is_found_wherever_the_data_keeps_it() {
        let moved = ")]}'\n\n[[\"yt.sw.adr\",\"::1\",\"agent\",{\"k\":[\"x\",\"CgtYWJjZGVmZ2hpag%3D%3D\"]}]]";
        assert_eq!(
            parse_visitor(moved).as_deref(),
            Some("CgtYWJjZGVmZ2hpag%3D%3D")
        );
    }

    #[test]
    fn an_answer_names_a_visitor_id_that_can_be_kept() {
        let a = r#"{"responseContext":{"visitorData":"CgtYWJjZGVmZ2hpag%3D%3D","x":1}}"#;
        assert_eq!(
            visitor_in_answer(a).as_deref(),
            Some("CgtYWJjZGVmZ2hpag%3D%3D")
        );
        assert_eq!(visitor_in_answer(r#"{"visitorData":"nope"}"#), None);
        assert_eq!(visitor_in_answer("{}"), None);
        assert_eq!(visitor_in_answer(r#"{"visitorData":"Cgt"#), None);
    }

    #[test]
    fn the_visitor_id_is_fetched_from_the_page_that_hands_it_out() {
        let (url, request) = testserver::once(200, SW_JS);
        assert_eq!(
            fetch_visitor(&url).as_deref(),
            Ok("CgtYWJjZGVmZ2hpag%3D%3D")
        );
        let low = request
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .to_lowercase();
        assert!(low.contains("socs=cai"), "{low}");
        let (url, _) = testserver::once(200, "<html>");
        assert!(matches!(fetch_visitor(&url), Err(SourceError::Parse(_))));
        let (url, _) = testserver::once(500, "");
        assert!(matches!(fetch_visitor(&url), Err(SourceError::Failed(_))));
    }

    #[test]
    fn a_visitor_is_named_in_the_request_only_when_there_is_one() {
        let with: Value =
            serde_json::from_str(&request_body_with(client("IOS"), ID, Some("CgtABC"))).unwrap();
        assert_eq!(with["context"]["client"]["visitorData"], "CgtABC");
        let without: Value = serde_json::from_str(&request_body_as(client("IOS"), ID)).unwrap();
        assert!(without["context"]["client"].get("visitorData").is_none());
    }

    #[test]
    fn a_test_server_is_asked_without_a_visitor() {
        let (url, request) = testserver::once(200, "{}");
        post_as(&VISIONOS, &url, ID).unwrap();
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!sent.to_lowercase().contains("x-goog-visitor-id"), "{sent}");
        assert!(!sent.contains("visitorData"), "{sent}");
    }

    #[test]
    fn the_loudness_comes_from_the_client_that_states_it() {
        let (url, request) = testserver::once(
            200,
            r#"{"playerConfig":{"audioConfig":{"loudnessDb":3.9}}}"#,
        );
        assert_eq!(loudness_from(&url, ID), Some(3.9));
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sent.contains("\"clientName\":\"ANDROID\""), "{sent}");
        for (code, body) in [(200, "{}"), (200, "not json"), (500, "{}"), (429, "{}")] {
            let (url, _) = testserver::once(code, body);
            assert_eq!(loudness_from(&url, ID), None, "{code} {body}");
        }
    }

    #[test]
    fn loopback_player_counts_for_replays_prefetch_and_offline() {
        use crate::resolution::Resolutions;
        // Replay the previous two-POST path and the shared path on identical local answers.
        // No media probes here. Range GETs are counted separately in connection_reuse.
        for (songs, passes, enabled, warm, before, after) in [
            (1, 1, false, false, 2, 1),
            (2, 1, false, false, 4, 2),
            (1, 2, true, false, 4, 2),
            (50, 1, false, false, 100, 50),
            (50, 1, true, false, 100, 100),
            (50, 1, true, true, 100, 50),
        ] {
            let response = r#"{"playerConfig":{"audioConfig":{"loudnessDb":3.9}}}"#;
            let (url, calls) = testserver::many(&vec![(200, response); before + after]);
            let pool = Resolutions::default();
            let gate = Gate::new(GateConfig::DEFAULT);
            for _ in 0..passes {
                for i in 0..songs {
                    let id = format!("{i:011}");
                    post_as(&VISIONOS, &url, &id).unwrap();
                    assert_eq!(loudness_from(&url, &id), Some(3.9));
                }
            }
            assert_eq!(calls.try_iter().count(), before);
            crate::gate::background(|| {
                for _ in 0..passes {
                    for i in 0..songs {
                        let id = format!("{i:011}");
                        if warm {
                            pool.level(&id, Some(3.9), || unreachable!());
                        }
                        pool.resolve(&id, || {
                            gate.player("resolve", 1, || {
                                post_checked(&VISIONOS, &url, &id, Some(&gate))
                            })?;
                            let db = pool.level(&id, None, || {
                                if enabled {
                                    extra_level(&url, &id, &gate)
                                } else {
                                    None
                                }
                            });
                            assert_eq!(db.is_some(), enabled);
                            Ok(StreamInfo::default())
                        })
                        .unwrap();
                    }
                }
            });
            assert_eq!(calls.try_iter().count(), after);
            assert!(
                gate.status()
                    .contains(&format!("{after} player requests · 0 refused"))
            );
        }
    }

    #[test]
    fn visitor_and_content_proofs_stay_separate() {
        let data = player_token(request_body(ID), Some("video-only")).unwrap();
        let request: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(
            request["serviceIntegrityDimensions"]["poToken"],
            "video-only"
        );
        assert_eq!(
            crate::player_js::replace("https://a.googlevideo.com/v?k=x", "pot", "abc="),
            "https://a.googlevideo.com/v?k=x&pot=abc%3D"
        );
        assert_eq!(proofs(&VISIONOS, ENDPOINT, ID).unwrap(), (None, None));
        assert!(proofs(client("ANDROID"), "http://127.0.0.1/", ID).is_err());
    }

    #[test]
    fn unsupported_script_continues_to_the_next_permitted_client() {
        let (url, calls) = testserver::many(&[(200, "{}"), (429, "{}")]);
        let gate = Gate::new(GateConfig::DEFAULT);
        assert_eq!(
            fetch_stream_from(&gate, &[client("TVHTML5"), client("VISIONOS")], &url, ID),
            Err(SourceError::RateLimited)
        );
        assert_eq!(calls.try_iter().count(), 2);
    }

    #[test]
    fn fallback_requirements_and_reprobe() {
        assert!(client("TVHTML5").eligible(false));
        assert!(!client("WEB").eligible(false));
        assert!(!client("WEB_CREATOR").eligible(true));
        let mut m = Memory::default();
        let now = Instant::now();
        m.refused("TVHTML5", now + COOLDOWN);
        assert_eq!(m.cooling[0].1, now + Duration::from_mins(2));
        m.refused("TVHTML5", now + COOLDOWN);
        assert_eq!(m.cooling[0].1, now + Duration::from_mins(4));
        m.refused("TVHTML5", now + COOLDOWN + Duration::from_hours(3));
        assert_eq!(
            m.cooling[0].1,
            now + Duration::from_hours(3) + Duration::from_mins(2)
        );
    }

    #[test]
    fn a_429_ends_the_ladder_and_stops_the_next_request() {
        let (url, calls) = testserver::once(429, "{}");
        let gate = Gate::new(GateConfig::DEFAULT);
        for _ in 0..2 {
            assert_eq!(
                fetch_counted(&url, ID, &gate),
                Err(SourceError::RateLimited)
            );
        }
        assert_eq!(calls.try_iter().count(), 1);
        assert!(gate.status().contains("1 player requests · 1 refused"));
    }

    /// The clients of the default ladder that need no proof of origin: what a test server is asked by.
    fn plain_ladder() -> Vec<&'static Client> {
        ladder_from(None)
            .into_iter()
            .filter(|c| c.token == TokenContext::None)
            .collect()
    }

    #[test]
    fn every_eligible_client_is_asked_before_the_ladder_gives_up() {
        let clients = plain_ladder();
        assert!(clients.len() > 3, "the ladder is longer than the old cap");
        let answers = vec![(500, "{}"); clients.len()];
        let (url, calls) = testserver::many(&answers);
        let gate = Gate::new(GateConfig::NONE);
        assert!(fetch_stream_from(&gate, &clients, &url, ID).is_err());
        assert_eq!(calls.try_iter().count(), clients.len());
    }

    #[test]
    fn a_bot_check_moves_on_to_the_next_client() {
        let bot = r#"{"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Sign in to confirm you’re not a bot"}}"#;
        let (url, calls) = testserver::many(&[(200, bot), (500, "{}")]);
        let gate = Gate::new(GateConfig::NONE);
        let clients = [client("VISIONOS"), client("VISIONOS_0_1")];
        assert!(fetch_stream_from(&gate, &clients, &url, ID).is_err());
        assert_eq!(calls.try_iter().count(), 2, "the second client was asked");
    }

    fn stream(url: &str) -> StreamInfo {
        StreamInfo {
            url: url.into(),
            ..StreamInfo::default()
        }
    }

    #[test]
    fn an_unreachable_host_skips_only_the_clients_that_ask_it() {
        let music: Vec<_> = CLIENTS.iter().filter(|c| c.music_host).take(2).collect();
        let www = CLIENTS
            .iter()
            .find(|c| !c.music_host && c.token == TokenContext::None)
            .unwrap();
        assert_eq!(music.len(), 2);
        let tries = [music[0], music[1], www];
        let memory = Mutex::new(Memory::default());
        let mut asked = Vec::new();
        let found = run_ladder(ENDPOINT, &tries, &memory, |_, c| {
            asked.push(c.key);
            if c.music_host {
                Err(SourceError::Offline)
            } else {
                Ok((stream("https://w.googlevideo.com/a"), Probe::Fine))
            }
        });
        assert_eq!(found.unwrap().url, "https://w.googlevideo.com/a");
        assert_eq!(
            asked,
            [music[0].key, www.key],
            "the second music client was skipped"
        );
    }

    #[test]
    fn a_media_429_on_the_check_moves_on_without_resting_the_client_and_its_stream_is_kept() {
        let tries = [client("VISIONOS"), client("VISIONOS_0_1")];
        let memory = Mutex::new(Memory::default());
        let found = run_ladder("http://127.0.0.1:9/", &tries, &memory, |_, c| {
            if c.key == "VISIONOS" {
                Ok((stream("https://a.googlevideo.com/held"), Probe::Limited))
            } else {
                Err(SourceError::Failed("no stream".into()))
            }
        });
        assert_eq!(found.unwrap().url, "https://a.googlevideo.com/held");
        let m = memory.lock().unwrap();
        let resting: Vec<_> = m.cooling.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            resting,
            ["VISIONOS_0_1"],
            "a busy media host is not the client's fault"
        );
    }

    #[test]
    fn a_media_host_that_does_not_answer_the_check_moves_on_to_the_next_client() {
        let tries = [client("VISIONOS"), client("VISIONOS_0_1")];
        let memory = Mutex::new(Memory::default());
        let mut asked = 0;
        let found = run_ladder("http://127.0.0.1:9/", &tries, &memory, |_, c| {
            asked += 1;
            let probe = if c.key == "VISIONOS" {
                Probe::Unreachable
            } else {
                Probe::Fine
            };
            Ok((stream(c.key), probe))
        });
        assert_eq!(found.unwrap().url, "VISIONOS_0_1");
        assert_eq!(asked, 2);
    }

    #[test]
    fn a_video_no_client_can_play_stops_the_ladder_at_once() {
        let tries = [client("VISIONOS"), client("VISIONOS_0_1")];
        let memory = Mutex::new(Memory::default());
        let mut asked = 0;
        let found = run_ladder("http://127.0.0.1:9/", &tries, &memory, |_, _| {
            asked += 1;
            Err(SourceError::Unavailable(
                "The uploader has not made this video available in your country".into(),
            ))
        });
        assert!(matches!(found, Err(SourceError::Unavailable(_))));
        assert_eq!(asked, 1);
        // Whereas a video that needs a sign-in may still play for another client (or yt-dlp with cookies).
        assert!(!unplayable_anywhere(&SourceError::Unavailable(
            "Sign in to confirm your age".into()
        )));
    }

    #[test]
    fn the_last_resort_is_the_resting_client_refused_longest_ago_before_this_song() {
        let now = Instant::now();
        let ago = |mins| now.checked_sub(Duration::from_mins(mins)).unwrap();
        let mut m = Memory::default();
        for (key, refused) in [
            ("VISIONOS", ago(5)),
            ("VISIONOS_0_1", ago(10)),
            ("ANDROID_VR_1_61_48", now),
        ] {
            m.strikes.insert(key, (1, refused));
            m.cooling.push((key, now + Duration::from_mins(1)));
        }
        let ladder = [
            client("VISIONOS"),
            client("VISIONOS_0_1"),
            client("ANDROID_VR_1_61_48"),
        ];
        assert_eq!(
            oldest_resting(&m, &ladder, ago(1), now).unwrap().key,
            "VISIONOS_0_1"
        );
        // A client refused while this song was being looked for is not asked again so soon.
        assert!(oldest_resting(&m, &ladder[2..], ago(1), now).is_none());
        // Nobody resting: there is no last resort to try.
        assert!(oldest_resting(&Memory::default(), &ladder, now, now).is_none());
    }

    #[test]
    fn the_bot_check_is_told_from_other_refusals() {
        let bot = |r: &str| is_bot_check(&SourceError::Unavailable(r.into()));
        assert!(bot("Sign in to confirm you\u{2019}re not a bot"));
        assert!(bot("SIGN IN TO CONFIRM YOU'RE NOT A BOT"));
        assert!(!bot("Please sign in"));
        assert!(!bot("This video is not available"));
        assert!(!is_bot_check(&SourceError::Failed("not a bot".into())));
        assert!(!is_bot_check(&SourceError::RateLimited));
    }

    #[test]
    fn an_error_answer_gives_its_message_and_a_streaming_shape_is_described() {
        assert_eq!(
            error_message(r#"{"error":{"code":400,"message":"Precondition check failed.","status":"FAILED_PRECONDITION"}}"#)
                .as_deref(),
            Some("Precondition check failed.")
        );
        assert_eq!(error_message("<html>"), None);
        assert_eq!(error_message("{}"), None);
        assert_eq!(streaming_shape(None), "none");
        let sabr =
            json!({ "adaptiveFormats": [{}, {}], "formats": [{}], "serverAbrStreamingUrl": "x" });
        assert_eq!(streaming_shape(Some(&sabr)), "adaptive 2, muxed 1, SABR");
        assert_eq!(
            streaming_shape(Some(&json!({ "hlsManifestUrl": "x" }))),
            "adaptive 0, muxed 0, HLS"
        );
    }

    #[test]
    fn the_diagnosis_says_what_the_streaming_data_holds() {
        let d = analyse(client("ANDROID"), &answer(vec![opus(251, 135)]), ID);
        assert_eq!(d.streaming.as_deref(), Some("adaptive 1, muxed 0"));
    }
}
