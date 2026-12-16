//! yt-dlp sidecar: search, resolve and related, all through one process wrapper that has a timeout
//! and turns failures into errors the UI can explain.

use crate::gate::{Gate, GateConfig};
use crate::innertube;
use crate::jsruntime::JsRuntime;
use crate::pagecache::PageCache;
use crate::suggest::{Suggester, encode};
use crate::ytmusic;
use crate::{
    ArtistInfo, Charts, ExploreShelf, GenreInfo, MusicSource, SearchFilter, SearchItem,
    SourceError, StreamInfo, StreamMeta, TrackInfo, UNKNOWN_ARTIST, classify_stderr, program_name,
    scrub,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What the built-in decoder (libav, a minimal in-process build: there is no ffmpeg process) plays.
///
/// First choice is Opus in `WebM`, `YouTube`'s best quality per bitrate (itag 251, ~130-160 kbps). The
/// fallback is AAC-LC in M4A (itag 140, ~128 kbps; 141, ~256 kbps, with Premium cookies), for videos
/// that offer no Opus. The last alternative is anything else the build can decode, in a container it can read
/// (Opus, Vorbis, FLAC, MP3 or ALAC in `WebM`, Ogg, Matroska, FLAC, MP3 or M4A), so a video whose only streams are
/// those is not skipped. Each filter excludes something that would fail to play or to seek:
///
/// * `acodec=opus` + `ext=webm`: the Opus stream `YouTube` serves. `acodec^=mp4a.40.2` is AAC-LC only:
///   HE-AAC (`mp4a.40.5`, itag 139) is not in the build's allowlist.
/// * the last alternative's `~=` filters are regular expressions over yt-dlp's `acodec` and `ext`; they list only
///   what dev:docs/engine.md says libav is built to decode. Nothing outside that list may be added.
/// * `audio_channels<=?2`: no 5.1 (itags 256/258, 338). The `?` keeps formats that do not report a
///   channel count. It must sit right after the operator: yt-dlp rejects `<=2?` with "Invalid filter
///   specification" and then plays nothing at all.
/// * `protocol=https`: one plain file the range reader can fetch, not an HLS playlist or DASH
///   manifest (`http_dash_segments`).
///
/// If none matches, yt-dlp reports "Requested format is not available", which becomes a clear
/// "no audio stream this player can decode" error instead of falling back to a codec we cannot play.
pub const FORMAT_SELECTOR: &str = "bestaudio[ext=webm][acodec=opus][protocol=https][audio_channels<=?2]/bestaudio[ext=m4a][acodec^=mp4a.40.2][protocol=https][audio_channels<=?2]/bestaudio[acodec~='^(opus|vorbis|flac|mp3|alac)$'][ext~='^(webm|ogg|opus|mka|flac|mp3|m4a)$'][protocol=https][audio_channels<=?2]";
const RESULTS: usize = 20;
/// How long a search answer is reused for the same query and filter (no request at all in that time).
const SEARCH_CACHE_TTL: Duration = Duration::from_mins(10);
const SEARCH_CACHE_MAX: usize = 32;
/// An artist's page or the charts are used as they are for this long after they were fetched...
const PAGE_FRESH: Duration = Duration::from_mins(30);
/// ...and shown from memory for this long when fetching them again finds `YouTube` unreachable or limiting requests.
const PAGE_KEEP: Duration = Duration::from_hours(24);
/// Artist pages kept in memory (a page is about 50 KB of text and a few KB once read).
const ARTIST_PAGES_MAX: usize = 64;
/// The charts of this many countries are kept.
const CHART_PAGES_MAX: usize = 8;
/// After the dedicated songs page answers with bare titles, songs searches skip it for this long.
const SONGS_PAGE_SKIP: Duration = Duration::from_mins(30);

/// Browser names (the part of `PYXEE_COOKIES_FROM_BROWSER` before `+` or `:`) that may be logged.
const KNOWN_BROWSERS: [&str; 9] = [
    "brave", "chrome", "chromium", "edge", "firefox", "opera", "safari", "vivaldi", "whale",
];

/// Optional login cookies for yt-dlp. `YouTube` is far less likely to answer "sign in to confirm
/// you're not a bot" / HTTP 429 to a logged-in session. Set one of (the file wins if both are set):
///
/// * `PYXEE_COOKIES`: path to a Netscape-format `cookies.txt` (yt-dlp may rewrite it to refresh the session).
/// * `PYXEE_COOKIES_FROM_BROWSER`: yt-dlp's `BROWSER[+KEYRING][:PROFILE][::CONTAINER]`, e.g. `firefox`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Cookies {
    #[default]
    None,
    File(PathBuf),
    Browser(String),
}

impl Cookies {
    #[must_use]
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Reads the settings through `get` (the environment in the app, a map in tests). Logs which
    /// kind is used, never the path or the browser profile.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let var = |k: &str| {
            get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let browser = var("PYXEE_COOKIES_FROM_BROWSER");
        if let Some(file) = var("PYXEE_COOKIES").map(PathBuf::from) {
            if file.is_file() {
                if browser.is_some() {
                    log::info!(
                        "PYXEE_COOKIES and PYXEE_COOKIES_FROM_BROWSER are both set; using the file"
                    );
                }
                log::info!("yt-dlp: using the cookie file from PYXEE_COOKIES");
                scrub::register(&file.display().to_string());
                return Self::File(file);
            }
            // yt-dlp would create an empty file there and carry on without cookies, silently.
            log::warn!("PYXEE_COOKIES does not point to an existing file; ignoring it");
        }
        if let Some(spec) = browser {
            let name = spec.split(['+', ':']).next().unwrap_or_default();
            let shown = if KNOWN_BROWSERS.contains(&name.to_ascii_lowercase().as_str()) {
                name
            } else {
                "an unrecognised browser name"
            };
            log::info!("yt-dlp: reading cookies from {shown} (PYXEE_COOKIES_FROM_BROWSER)");
            // A bare browser name holds nothing private (and is logged above), a profile does.
            if spec != name {
                scrub::register(&spec);
            }
            return Self::Browser(spec);
        }
        Self::None
    }

    fn args(&self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::File(p) => vec!["--cookies".into(), p.display().to_string()],
            Self::Browser(b) => vec!["--cookies-from-browser".into(), b.clone()],
        }
    }
}

/// The environment variable that chooses yt-dlp's `YouTube` player client(s).
pub const PLAYER_CLIENT_VAR: &str = "PYXEE_YTDLP_PLAYER_CLIENT";

/// What is passed when `PYXEE_YTDLP_PLAYER_CLIENT` is not set: yt-dlp's own client list without `tv_samsung`. As of
/// yt-dlp 2026.10.21 that client is the first default, and googlevideo answers its stream URLs with HTTP 403 (even to
/// curl), so no song starts. Excluding it leaves the others (`visionos`, which plays; `web`, which needs a PO token).
pub const DEFAULT_PLAYER_CLIENT: &str = "-tv_samsung";

/// `--extractor-args youtube:player_client=...` for yt-dlp. `PYXEE_YTDLP_PLAYER_CLIENT` set: that value (for example
/// `visionos` or `web_safari,mweb`; `default` and `-name` work as in yt-dlp). `none`: nothing is passed and yt-dlp
/// chooses. Unset or empty: `DEFAULT_PLAYER_CLIENT`. A value with anything but letters, digits and `_ , - .` is
/// ignored in favour of the default, since it ends up inside one command-line argument.
fn player_client_args(get: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = get(PLAYER_CLIENT_VAR)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let value = match set {
        None => DEFAULT_PLAYER_CLIENT.to_string(),
        Some(v) if v.eq_ignore_ascii_case("none") => return Vec::new(),
        Some(v)
            if v.len() > 100
                || !v.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b',' | b'-' | b'.')
                }) =>
        {
            log::warn!("{PLAYER_CLIENT_VAR} has unusable characters; using the default instead");
            DEFAULT_PLAYER_CLIENT.to_string()
        }
        Some(v) => {
            log::info!("yt-dlp: player client set to {v} ({PLAYER_CLIENT_VAR})");
            v
        }
    };
    vec![
        "--extractor-args".into(),
        format!("youtube:player_client={value}"),
    ]
}

/// Where yt-dlp keeps what it remembers between runs (the signature code it works out for a player, the downloaded
/// JavaScript helper). Left alone it uses `~/.cache/yt-dlp`, which on Windows is `%USERPROFILE%\.cache\yt-dlp`: a
/// folder in the user's profile that Pyxee never asked for and that stays behind when it is uninstalled.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum CacheDir {
    /// Nothing is passed; yt-dlp picks its own folder (only for the developer tools).
    #[default]
    Unset,
    /// `--cache-dir`: this folder, which yt-dlp creates when it needs it.
    Dir(PathBuf),
    /// `--no-cache-dir`: there is no folder to offer, so nothing is kept (every run works things out again).
    Off,
}

impl CacheDir {
    fn args(&self) -> Vec<String> {
        match self {
            Self::Unset => Vec::new(),
            Self::Dir(dir) => vec!["--cache-dir".to_string(), dir.display().to_string()],
            Self::Off => vec!["--no-cache-dir".to_string()],
        }
    }
}

/// A page just fetched is kept; when fetching it failed because `YouTube` could not be reached or limited requests, the
/// copy kept earlier (up to `PAGE_KEEP` old) is used instead, and the failure only logged.
fn remembered<V: Clone>(
    cache: &PageCache<V>,
    key: &str,
    what: &str,
    fetched: Result<V, SourceError>,
) -> Result<V, SourceError> {
    match fetched {
        Ok(page) => {
            cache.store(key, page.clone());
            Ok(page)
        }
        Err(e @ (SourceError::Offline | SourceError::RateLimited | SourceError::Forbidden)) => {
            cache.stale(key).map_or(Err(e.clone()), |page| {
                log::info!("{what}: {e}; showing the copy kept earlier");
                Ok(page)
            })
        }
        Err(e) => Err(e),
    }
}

/// Search cache key: (lower-cased query, filter).
type SearchCacheKey = (String, String);
/// Search cache value: (time stored, results).
type SearchCacheEntry = (Instant, Vec<SearchItem>);

/// Whether Pyxee may run a yt-dlp at all, shared between the UI side (which sets it) and the source (which reads it
/// before every run). Off, a yt-dlp that is found (next to the app, in the data folder, on `PATH`) is never started.
#[derive(Clone)]
pub struct ToolSwitch {
    on: Arc<AtomicBool>,
}

impl Default for ToolSwitch {
    /// On: the source on its own uses the yt-dlp it is given. The app starts with its switch off.
    fn default() -> Self {
        Self::new(true)
    }
}

impl ToolSwitch {
    #[must_use]
    pub fn new(on: bool) -> Self {
        Self {
            on: Arc::new(AtomicBool::new(on)),
        }
    }

    pub fn set(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }
}

pub struct YtDlpSource {
    path: PathBuf,
    /// Off: no yt-dlp is ever started, whatever is installed (see [`ToolSwitch`]).
    switch: ToolSwitch,
    /// A copy kept up to date by the in-app updater. Used whenever the file exists, so an update applies to the
    /// next search without restarting the app.
    preferred: Option<PathBuf>,
    timeout: Duration,
    gate: Gate,
    resolutions: crate::resolution::Resolutions,
    leveling: AtomicBool,
    /// Search-box suggestions: cached, and paused after a rate limit (they are not yt-dlp runs, so not the gate's).
    suggester: Suggester,
    /// Off: the search box never asks for suggestions (nothing typed leaves the app until a search is run).
    suggestions: bool,
    cookies: Cookies,
    /// Where yt-dlp keeps its own cache (see [`CacheDir`]).
    cache_dir: CacheDir,
    /// What `--js-runtimes` gets (nothing by default; the app sets it from `PATH` and `PYXEE_JS_RUNTIME`).
    js_runtime: JsRuntime,
    /// Recent search answers, keyed by lower-cased query and filter.
    search_cache: Mutex<HashMap<SearchCacheKey, SearchCacheEntry>>,
    /// Set while the dedicated songs page is known to answer with bare titles (see `search_fresh`).
    songs_page_bare_until: Mutex<Option<Instant>>,
    /// Where songs searches ask `YouTube` Music for its Songs tab first (`None`: never, only yt-dlp).
    music_endpoint: Option<String>,
    /// Where Explore asks `YouTube` Music for its Explore page (`None`: Explore is unsupported).
    browse_endpoint: Option<String>,
    /// Where the songs that follow a song are asked for first, with no yt-dlp run (`None`: yt-dlp alone).
    next_endpoint: Option<String>,
    /// Where stream addresses are asked for first, with no yt-dlp run (`None`: yt-dlp alone resolves every song).
    player_endpoint: Option<String>,
    /// Artist pages, by channel id (see [`PageCache`]).
    artists: PageCache<ArtistInfo>,
    /// The charts, by country code (`""`: the website's pick).
    charts: PageCache<Charts>,
}

impl YtDlpSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            switch: ToolSwitch::default(),
            preferred: None,
            timeout: Duration::from_secs(40),
            gate: Gate::new(GateConfig::DEFAULT),
            resolutions: crate::resolution::Resolutions::default(),
            leveling: AtomicBool::new(true),
            suggester: Suggester::new(),
            suggestions: true,
            cookies: Cookies::None,
            cache_dir: CacheDir::Unset,
            js_runtime: JsRuntime::Off,
            search_cache: Mutex::new(HashMap::new()),
            songs_page_bare_until: Mutex::new(None),
            music_endpoint: Some(ytmusic::ENDPOINT.to_string()),
            browse_endpoint: Some(ytmusic::BROWSE_ENDPOINT.to_string()),
            next_endpoint: Some(ytmusic::NEXT_ENDPOINT.to_string()),
            player_endpoint: Some(innertube::ENDPOINT.to_string()),
            artists: PageCache::new(PAGE_FRESH, PAGE_KEEP, ARTIST_PAGES_MAX),
            charts: PageCache::new(PAGE_FRESH, PAGE_KEEP, CHART_PAGES_MAX),
        }
    }

    /// The search box shows no suggestions, so nothing is asked of anyone while typing.
    pub fn without_suggestions(mut self) -> Self {
        self.suggestions = false;
        self
    }

    /// Songs searches and autoplay go to yt-dlp only, never to `YouTube` Music directly, and there is no Explore page.
    pub fn without_music_search(mut self) -> Self {
        self.music_endpoint = None;
        self.browse_endpoint = None;
        self.next_endpoint = None;
        self
    }

    /// Songs are resolved by yt-dlp alone: `YouTube`'s own `player` endpoint is never asked for a stream address.
    pub fn without_direct_streams(mut self) -> Self {
        self.player_endpoint = None;
        self
    }

    /// Asks `url` instead of `YouTube`'s `player` endpoint for stream addresses (for tests).
    pub fn with_player_endpoint(mut self, url: impl Into<String>) -> Self {
        self.player_endpoint = Some(url.into());
        self
    }

    /// Asks `url` instead of `YouTube` Music for its Explore page (for tests).
    pub fn with_browse_endpoint(mut self, url: impl Into<String>) -> Self {
        self.browse_endpoint = Some(url.into());
        self
    }

    /// Asks `url` instead of `YouTube` Music for the songs that follow a song (for tests).
    pub fn with_next_endpoint(mut self, url: impl Into<String>) -> Self {
        self.next_endpoint = Some(url.into());
        self
    }

    /// Asks `url` instead of `YouTube` Music for the Songs tab (for tests).
    pub fn with_music_endpoint(mut self, url: impl Into<String>) -> Self {
        self.music_endpoint = Some(url.into());
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Replaces the default pacing (see [`GateConfig`]).
    pub fn with_gate(mut self, cfg: GateConfig) -> Self {
        self.gate = Gate::new(cfg);
        self
    }

    /// Lets `switch` decide whether a yt-dlp may be run (the app's Settings > Updates > Use yt-dlp).
    pub fn with_tool_switch(mut self, switch: ToolSwitch) -> Self {
        self.switch = switch;
        self
    }

    /// Prefers `path` over the located program whenever that file exists (see the field's note).
    pub fn with_preferred(mut self, path: impl Into<PathBuf>) -> Self {
        self.preferred = Some(path.into());
        self
    }

    /// The program the next run starts: the updater's copy if there is one, else the located one.
    /// Whether a yt-dlp will be run: the switch is on and there is one (the file, or a bare name found on `PATH`). Pyxee
    /// does not ship one; when there is none, or the switch is off, everything that would have run it is answered
    /// from `YouTube`'s own endpoints, or says it cannot.
    pub fn tool_available(&self) -> bool {
        self.switch.is_on() && self.tool_installed()
    }

    /// Whether there is a yt-dlp to run, switched on or not.
    pub fn tool_installed(&self) -> bool {
        let p = self.current_path();
        if p.components().count() > 1 || p.is_absolute() {
            return p.is_file();
        }
        let Some(paths) = std::env::var_os("PATH") else {
            return false;
        };
        let names: Vec<std::ffi::OsString> = if cfg!(windows) && p.extension().is_none() {
            vec![p.with_extension("exe").into_os_string()]
        } else {
            vec![p.as_os_str().to_owned()]
        };
        std::env::split_paths(&paths).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
    }

    pub fn current_path(&self) -> &Path {
        match &self.preferred {
            Some(p) if p.is_file() => p,
            _ => &self.path,
        }
    }

    pub fn with_cookies(mut self, cookies: Cookies) -> Self {
        self.cookies = cookies;
        self
    }

    /// yt-dlp keeps its cache in `dir` (`--cache-dir`) instead of in the user's profile. `None`: there is no folder to
    /// offer, so yt-dlp keeps no cache at all (`--no-cache-dir`) rather than falling back to the profile.
    pub fn with_cache_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.cache_dir = dir.map_or(CacheDir::Off, CacheDir::Dir);
        self
    }

    /// The JavaScript runtime yt-dlp is told about (see [`JsRuntime`]).
    pub fn with_js_runtime(mut self, js_runtime: JsRuntime) -> Self {
        self.js_runtime = js_runtime;
        self
    }

    fn cached_search(&self, key: &(String, String)) -> Option<Vec<SearchItem>> {
        let mut cache = self
            .search_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let fresh = cache
            .get(key)
            .filter(|(at, _)| at.elapsed() < SEARCH_CACHE_TTL)
            .map(|(_, items)| items.clone());
        if fresh.is_none() {
            cache.remove(key);
        }
        fresh
    }

    fn store_search(&self, key: (String, String), items: &[SearchItem]) {
        if items.is_empty() {
            return;
        }
        let mut cache = self
            .search_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cache.retain(|_, (at, _)| at.elapsed() < SEARCH_CACHE_TTL);
        if cache.len() >= SEARCH_CACHE_MAX {
            let oldest = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                cache.remove(&k);
            }
        }
        cache.insert(key, (Instant::now(), items.to_vec()));
    }

    fn songs_page_is_bare(&self) -> bool {
        self.songs_page_bare_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|until| Instant::now() < until)
    }

    fn note_songs_page_bare(&self) {
        *self
            .songs_page_bare_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + SONGS_PAGE_SKIP);
    }

    /// A search that is not in the cache. Songs are asked of `YouTube` Music itself first: its Songs tab lists real
    /// songs with artist and length. Only when that fails (a rate limit excepted) or comes back empty does the
    /// yt-dlp flow below run: the dedicated songs page answers with bare titles (no artist, no length), and then
    /// the ordinary video search is run as well: two runs. Once that has happened, songs searches go straight to
    /// the video search for a while: one run, so faster and half the requests.
    fn search_fresh(
        &self,
        query: &str,
        filter: SearchFilter,
    ) -> Result<Vec<SearchItem>, SourceError> {
        let mut direct_error = None;
        if let (true, Some(endpoint)) = (
            matches!(
                filter,
                SearchFilter::All
                    | SearchFilter::Songs
                    | SearchFilter::Videos
                    | SearchFilter::Albums
                    | SearchFilter::Artists
                    | SearchFilter::Playlists
            ),
            &self.music_endpoint,
        ) {
            match self.gate.direct("search", || match filter {
                SearchFilter::Songs => ytmusic::fetch_songs(endpoint, query.trim(), RESULTS),
                _ => ytmusic::fetch_search(endpoint, query.trim(), filter, RESULTS),
            }) {
                Ok(items) if !items.is_empty() => {
                    log::info!(
                        "{filter:?} search: {} results from YouTube Music",
                        items.len()
                    );
                    return Ok(items);
                }
                Ok(_) => log::info!("{filter:?} search: YouTube Music listed none"),
                Err(e) => {
                    log::warn!(
                        "{filter:?} search: YouTube Music did not answer ({})",
                        scrub(&e.to_string())
                    );
                    direct_error = Some(e);
                }
            }
        }
        if filter == SearchFilter::Albums {
            // yt-dlp cannot search albums: what YouTube Music said is the answer.
            return match (&self.music_endpoint, direct_error) {
                (None, _) => Err(SourceError::Unsupported("Album search".into())),
                (Some(_), Some(e)) => Err(e),
                (Some(_), None) => Ok(Vec::new()),
            };
        }
        if !self.tool_available() {
            // No yt-dlp to ask next: what YouTube Music said is the answer, and a search it cannot do is said so.
            return match (&self.music_endpoint, direct_error) {
                (None, _) => Err(self.needs_tool()),
                (Some(_), Some(e)) => Err(e),
                (Some(_), None) => Ok(Vec::new()),
            };
        }
        log::info!("search: using yt-dlp");
        let skip_songs_page = filter == SearchFilter::Songs && self.songs_page_is_bare();
        let first = if skip_songs_page {
            SearchFilter::Videos
        } else {
            filter
        };
        let out = self.run("search", &flat_args(search_target(query, first)?, RESULTS))?;
        let items = parse_entries(&out)?;
        if filter == SearchFilter::Songs && !skip_songs_page && too_bare(&items) {
            self.note_songs_page_bare();
            log::info!(
                "songs search came back without artists or lengths; using the video search instead"
            );
            let out = self.run(
                "search",
                &flat_args(search_target(query, SearchFilter::Videos)?, RESULTS),
            )?;
            if let Ok(richer) = parse_entries(&out)
                && !richer.is_empty()
                && !too_bare(&richer)
            {
                return Ok(richer);
            }
        }
        Ok(items)
    }

    /// What a call that only yt-dlp can do answers when it may not or cannot run one.
    fn needs_tool(&self) -> SourceError {
        SourceError::Unsupported(if self.switch.is_on() {
            "Pyxee does not include yt-dlp, and this needs it (install it from Settings > Updates, or put it on your PATH)"
        } else {
            "this needs yt-dlp, which is turned off (Settings > Updates > Use yt-dlp)"
        }
        .into())
    }

    /// One yt-dlp run, when the gate says it is this call's turn.
    fn run(&self, what: &str, args: &[String]) -> Result<String, SourceError> {
        self.run_as(what, args, true)
    }

    /// [`Self::run`], with the listener's cookies only when `cookies` is set.
    fn run_as(&self, what: &str, args: &[String], cookies: bool) -> Result<String, SourceError> {
        if !self.switch.is_on() {
            return Err(self.needs_tool());
        }
        // `--ignore-config`: a yt-dlp.conf on this PC (or one the user's own yt-dlp reads) must not change
        // what Pyxee asks for, such as the output format or extra network options. It also means a `--js-runtimes`
        // line in that file is never read, so the runtime is passed here (see `jsruntime`).
        let all: Vec<String> = std::iter::once("--ignore-config".to_string())
            .chain(self.cache_dir.args())
            .chain(self.js_runtime.args())
            .chain(if cookies {
                self.cookies.args()
            } else {
                Vec::new()
            })
            .chain(player_client_args(|k| std::env::var(k).ok()))
            .chain(
                [
                    "--sleep-requests",
                    "0.75",
                    "--extractor-retries",
                    "0",
                    "--retries",
                    "0",
                ]
                .map(str::to_owned),
            )
            .chain(args.iter().cloned())
            .collect();
        self.gate
            .run(what, || run_tool(self.current_path(), &all, self.timeout))
    }
}

/// Stops `child` and, on Windows, everything it started. The official `yt-dlp.exe` is a `PyInstaller` "onefile" program:
/// the process we start only unpacks and launches the real one, and ending it leaves that one running (holding the
/// pipes, so the reader threads would wait for it too). `taskkill /T` ends the whole tree.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    let _ = child.kill();
}

/// The most a tool may print (either stream). A search or a resolve is a few hundred kilobytes; a flat playlist of
/// thousands of entries some megabytes. More than this is a fault (or not yt-dlp at all): it is stopped, not held
/// in memory until the timeout.
const MAX_TOOL_OUTPUT: u64 = 64 * 1024 * 1024;

pub(crate) fn run_tool(
    path: &Path,
    args: &[String],
    timeout: Duration,
) -> Result<String, SourceError> {
    run_tool_capped(path, args, timeout, MAX_TOOL_OUTPUT)
}

fn run_tool_capped(
    path: &Path,
    args: &[String],
    timeout: Duration,
    max_output: u64,
) -> Result<String, SourceError> {
    let name = program_name(path);
    let mut cmd = Command::new(path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| {
        log::error!("{}", scrub(&format!("could not start {name}: {e}")));
        if e.kind() == std::io::ErrorKind::NotFound {
            SourceError::ToolMissing(name.clone())
        } else {
            SourceError::Failed(format!("could not start {name}: {e}"))
        }
    })?;
    // Drain both pipes on threads so a large result can never block the process.
    let too_much = Arc::new(AtomicBool::new(false));
    let read = |mut r: Box<dyn Read + Send>| {
        let too_much = too_much.clone();
        thread::spawn(move || {
            let mut buf = Vec::new();
            // One byte past the limit is enough to know it was passed; the rest is not read.
            let _ = (&mut r).take(max_output + 1).read_to_end(&mut buf);
            if buf.len() as u64 > max_output {
                too_much.store(true, Ordering::SeqCst);
                buf.clear();
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let (Some(child_out), Some(child_err)) = (child.stdout.take(), child.stderr.take()) else {
        // Both pipes were requested above, so this should not happen; if it does, do not leave a
        // running child behind and report it instead of panicking a worker thread.
        kill_tree(&mut child);
        let _ = child.wait();
        return Err(SourceError::Failed(format!(
            "could not read the output of {name}"
        )));
    };
    let out = read(Box::new(child_out));
    let err = read(Box::new(child_err));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if too_much.load(Ordering::SeqCst) => {
                kill_tree(&mut child);
                let _ = child.wait();
                log::warn!("{name} printed more than {max_output} bytes and was stopped");
                return Err(SourceError::Failed(format!(
                    "{name} printed more than {} MB; it was stopped",
                    max_output / (1024 * 1024)
                )));
            }
            Ok(None) if start.elapsed() > timeout => {
                kill_tree(&mut child);
                let _ = child.wait();
                log::warn!("{name} was stopped after {timeout:?}");
                // A stall means the service cannot be reached right now: transient, so the player
                // stays on the song with a Retry instead of skipping it (the song is not the problem).
                return Err(SourceError::Offline);
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(SourceError::Failed(format!("{name}: {e}"))),
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if too_much.load(Ordering::SeqCst) {
        return Err(SourceError::Failed(format!(
            "{name} printed more than {} MB; it was stopped",
            max_output / (1024 * 1024)
        )));
    }
    // A playlist with a few unavailable entries still exits non-zero but prints the rest.
    if !status.success() {
        let tail: String = stderr
            .chars()
            .rev()
            .take(1500)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        log::warn!(
            "{name} exited with {status} (stdout {} bytes). stderr: {}",
            stdout.len(),
            scrub(tail.trim())
        );
    }
    if !status.success() && stdout.trim().is_empty() {
        return Err(classify_stderr(&name, &stderr));
    }
    Ok(stdout)
}

/// What to hand yt-dlp for a search, or why this filter cannot be served.
pub fn search_target(query: &str, filter: SearchFilter) -> Result<String, SourceError> {
    let q = query.trim();
    Ok(match filter {
        SearchFilter::All | SearchFilter::Videos => format!("ytsearch{RESULTS}:{q}"),
        SearchFilter::Songs => format!("https://music.youtube.com/search?q={}", encode(q)),
        SearchFilter::Playlists => {
            format!(
                "https://www.youtube.com/results?search_query={}&sp=EgIQAw%253D%253D",
                encode(q)
            )
        }
        SearchFilter::Artists => {
            format!(
                "https://www.youtube.com/results?search_query={}&sp=EgIQAg%253D%253D",
                encode(q)
            )
        }
        SearchFilter::Albums => {
            return Err(SourceError::Unsupported("Album search".into()));
        }
    })
}

fn flat_args(target: String, count: usize) -> Vec<String> {
    ["--flat-playlist", "-j", "--no-warnings", "--playlist-end"]
        .iter()
        .map(|s| (*s).to_string())
        .chain([count.to_string(), target])
        .collect()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The largest thumbnail yt-dlp lists (by area, then by its own preference), else the top-level
/// `thumbnail`, else `YouTube`'s standard still for `id`. Plain `http` is upgraded to `https`.
pub(crate) fn thumbnail(v: &Value, id: Option<&str>) -> Option<String> {
    // Only covers the window can show are kept (see `cover`); a foreign one is passed over, not shown as nothing.
    let usable = |u: &str| {
        let u = u.replacen("http://", "https://", 1);
        crate::cover::is_cover_host(&u).then_some(u)
    };
    let list = v.get("thumbnails").and_then(Value::as_array);
    let best = list.and_then(|l| {
        l.iter()
            .filter_map(|t| {
                let url = t.get("url")?.as_str().filter(|u| !u.is_empty())?;
                let url = usable(url)?;
                let w = t.get("width").and_then(Value::as_u64).unwrap_or(0);
                let h = t.get("height").and_then(Value::as_u64).unwrap_or(w);
                let pref = t.get("preference").and_then(Value::as_i64).unwrap_or(0);
                Some((url, (w * h, pref)))
            })
            .max_by_key(|(_, rank)| *rank)
            .map(|(u, _)| u)
    });
    best.or_else(|| text(v, "thumbnail").and_then(|u| usable(&u)))
        .or_else(|| id.map(|i| format!("https://i.ytimg.com/vi/{i}/hqdefault.jpg")))
}

/// The performer: music metadata when yt-dlp has it (`artists`, `artist`), else the uploader or
/// channel, with `YouTube`'s auto-generated " - Topic" suffix removed.
fn artist_of(v: &Value) -> Option<String> {
    let listed = v.get("artists").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let raw = listed
        .filter(|s| !s.is_empty())
        .or_else(|| text(v, "artist"))
        .or_else(|| text(v, "creator"))
        .or_else(|| text(v, "album_artist"))
        .or_else(|| text(v, "uploader"))
        .or_else(|| text(v, "channel"))?;
    let name = raw.strip_suffix(" - Topic").unwrap_or(&raw).trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether a flat-playlist entry is a song. `YouTube` Music's songs are the auto-generated uploads of a channel called
/// "<Artist> - Topic" (the suffix `artist_of` removes); videos, animated shorts and the like come from ordinary
/// channels.
fn is_song_entry(v: &Value) -> bool {
    ["channel", "uploader"]
        .iter()
        .filter_map(|k| text(v, k))
        .any(|name| name.trim_end().ends_with(" - Topic"))
}

/// The keys (`yt:<id>`) of the entries in yt-dlp's flat-playlist output that are songs.
fn song_keys(stdout: &str) -> HashSet<String> {
    stdout
        .lines()
        .filter(|l| l.trim_start().starts_with('{'))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(is_song_entry)
        .filter_map(|v| text(&v, "id"))
        .map(|id| crate::key::youtube(&id))
        .collect()
}

/// The most entries asked of a mix, and how many songs it needs for the rest to be dropped.
/// Songs a song-version search looks through for the same recording by the same artist.
const VERSION_CANDIDATES: usize = 5;
const RELATED_FETCH_MAX: usize = 50;
const RELATED_MIN_SONGS: usize = 3;

fn artist_name(v: &Value) -> String {
    artist_of(v).unwrap_or_else(|| UNKNOWN_ARTIST.into())
}

/// Seconds from `duration` (a number, or a number in a string), or from a text such as `3:45` / `1:02:03` in
/// `duration_string`, `duration_text` or `length` (the names different extractors use).
fn duration_secs(v: &Value) -> Option<f64> {
    if let Some(d) = v.get("duration").and_then(|d| {
        d.as_f64()
            .or_else(|| d.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
    }) && d > 0.0
    {
        return Some(d);
    }
    for key in ["duration_string", "duration_text", "length"] {
        let Some(s) = text(v, key) else { continue };
        let mut total = 0.0;
        let mut ok = true;
        for part in s.split(':') {
            match part.trim().parse::<f64>() {
                Ok(n) => total = total * 60.0 + n,
                Err(_) => ok = false,
            }
        }
        if ok && total > 0.0 {
            return Some(total);
        }
    }
    None
}

/// More than half of the track rows have no artist or no length: not good enough to show.
fn too_bare(items: &[SearchItem]) -> bool {
    let tracks: Vec<&TrackInfo> = items
        .iter()
        .filter_map(|i| match i {
            SearchItem::Track(t) => Some(t),
            _ => None,
        })
        .collect();
    let bare = tracks
        .iter()
        .filter(|t| t.artist == UNKNOWN_ARTIST || t.duration_ms.is_none())
        .count();
    !tracks.is_empty() && bare * 2 > tracks.len()
}

#[must_use]
pub fn item_from_entry(v: &Value) -> Option<SearchItem> {
    let url = text(v, "url")
        .or_else(|| text(v, "webpage_url"))
        .unwrap_or_default();
    let id = text(v, "id");
    let title = text(v, "title")?;
    if url.contains("/channel/")
        || url.contains("/@")
        || url.contains("/user/")
        || url.contains("/c/")
    {
        return Some(SearchItem::Artist {
            key: format!("yt-channel:{}", id?),
            name: title,
            thumbnail: thumbnail(v, None),
        });
    }
    if url.contains("playlist?list=") {
        return Some(SearchItem::Playlist {
            key: format!("yt-playlist:{}", id?),
            title,
            uploader: artist_name(v),
            thumbnail: thumbnail(v, None),
        });
    }
    let id = id?;
    let artist = artist_of(v).unwrap_or_else(|| UNKNOWN_ARTIST.into());
    Some(SearchItem::Track(TrackInfo {
        key: crate::key::youtube(&id),
        title,
        artist,
        duration_ms: duration_secs(v).map(|s| (s * 1000.0) as u64),
        thumbnail: thumbnail(v, Some(&id)),
        album: None,
    }))
}

pub fn parse_entries(stdout: &str) -> Result<Vec<SearchItem>, SourceError> {
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|l| l.trim_start().starts_with('{'))
        .collect();
    let items: Vec<SearchItem> = lines
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| item_from_entry(&v))
        .collect();
    if items.is_empty() && !lines.is_empty() {
        return Err(SourceError::Parse(
            "results had an unexpected format".into(),
        ));
    }
    Ok(items)
}

#[derive(Deserialize)]
struct Dump {
    id: String,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    url: Option<String>,
    ext: Option<String>,
    acodec: Option<String>,
    abr: Option<f64>,
    http_headers: Option<std::collections::BTreeMap<String, String>>,
}

/// Parses `yt-dlp -j -f ...` output for a single video.
pub fn parse_dump(json: &str) -> Result<Resolved, SourceError> {
    let d: Dump = serde_json::from_str(json).map_err(|e| SourceError::Parse(e.to_string()))?;
    let v: Value = serde_json::from_str(json).map_err(|e| SourceError::Parse(e.to_string()))?;
    let url = d
        .url
        .ok_or_else(|| SourceError::Parse("no stream url in output".into()))?;
    // Like the player endpoint's answer, yt-dlp's is trusted, but not so far that a plain `http` address is played.
    if !url.to_ascii_lowercase().starts_with("https://") {
        return Err(SourceError::Failed(
            "the stream address is not an https address".into(),
        ));
    }
    Ok(Resolved {
        id: d.id.clone(),
        title: d.title.unwrap_or_else(|| "Unknown title".into()),
        uploader: d.uploader.or(d.channel),
        artist: artist_of(&v),
        duration_secs: duration_secs(&v).or(d.duration),
        thumbnail: thumbnail(&v, Some(&d.id)),
        stream_url: url,
        ext: d.ext.unwrap_or_default(),
        acodec: d.acodec,
        abr_kbps: d.abr,
        headers: d.http_headers.unwrap_or_default().into_iter().collect(),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    /// Best guess at the performer (music metadata, else uploader/channel without " - Topic").
    pub artist: Option<String>,
    pub duration_secs: Option<f64>,
    /// Largest thumbnail on offer.
    pub thumbnail: Option<String>,
    pub stream_url: String,
    pub ext: String,
    pub acodec: Option<String>,
    pub abr_kbps: Option<f64>,
    /// Headers yt-dlp used for this URL (sorted by name).
    pub headers: Vec<(String, String)>,
}

/// Searches for `query` and resolves the top hit (used by the spike harness).
pub fn resolve_query(ytdlp: &Path, query: &str) -> Result<Resolved, SourceError> {
    let args: Vec<String> = [
        "--no-playlist",
        "--no-warnings",
        "-f",
        FORMAT_SELECTOR,
        "-j",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .chain([format!("ytsearch1:{query}")])
    .collect();
    let out = run_tool(ytdlp, &args, Duration::from_secs(40))?;
    let line = out
        .lines()
        .find(|l| l.starts_with('{'))
        .ok_or_else(|| SourceError::Unavailable(format!("no results for \"{query}\"")))?;
    parse_dump(line)
}

/// The id of a `yt:` key (see `key::parse`: it goes into a URL, so nothing but a plain id is let through).
fn video_id(key: &str) -> Result<&str, SourceError> {
    match crate::key::parse(key) {
        Some(crate::key::TrackKey::Youtube(id)) => Ok(id),
        _ => Err(SourceError::Failed(format!("not a YouTube key: {key}"))),
    }
}

impl YtDlpSource {
    /// The stream of `key`, trying every option before giving up: every eligible client of the player endpoint, then
    /// yt-dlp (with the listener's cookies, then without them), then the client refused longest ago. Every step leaves
    /// one log line saying what was tried and why it moved on.
    fn resolve_uncached(&self, key: &str) -> Result<StreamInfo, SourceError> {
        let id = video_id(key)?;
        let since = Instant::now();
        let mut direct = None;
        if let Some(endpoint) = &self.player_endpoint {
            match innertube::fetch_counted(endpoint, id, &self.gate) {
                Ok(stream) => return Ok(self.with_level(endpoint, id, stream)),
                Err(e) if innertube::unplayable_anywhere(&e) => {
                    log::info!(
                        "resolve: no client can play it ({}); yt-dlp is not asked",
                        scrub(&e.to_string())
                    );
                    return Err(e);
                }
                Err(e) => direct = Some(e),
            }
        } else if !self.tool_available() {
            return Err(self.needs_tool());
        }
        let tool = if self.tool_available() {
            if let Some(e) = &direct {
                log::info!(
                    "resolve: the player endpoint gave no stream ({}); next: yt-dlp",
                    scrub(&e.to_string())
                );
            }
            match self.resolve_with_tool(id) {
                Ok(stream) => return Ok(stream),
                Err(e) => Some(e),
            }
        } else {
            log::info!("resolve: yt-dlp is not available, so it is not asked");
            None
        };
        if let Some(endpoint) = &self.player_endpoint
            && let Some(found) = innertube::last_resort(endpoint, id, &self.gate, since)
        {
            match found {
                Ok(stream) => return Ok(self.with_level(endpoint, id, stream)),
                Err(e) => log::info!(
                    "resolve: the last resort gave no stream either ({})",
                    scrub(&e.to_string())
                ),
            }
        }
        let e = match (tool, direct) {
            (Some(e), _) => e,
            (None, Some(e)) => without_tool(e),
            (None, None) => self.needs_tool(),
        };
        log::warn!(
            "resolve: every option was tried; giving up ({})",
            scrub(&e.to_string())
        );
        Err(e)
    }

    /// `stream`, from the player endpoint, with the song's loudness when it can be had.
    fn with_level(&self, endpoint: &str, id: &str, mut stream: StreamInfo) -> StreamInfo {
        stream.meta.loudness_db = self.resolutions.level(id, stream.meta.loudness_db, || {
            if endpoint != innertube::ENDPOINT || !self.leveling.load(Ordering::Relaxed) {
                return None;
            }
            innertube::extra_level(endpoint, id, &self.gate)
        });
        stream
    }

    /// The stream of the video `id` from yt-dlp: with the listener's cookies, and when that run fails for a reason
    /// the cookies may be behind (they expired, or the account is refused), once more without them.
    fn resolve_with_tool(&self, id: &str) -> Result<StreamInfo, SourceError> {
        let args: Vec<String> = [
            "--no-playlist",
            "--no-warnings",
            "-f",
            FORMAT_SELECTOR,
            "-j",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .chain([format!("https://www.youtube.com/watch?v={id}")])
        .collect();
        let first = self
            .run("resolve", &args)
            .and_then(|out| stream_from_dump(&out));
        let e = match first {
            Ok(stream) => return Ok(stream),
            Err(e) => e,
        };
        let worth_retrying = !matches!(self.cookies, Cookies::None)
            && !matches!(
                e,
                SourceError::RateLimited
                    | SourceError::Offline
                    | SourceError::ToolMissing(_)
                    | SourceError::Unsupported(_)
            )
            && !innertube::unplayable_anywhere(&e);
        if !worth_retrying {
            log::info!("resolve: yt-dlp gave no stream ({})", scrub(&e.to_string()));
            return Err(e);
        }
        log::info!(
            "resolve: yt-dlp with cookies gave no stream ({}); next: yt-dlp without cookies",
            scrub(&e.to_string())
        );
        self.run_as("resolve", &args, false)
            .and_then(|out| stream_from_dump(&out))
            .inspect_err(|again| {
                log::info!(
                    "resolve: yt-dlp without cookies gave no stream either ({})",
                    scrub(&again.to_string())
                );
            })
    }
}

/// The stream described by the first JSON line of a yt-dlp `-j` run.
fn stream_from_dump(out: &str) -> Result<StreamInfo, SourceError> {
    let line = out
        .lines()
        .find(|l| l.starts_with('{'))
        .ok_or_else(|| SourceError::Parse("empty answer".into()))?;
    let r = parse_dump(line)?;
    Ok(StreamInfo {
        url: r.stream_url,
        ext: r.ext,
        acodec: r.acodec,
        abr_kbps: r.abr_kbps,
        headers: r.headers,
        meta: StreamMeta {
            title: None,
            artist: r.artist,
            duration_secs: r.duration_secs,
            thumbnail: r.thumbnail,
            loudness_db: None,
        },
    })
}

impl MusicSource for YtDlpSource {
    fn pause_background(&self, wait: Duration) {
        self.gate.pause_background(wait);
    }
    fn search(&self, query: &str, filter: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let key = (q.to_lowercase(), format!("{filter:?}"));
        if let Some(hit) = self.cached_search(&key) {
            log::info!("search: answered from the session cache, no yt-dlp run");
            return Ok(hit);
        }
        let items = self.search_fresh(query, filter)?;
        self.store_search(key, &items);
        Ok(items)
    }

    /// The player endpoint first (one request made here, checked to be fetchable, with no turn in the gate), yt-dlp when
    /// that gives nothing: any failure but a rate limit or being offline, which yt-dlp would meet as well, falls through
    /// to it (and its gate).
    fn resolve_stream(&self, key: &str) -> Result<StreamInfo, SourceError> {
        self.resolutions.resolve(key, || self.resolve_uncached(key))
    }
    fn request_status(&self) -> String {
        self.gate.status()
    }
    fn invalidate(&self, key: &str) {
        self.resolutions.invalidate(key);
    }
    fn set_leveling(&self, enabled: bool) {
        self.leveling.store(enabled, Ordering::Relaxed);
    }
    fn persist_stream_data(&self, dir: &Path) {
        self.resolutions.load(dir);
        innertube::persist_visitor(dir);
    }

    /// The music video's picture, from `YouTube`'s player endpoint (one request per client tried, no yt-dlp run). Without
    /// the endpoint there is none.
    fn video_streams(
        &self,
        key: &str,
        max_height: u32,
    ) -> Result<Vec<innertube::VideoStream>, SourceError> {
        let id = video_id(key)?;
        let Some(endpoint) = &self.player_endpoint else {
            return Err(SourceError::Unsupported("video".into()));
        };
        innertube::counted_videos(endpoint, id, max_height, &self.gate)
    }

    /// `YouTube` Music's own radio for the song first (one request made here, no yt-dlp run); yt-dlp's mix when that
    /// fails (a rate limit excepted) or lists nothing.
    fn related(&self, key: &str, count: usize) -> Result<Vec<TrackInfo>, SourceError> {
        let id = video_id(key)?;
        if let Some(endpoint) = &self.next_endpoint {
            match self
                .gate
                .direct("related", || ytmusic::fetch_radio(endpoint, id, count))
            {
                Ok(songs) if !songs.is_empty() => {
                    log::info!("related: {} songs from YouTube Music's radio", songs.len());
                    return Ok(songs);
                }
                Ok(_) if !self.tool_available() => return Ok(Vec::new()),
                Ok(_) => log::info!("related: YouTube Music's radio listed nothing; using yt-dlp"),
                Err(e) if !self.tool_available() => return Err(e),
                Err(e) => log::warn!(
                    "related: YouTube Music's radio did not answer ({}); using yt-dlp",
                    scrub(&e.to_string())
                ),
            }
        } else if !self.tool_available() {
            return Err(self.needs_tool());
        }
        let target = format!("https://www.youtube.com/watch?v={id}&list=RD{id}");
        // Asks for more than is wanted: the mix also holds videos, animated shorts and other things that are not
        // songs, and they are dropped below.
        let wanted = (count * 3 + 1).min(RELATED_FETCH_MAX);
        let out = self.run("related", &flat_args(target, wanted))?;
        let songs = song_keys(&out);
        let tracks: Vec<TrackInfo> = parse_entries(&out)?
            .into_iter()
            .filter_map(|i| {
                if let SearchItem::Track(t) = i {
                    Some(t)
                } else {
                    None
                }
            })
            .filter(|t| t.key != key)
            .collect();
        // Songs only, whatever the seed is: a music video that plays gets songs after it too. A mix with almost no
        // songs in it (an obscure video) is used as it is, so autoplay does not dry up.
        let song_count = tracks.iter().filter(|t| songs.contains(&t.key)).count();
        let only_songs = songs.contains(key) || song_count >= RELATED_MIN_SONGS.min(count);
        Ok(tracks
            .into_iter()
            .filter(|t| !only_songs || songs.contains(&t.key))
            .take(count)
            .collect())
    }

    /// Two questions to `YouTube` Music at most, no yt-dlp run. A songs search for the title and artist first: the
    /// first song that is the same recording by the same artist is the one `YouTube` Music ranks highest, the artist's
    /// own release rather than a compilation or a playlist's copy. Then the radio of the video, whose first row is the
    /// video as `YouTube` Music lists it, paired with its song when it is a music video. A rate limit or no network
    /// ends it; any other failure moves on.
    fn song_version(
        &self,
        key: &str,
        title: &str,
        artist: &str,
    ) -> Result<Option<TrackInfo>, SourceError> {
        let id = video_id(key)?;
        if let Some(endpoint) = &self.music_endpoint {
            let query = format!("{} {}", title.trim(), artist.trim());
            let songs = self.gate.direct("song version", || {
                ytmusic::fetch_songs(endpoint, query.trim(), VERSION_CANDIDATES)
            });
            match songs {
                Ok(songs) => {
                    if let Some(song) = ytmusic::matching_song(&songs, title, artist) {
                        log::info!("song version: found by a song search");
                        return Ok(Some(song));
                    }
                }
                Err(e @ (SourceError::RateLimited | SourceError::Offline)) => return Err(e),
                Err(e) => log::info!(
                    "song version: the song search failed ({})",
                    scrub(&e.to_string())
                ),
            }
        }
        let Some(endpoint) = &self.next_endpoint else {
            return Ok(None);
        };
        let song = self.gate.direct("song version", || {
            let body = ytmusic::post_radio(endpoint, id)?;
            ytmusic::song_in_radio(&body, id)
        })?;
        log::info!(
            "song version: {} in YouTube Music's row for the video",
            if song.is_some() { "found" } else { "none" }
        );
        Ok(song)
    }

    fn suggest(&self, prefix: &str) -> Result<Vec<String>, SourceError> {
        if !self.suggestions {
            return Ok(Vec::new());
        }
        self.suggester.get(prefix)
    }

    fn supported_filters(&self) -> Vec<SearchFilter> {
        use SearchFilter::{Albums, All, Artists, Playlists, Songs, Videos};
        // Albums are only searched on YouTube Music itself: yt-dlp has no search for them.
        match (self.music_endpoint.is_some(), self.tool_available()) {
            (true, _) => vec![All, Songs, Videos, Albums, Artists, Playlists],
            (false, true) => vec![All, Songs, Videos, Artists, Playlists],
            (false, false) => Vec::new(),
        }
    }

    /// `YouTube` Music's Explore page, asked directly (no yt-dlp run). Gated like every other request, so a rate
    /// limit here pauses searches too.
    fn explore(&self) -> Result<Vec<ExploreShelf>, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Explore".into()));
        };
        let shelves = self
            .gate
            .direct("explore", || ytmusic::fetch_explore(endpoint))?;
        log::info!("explore: {} shelves from YouTube Music", shelves.len());
        Ok(shelves)
    }

    /// `YouTube` Music's genres and moods, asked directly like `explore`.
    fn genres(&self) -> Result<Vec<GenreInfo>, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Genres".into()));
        };
        let genres = self
            .gate
            .direct("genres", || ytmusic::fetch_genres(endpoint))?;
        log::info!("genres: {} from YouTube Music", genres.len());
        Ok(genres)
    }

    fn genre(&self, params: &str) -> Result<Vec<ExploreShelf>, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Genres".into()));
        };
        // Refused before it takes a turn in the gate: a bad argument must not hold up (or space out) real requests.
        ytmusic::check_genre_token(params)?;
        let shelves = self
            .gate
            .direct("genre", || ytmusic::fetch_genre(endpoint, params))?;
        log::info!("genre: {} shelves from YouTube Music", shelves.len());
        Ok(shelves)
    }

    fn playlist_tracks(&self, id: &str) -> Result<Vec<TrackInfo>, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Playlists".into()));
        };
        ytmusic::check_playlist_id(id)?;
        let tracks = self
            .gate
            .direct("playlist", || ytmusic::fetch_playlist(endpoint, id))?;
        log::info!("playlist: {} songs from YouTube Music", tracks.len());
        Ok(tracks)
    }

    fn release_playlist(&self, id: &str) -> Result<Option<String>, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Albums".into()));
        };
        // Refused before it takes a turn in the gate: a bad argument must not hold up (or space out) real requests.
        ytmusic::check_release_id(id)?;
        self.gate
            .direct("album", || ytmusic::fetch_release_playlist(endpoint, id))
    }

    fn named_playlist(&self, id: &str) -> Result<(Option<String>, Vec<TrackInfo>), SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Playlists".into()));
        };
        ytmusic::check_playlist_id(id)?;
        let named = self
            .gate
            .direct("playlist", || ytmusic::fetch_named_playlist(endpoint, id))?;
        log::info!("playlist: {} songs from YouTube Music", named.1.len());
        Ok(named)
    }

    fn artist(&self, id: &str) -> Result<ArtistInfo, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Artists".into()));
        };
        ytmusic::check_artist_id(id)?;
        if let Some(page) = self.artists.fresh(id) {
            log::info!("artist: the page from memory, no request");
            return Ok(page);
        }
        let page = remembered(
            &self.artists,
            id,
            "artist",
            self.gate
                .direct("artist", || ytmusic::fetch_artist(endpoint, id)),
        )?;
        log::info!(
            "artist: {} top songs, {} shelves",
            page.top.len(),
            page.shelves.len()
        );
        Ok(page)
    }

    fn charts(&self, country: Option<&str>) -> Result<Charts, SourceError> {
        let Some(endpoint) = &self.browse_endpoint else {
            return Err(SourceError::Unsupported("Charts".into()));
        };
        if let Some(c) = country {
            ytmusic::check_country(c)?;
        }
        let key = country.unwrap_or_default();
        if let Some(page) = self.charts.fresh(key) {
            log::info!("charts: the page from memory, no request");
            return Ok(page);
        }
        let page = remembered(
            &self.charts,
            key,
            "charts",
            self.gate
                .direct("charts", || ytmusic::fetch_charts(endpoint, country)),
        )?;
        // The page the website picked is also the page of the country it names.
        if let (None, Some(c)) = (country, &page.country) {
            self.charts.store(&c.code, page.clone());
        }
        log::info!("charts: {} shelves", page.shelves.len());
        Ok(page)
    }

    fn station(&self, id: &str, count: usize) -> Result<Vec<TrackInfo>, SourceError> {
        let Some(endpoint) = &self.next_endpoint else {
            return Err(SourceError::Unsupported("Stations".into()));
        };
        // Refused before it takes a turn in the gate.
        ytmusic::station_id(id)?;
        let songs = self
            .gate
            .direct("station", || ytmusic::fetch_station(endpoint, id, count))?;
        log::info!("station: {} songs from YouTube Music", songs.len());
        Ok(songs)
    }

    fn find_artist(&self, name: &str) -> Result<Option<String>, SourceError> {
        let Some(endpoint) = &self.music_endpoint else {
            return Err(SourceError::Unsupported("Artists".into()));
        };
        let found = self
            .gate
            .direct("artist search", || ytmusic::fetch_artist_id(endpoint, name))?;
        log::info!(
            "artist search: {}",
            if found.is_some() { "found" } else { "no match" }
        );
        Ok(found)
    }
}

/// The error to report when the player endpoint gave no stream and there is no yt-dlp to ask instead (Android).
///
/// `YouTube` asking to prove this is not a bot is about the network and the visitor, not the song: every song would
/// get the same answer, so reporting the song as unavailable would skip through the whole queue, one more request per
/// song. It is reported as a rate limit instead (as yt-dlp's own "not a bot" is, `classify_stderr`): the player stops
/// and tries again later.
fn without_tool(e: SourceError) -> SourceError {
    if innertube::is_bot_check(&e) {
        SourceError::RateLimited
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bot_check_without_yt_dlp_waits_instead_of_skipping() {
        let bot = SourceError::Unavailable(
            "This track isn't available: Sign in to confirm you\u{2019}re not a bot".into(),
        );
        assert_eq!(without_tool(bot), SourceError::RateLimited);
        let gone = SourceError::Unavailable("Video unavailable".into());
        assert_eq!(without_tool(gone.clone()), gone);
    }

    #[test]
    fn player_client_defaults_to_skipping_tv_samsung_and_obeys_the_setting() {
        let with = |v: &'static str| player_client_args(move |_| Some(v.to_string()));
        let arg = |c: &str| {
            vec![
                "--extractor-args".to_string(),
                format!("youtube:player_client={c}"),
            ]
        };
        assert_eq!(player_client_args(|_| None), arg("-tv_samsung"));
        assert_eq!(with("  "), arg("-tv_samsung"));
        assert_eq!(with("visionos "), arg("visionos"));
        assert_eq!(with("web_safari,mweb"), arg("web_safari,mweb"));
        assert_eq!(with("default,-tv"), arg("default,-tv"));
        assert_eq!(with("none"), [] as [std::string::String; 0]);
        assert_eq!(with("NONE"), [] as [std::string::String; 0]);
        assert_eq!(with("a;b"), arg("-tv_samsung"));
        assert_eq!(with("a b"), arg("-tv_samsung"));
    }

    use super::*;

    const TRACK: &str = r#"{"_type":"url","ie_key":"Youtube","id":"abc12345678","url":"https://www.youtube.com/watch?v=abc12345678","title":"Neon Harbor","duration":213.5,"channel":"Lowtide - Topic","uploader":"Lowtide - Topic","thumbnails":[{"url":"https://i.ytimg.com/vi/abc12345678/small.jpg","width":120},{"url":"https://i.ytimg.com/vi/abc12345678/big.jpg","width":720}]}"#;
    fn track_item(json: &str) -> SearchItem {
        item_from_entry(&serde_json::from_str(json).unwrap()).unwrap()
    }

    fn track_of(json: &str) -> TrackInfo {
        match item_from_entry(&serde_json::from_str(json).unwrap()) {
            Some(SearchItem::Track(t)) => t,
            other => panic!("not a track: {other:?}"),
        }
    }

    #[test]
    fn a_song_entry_with_music_metadata_gets_its_artists_joined_and_no_topic_suffix() {
        let t = track_of(
            r#"{"id":"s1","url":"https://music.youtube.com/watch?v=s1","title":"Duet","artists":["Ana","Ben"],"uploader":"Label - Topic","duration":181}"#,
        );
        assert_eq!(t.artist, "Ana, Ben");
        assert_eq!(t.duration_ms, Some(181_000));
    }

    #[test]
    fn durations_come_from_numbers_strings_and_the_other_names_extractors_use() {
        let secs = |j: &str| duration_secs(&serde_json::from_str::<Value>(j).unwrap());
        assert_eq!(secs(r#"{"duration":"213"}"#), Some(213.0));
        assert_eq!(
            secs(r#"{"duration":null,"duration_text":"4:05"}"#),
            Some(245.0)
        );
        assert_eq!(secs(r#"{"length":"1:00:01"}"#), Some(3_601.0));
        assert_eq!(secs(r#"{"duration":0,"duration_string":"abc"}"#), None);
        assert_eq!(secs(r"{}"), None);
    }

    #[test]
    fn a_title_is_never_split_into_artist_and_song_because_that_guess_is_often_wrong() {
        // Real titles look like "Song (Artist) - Description": splitting at " - " would swap song and artist.
        let t = track_of(
            r#"{"id":"v1","title":"Sneaky Snitch (Kevin MacLeod) - Background Music (HD)"}"#,
        );
        assert_eq!(t.artist, UNKNOWN_ARTIST);
        assert_eq!(
            t.title,
            "Sneaky Snitch (Kevin MacLeod) - Background Music (HD)"
        );
    }

    #[test]
    fn a_result_list_without_artists_or_lengths_is_recognised_as_too_bare() {
        let bare = |n: usize| -> Vec<SearchItem> {
            (0..n)
                .map(|i| track_item(&format!(r#"{{"id":"b{i:010}","title":"T{i}"}}"#)))
                .collect()
        };
        let rich = r#"{"id":"r0000000000","title":"T","uploader":"A","duration":100}"#;
        assert!(too_bare(&bare(11)));
        let mut mixed = bare(3);
        mixed.extend((0..8).map(|_| track_item(rich)));
        assert!(!too_bare(&mixed), "mostly complete rows are fine");
        assert!(!too_bare(&[]), "nothing to judge");
    }

    #[test]
    fn a_song_entry_with_only_a_duration_string_still_has_a_length() {
        let t = track_of(r#"{"id":"s2","title":"T","artist":"Solo","duration_string":"3:45"}"#);
        assert_eq!((t.artist.as_str(), t.duration_ms), ("Solo", Some(225_000)));
        let long = track_of(r#"{"id":"s3","title":"T","duration_string":"1:02:03"}"#);
        assert_eq!(long.duration_ms, Some(3_723_000));
    }

    #[test]
    fn a_song_entry_with_no_artist_information_is_marked_unknown_so_it_can_be_filled_in_later() {
        let t = track_of(r#"{"id":"s4","title":"T"}"#);
        assert_eq!(t.artist, UNKNOWN_ARTIST);
        assert_eq!(t.duration_ms, None);
    }

    #[test]
    fn the_largest_thumbnail_wins_over_the_smallest_and_over_a_made_up_url() {
        let t = track_of(
            r#"{"id":"s5","title":"T","thumbnails":[{"url":"http://i.ytimg.com/small.jpg","width":120,"height":90},{"url":"https://i.ytimg.com/max.jpg","width":1280,"height":720},{"url":"https://i.ytimg.com/mid.jpg","width":480,"height":360}]}"#,
        );
        assert_eq!(t.thumbnail.as_deref(), Some("https://i.ytimg.com/max.jpg"));
        // Without any list the plain `thumbnail` is used, and http becomes https.
        let t = track_of(r#"{"id":"s6","title":"T","thumbnail":"http://i.ytimg.com/one.jpg"}"#);
        assert_eq!(t.thumbnail.as_deref(), Some("https://i.ytimg.com/one.jpg"));
    }

    #[test]
    fn a_tool_that_prints_without_end_is_stopped_at_the_limit_not_held_in_memory() {
        // The test program itself is the "tool": `--list` prints the names of all the tests, some kilobytes.
        let me = std::env::current_exe().unwrap();
        let args = vec!["--list".to_string()];
        let all = run_tool_capped(&me, &args, Duration::from_secs(30), 1 << 30).unwrap();
        assert!(all.len() > 2_000, "{}", all.len());
        let started = Instant::now();
        let err = run_tool_capped(&me, &args, Duration::from_secs(30), 1_000).unwrap_err();
        assert!(
            matches!(&err, SourceError::Failed(m) if m.contains("printed more than")),
            "{err:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_cover_on_a_foreign_host_is_passed_over_for_one_that_can_be_shown() {
        let t = track_of(
            r#"{"id":"s7","title":"T","thumbnails":[{"url":"https://tracker.example/big.jpg","width":4000,"height":4000},{"url":"https://i.ytimg.com/vi/s7/mq.jpg","width":320,"height":180}]}"#,
        );
        assert_eq!(
            t.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/s7/mq.jpg")
        );
        // Nothing usable in the answer: the cover YouTube is known to serve for the id.
        let t = track_of(r#"{"id":"s8","title":"T","thumbnail":"https://tracker.example/x.jpg"}"#);
        assert_eq!(
            t.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/s8/hqdefault.jpg")
        );
    }

    #[test]
    fn resolving_reports_artist_length_and_cover_so_the_ui_can_fill_what_search_left_out() {
        let r = parse_dump(
            r#"{"id":"abc","title":"S","channel":"Lowtide - Topic","duration":200.0,"url":"https://x/y","ext":"webm","acodec":"opus","abr":139.0,"http_headers":{"User-Agent":"UA/1","Accept-Language":"en-us"},"thumbnails":[{"url":"https://i.ytimg.com/s.jpg","width":120},{"url":"https://i.ytimg.com/max.jpg","width":1280,"height":720}]}"#,
        )
        .unwrap();
        assert_eq!(r.artist.as_deref(), Some("Lowtide"));
        assert_eq!(r.duration_secs, Some(200.0));
        assert_eq!(r.thumbnail.as_deref(), Some("https://i.ytimg.com/max.jpg"));
        assert_eq!(
            r.headers,
            vec![
                ("Accept-Language".to_string(), "en-us".to_string()),
                ("User-Agent".to_string(), "UA/1".to_string())
            ]
        );
    }

    const PLAYLIST: &str = r#"{"_type":"url","ie_key":"YoutubeTab","id":"PL123","url":"https://www.youtube.com/playlist?list=PL123","title":"Late Night Mix","channel":"Some User"}"#;
    const CHANNEL: &str = r#"{"_type":"url","ie_key":"YoutubeTab","id":"UC999","url":"https://www.youtube.com/channel/UC999","title":"Lowtide","thumbnails":[{"url":"https://yt3.example/a.jpg","width":88}]}"#;

    #[test]
    fn a_track_entry_becomes_a_track_with_clean_artist_and_best_thumbnail() {
        let items = parse_entries(TRACK).unwrap();
        let SearchItem::Track(t) = &items[0] else {
            panic!("{items:?}")
        };
        assert_eq!(t.key, "yt:abc12345678");
        assert_eq!(t.title, "Neon Harbor");
        assert_eq!(t.artist, "Lowtide", "the ' - Topic' suffix is dropped");
        assert_eq!(t.duration_ms, Some(213_500));
        assert!(t.thumbnail.as_deref().unwrap().ends_with("big.jpg"));
    }

    #[test]
    fn missing_thumbnails_fall_back_to_the_standard_video_image() {
        let v: Value = serde_json::from_str(
            r#"{"id":"zzz","url":"https://www.youtube.com/watch?v=zzz","title":"T"}"#,
        )
        .unwrap();
        let Some(SearchItem::Track(t)) = item_from_entry(&v) else {
            panic!()
        };
        assert_eq!(
            t.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/zzz/hqdefault.jpg")
        );
        assert_eq!(t.artist, "Unknown artist");
        assert_eq!(t.duration_ms, None);
    }

    #[test]
    fn playlists_and_channels_are_told_apart_from_videos() {
        let items = parse_entries(&format!("{TRACK}\n{PLAYLIST}\n{CHANNEL}\n")).unwrap();
        assert!(matches!(&items[0], SearchItem::Track(_)));
        assert!(
            matches!(&items[1], SearchItem::Playlist { key, uploader, .. } if key == "yt-playlist:PL123" && uploader == "Some User")
        );
        assert!(
            matches!(&items[2], SearchItem::Artist { key, name, .. } if key == "yt-channel:UC999" && name == "Lowtide")
        );
    }

    #[test]
    fn noise_lines_are_ignored_but_a_wholly_unreadable_result_is_an_error() {
        assert_eq!(
            parse_entries(&format!("WARNING: x\n{TRACK}\n"))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(parse_entries("").unwrap(), vec![]);
        assert!(matches!(
            parse_entries(r#"{"nothing":"useful"}"#),
            Err(SourceError::Parse(_))
        ));
    }

    #[test]
    fn each_filter_maps_to_the_right_search() {
        assert_eq!(
            search_target(" lowtide ", SearchFilter::All).unwrap(),
            "ytsearch20:lowtide"
        );
        assert_eq!(
            search_target("lowtide", SearchFilter::Videos).unwrap(),
            "ytsearch20:lowtide"
        );
        assert_eq!(
            search_target("low tide", SearchFilter::Songs).unwrap(),
            "https://music.youtube.com/search?q=low%20tide"
        );
        assert!(
            search_target("x", SearchFilter::Playlists)
                .unwrap()
                .ends_with("sp=EgIQAw%253D%253D")
        );
        assert!(
            search_target("x", SearchFilter::Artists)
                .unwrap()
                .ends_with("sp=EgIQAg%253D%253D")
        );
        assert!(matches!(
            search_target("x", SearchFilter::Albums),
            Err(SourceError::Unsupported(_))
        ));
    }

    #[test]
    fn stream_dumps_parse_and_report_what_is_missing() {
        let r = parse_dump(r#"{"id":"a","title":"S","channel":"C","duration":10.0,"url":"https://x/y","ext":"webm","acodec":"opus","abr":139.5}"#).unwrap();
        assert_eq!(
            (r.ext.as_str(), r.acodec.as_deref(), r.uploader.as_deref()),
            ("webm", Some("opus"), Some("C"))
        );
        assert!(
            parse_dump(r#"{"id":"a"}"#)
                .unwrap_err()
                .to_string()
                .contains("no stream url")
        );
        assert!(matches!(parse_dump("not json"), Err(SourceError::Parse(_))));
    }

    #[test]
    fn a_stream_address_that_is_not_https_is_refused() {
        for bad in [
            "http://rr1---sn-x.googlevideo.com/videoplayback",
            "ftp://rr1---sn-x.googlevideo.com/videoplayback",
            "file:///etc/passwd",
            "//rr1---sn-x.googlevideo.com/videoplayback",
            "rr1---sn-x.googlevideo.com/videoplayback",
            "",
        ] {
            let json = serde_json::json!({ "id": "a", "url": bad }).to_string();
            assert!(
                matches!(parse_dump(&json), Err(SourceError::Failed(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn errors_are_classified_for_the_ui() {
        let c = |s: &str| classify_stderr("yt-dlp", s);
        assert_eq!(
            c("ERROR: unable to download: HTTP Error 429: Too Many Requests"),
            SourceError::RateLimited
        );
        assert_eq!(
            c("ERROR: Sign in to confirm you're not a bot"),
            SourceError::RateLimited
        );
        assert_eq!(
            c(
                "ERROR: [youtube] x: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>"
            ),
            SourceError::Offline
        );
        assert!(matches!(
            c("ERROR: [youtube] x: Video unavailable. This video has been removed"),
            SourceError::Unavailable(_)
        ));
        assert!(
            matches!(c("ERROR: something odd"), SourceError::Failed(m) if m.contains("something odd"))
        );
    }

    #[test]
    fn the_format_selector_asks_only_for_what_the_built_in_decoder_can_play() {
        // Opus first, AAC-LC second, then only codecs and containers libav is built for: see FORMAT_SELECTOR.
        for banned in ["ba/", "mp4a.40.5", "ac-3", "ec-3", "wma", "dts", "truehd"] {
            assert!(
                !FORMAT_SELECTOR.contains(banned),
                "{banned} in {FORMAT_SELECTOR}"
            );
        }
        let alternatives: Vec<&str> = FORMAT_SELECTOR.split('/').collect();
        assert_eq!(
            alternatives.len(),
            3,
            "Opus, AAC-LC, then the decodable catch-all; no fallback to a format that cannot be played"
        );
        for alt in &alternatives {
            assert!(
                alt.starts_with("bestaudio["),
                "no bare `best`/`bestaudio` fallback that could pick an unplayable format: {alt}"
            );
        }
        // The catch-all lists exactly the decoders and containers in dev:docs/engine.md "In-process libav".
        let list = |filter: &str| -> Vec<&str> {
            let start = alternatives[2].find(filter).expect(filter) + filter.len();
            let rest = &alternatives[2][start..];
            rest[..rest.find(")$'").expect("closing")]
                .split('|')
                .collect()
        };
        assert_eq!(
            list("[acodec~='^("),
            ["opus", "vorbis", "flac", "mp3", "alac"]
        );
        assert_eq!(
            list("[ext~='^("),
            ["webm", "ogg", "opus", "mka", "flac", "mp3", "m4a"]
        );
        for n in ["protocol=https", "audio_channels<=?2"] {
            assert!(
                alternatives[2].contains(n),
                "{n} missing from {}",
                alternatives[2]
            );
        }
        for (alt, needed) in [
            (alternatives[0], ["ext=webm", "acodec=opus"]),
            (alternatives[1], ["ext=m4a", "acodec^=mp4a.40.2"]),
        ] {
            for n in needed
                .into_iter()
                .chain(["protocol=https", "audio_channels<=?2"])
            {
                assert!(alt.contains(n), "{n} missing from {alt}");
            }
        }
    }

    #[test]
    fn every_filter_in_the_format_selector_is_valid_yt_dlp_syntax() {
        // yt-dlp only accepts the "keep formats that do not report this field" marker right after the operator
        // (`audio_channels<=?2`). `<=2?` is a SyntaxError that fails every single play, before any network call.
        // scripts/tests/test_format_selector.py also checks the real string against yt-dlp itself.
        let filters: Vec<&str> = FORMAT_SELECTOR
            .split('/')
            .flat_map(|alt| alt.split('[').skip(1))
            .map(|f| f.strip_suffix(']').expect("every filter closes with ]"))
            .collect();
        assert!(filters.len() >= 8, "{FORMAT_SELECTOR}");
        for filter in filters {
            if let Some(q) = filter.find('?') {
                assert!(
                    q > 0 && matches!(filter.as_bytes()[q - 1], b'<' | b'>' | b'=' | b'~'),
                    "the ? must directly follow the operator: [{filter}]"
                );
                assert!(q + 1 < filter.len(), "nothing after the ? in [{filter}]");
            }
        }
    }

    #[test]
    fn no_playable_format_is_a_clear_error_not_a_generic_tool_failure() {
        let e = classify_stderr(
            "yt-dlp",
            "ERROR: [youtube] abc: Requested format is not available. Use --list-formats for a list of available formats",
        );
        assert!(
            matches!(&e, SourceError::Failed(m) if m.contains("no audio stream this player can decode")),
            "{e:?}"
        );
        // It points at the existing updater (Settings > Updates > Update yt-dlp), nothing new.
        assert!(
            matches!(&e, SourceError::Failed(m) if m.contains("Settings > Updates") && m.contains("Update yt-dlp")),
            "{e:?}"
        );
    }

    #[test]
    fn with_suggestions_off_nothing_is_asked_while_typing() {
        // Would reach the network if it were on; off answers at once and empty.
        let s = YtDlpSource::new("yt-dlp").without_suggestions();
        assert_eq!(s.suggest("neon l"), Ok(Vec::new()));
    }

    #[test]
    fn a_403_or_a_5xx_from_youtube_is_transient_and_a_missing_video_is_not() {
        let c = |s: &str| classify_stderr("yt-dlp", s);
        // Blocked client or IP: transient (stay on the song), not "this song is bad", and not a rate limit either
        // (the gate only waits when several in a row are refused).
        assert_eq!(
            c("ERROR: unable to download video data: HTTP Error 403: Forbidden"),
            SourceError::Forbidden
        );
        // YouTube's servers failing: transient.
        for e in [
            "ERROR: HTTP Error 503: Service Unavailable",
            "ERROR: HTTP Error 502: Bad Gateway",
        ] {
            assert_eq!(c(e), SourceError::Offline, "{e}");
        }
        // The bot check is transient (cookies or a wait help); the age gate is permanent for this player.
        assert_eq!(
            c("ERROR: [youtube] abc: Sign in to confirm you\u{2019}re not a bot"),
            SourceError::RateLimited
        );
        assert!(matches!(
            c("ERROR: [youtube] abc: Sign in to confirm your age. This video may be inappropriate"),
            SourceError::Unavailable(_)
        ));
        // Permanent: wins over a 403 in the same output, and never counts as transient.
        assert!(matches!(
            c("ERROR: [youtube] abc: Video unavailable. HTTP Error 403: Forbidden"),
            SourceError::Unavailable(_)
        ));
        // An out-of-date yt-dlp is named as such instead of a bare traceback line.
        let broken = c("ERROR: [youtube] abc: Unable to extract player");
        assert!(matches!(&broken, SourceError::ToolBroken(_)), "{broken:?}");
        assert!(broken.to_string().contains("out of date"));
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let m: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn cookie_settings_come_from_the_environment_and_a_bad_file_is_ignored() {
        assert_eq!(Cookies::from_lookup(env(&[])), Cookies::None);
        assert_eq!(
            Cookies::from_lookup(env(&[
                ("PYXEE_COOKIES", "  "),
                ("PYXEE_COOKIES_FROM_BROWSER", "")
            ])),
            Cookies::None,
            "blank settings count as unset"
        );
        let file = std::env::temp_dir().join(format!("pyxee-cookies-{}.txt", std::process::id()));
        std::fs::write(&file, "# Netscape HTTP Cookie File\n").unwrap();
        let path = file.display().to_string();
        assert_eq!(
            Cookies::from_lookup(env(&[("PYXEE_COOKIES", &path)])),
            Cookies::File(file.clone())
        );
        assert_eq!(
            Cookies::from_lookup(env(&[
                ("PYXEE_COOKIES", &path),
                ("PYXEE_COOKIES_FROM_BROWSER", "firefox")
            ])),
            Cookies::File(file),
            "the file wins when both are set"
        );
        assert_eq!(
            Cookies::from_lookup(env(&[("PYXEE_COOKIES", "/no/such/cookies.txt")])),
            Cookies::None,
            "a missing file must not be handed to yt-dlp (it would create one)"
        );
        assert_eq!(
            Cookies::from_lookup(env(&[
                ("PYXEE_COOKIES", "/no/such/cookies.txt"),
                ("PYXEE_COOKIES_FROM_BROWSER", "chrome:Profile 1")
            ])),
            Cookies::Browser("chrome:Profile 1".into()),
            "a bad file falls through to the browser setting"
        );
    }

    #[test]
    fn empty_queries_search_nothing_and_non_youtube_keys_are_refused() {
        let s = YtDlpSource::new("definitely-not-installed");
        assert_eq!(s.search("   ", SearchFilter::All).unwrap(), vec![]);
        assert!(s.resolve_stream("file:/x.mp3").is_err());
        for bad in [
            "yt:",
            "yt:a b&x=1",
            "yt:abc/../x",
            &format!("yt:{}", "a".repeat(65)),
        ] {
            assert!(
                matches!(s.resolve_stream(bad), Err(SourceError::Failed(m)) if m.contains("not a YouTube key")),
                "{bad}"
            );
        }
        // Without a yt-dlp and without YouTube Music's own search, a search says it needs yt-dlp (and starts nothing).
        assert!(matches!(
            s.without_music_search().search("x", SearchFilter::All),
            Err(SourceError::Unsupported(m)) if m.contains("yt-dlp")
        ));
    }

    #[test]
    fn a_yt_dlp_is_available_when_the_file_exists_or_the_name_is_on_path() {
        let dir = std::env::temp_dir().join(format!("pyxee-avail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        std::fs::write(&tool, b"x").unwrap();
        assert!(YtDlpSource::new(&tool).tool_available());
        assert!(!YtDlpSource::new(dir.join("missing")).tool_available());
        assert!(!YtDlpSource::new("a-yt-dlp-that-is-nowhere-on-path").tool_available());
        // A copy the updater keeps is preferred when it is there, else the installed one counts.
        let s = YtDlpSource::new(dir.join("missing")).with_preferred(&tool);
        assert!(s.tool_available());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_search_is_offered_through_youtube_music_and_nothing_without_it_or_yt_dlp() {
        use SearchFilter::{Albums, All, Artists, Playlists, Songs, Videos};
        let none = YtDlpSource::new("a-yt-dlp-that-is-nowhere-on-path");
        assert_eq!(
            none.supported_filters(),
            vec![All, Songs, Videos, Albums, Artists, Playlists]
        );
        assert!(
            none.without_music_search().supported_filters().is_empty(),
            "no YouTube Music search and no yt-dlp: nothing to offer"
        );
    }

    mod songs_from_youtube_music {
        use super::*;
        use crate::ytmusic::testserver;
        use serde_json::json;

        /// An answer with one song row, in the shape `YouTube` Music sends.
        fn one_song() -> String {
            json!({ "contents": [ { "musicShelfRenderer": { "contents": [ { "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": "song0000001" },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ { "text": "Neon Harbor" } ] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                        { "text": "Lowtide", "navigationEndpoint": {} }, { "text": " \u{2022} " },
                        { "text": "Night Shift", "navigationEndpoint": {} }, { "text": " \u{2022} " },
                        { "text": "3:45" }
                    ] } } }
                ]
            } } ] } } ] })
            .to_string()
        }

        const SONG_TYPE: &str = "MUSIC_VIDEO_TYPE_ATV";
        const VIDEO_TYPE: &str = "MUSIC_VIDEO_TYPE_OMV";

        fn panel_row(id: &str, title: &str, kind: &str, cover: &str) -> serde_json::Value {
            json!({
                "videoId": id,
                "title": { "runs": [ { "text": title } ] },
                "longBylineText": { "runs": [ { "text": "Vanessa Carlton" } ] },
                "lengthText": { "runs": [ { "text": "3:58" } ] },
                "thumbnail": { "thumbnails": [ { "url": cover, "width": 544, "height": 544 } ] },
                "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                    "watchEndpointMusicConfig": { "musicVideoType": kind } } } }
            })
        }

        /// A radio answer whose first row is the seed `abc12345678` alone.
        fn radio_seed(kind: &str, cover: &str) -> String {
            json!({ "contents": { "playlistPanelRenderer": { "contents": [
                { "playlistPanelVideoRenderer": panel_row("abc12345678", "A Thousand Miles", kind, cover) }
            ] } } })
            .to_string()
        }

        /// A radio answer whose first row is the music video `abc12345678` wrapped with its song `song0000001`.
        fn radio_video_with_song() -> String {
            json!({ "contents": { "playlistPanelRenderer": { "contents": [
                { "playlistPanelVideoWrapperRenderer": {
                    "primaryRenderer": { "playlistPanelVideoRenderer":
                        panel_row("abc12345678", "A Thousand Miles (Official Video)", VIDEO_TYPE, UPLOAD_STILL) },
                    "counterpart": [ { "counterpartRenderer": { "playlistPanelVideoRenderer":
                        panel_row("song0000001", "A Thousand Miles", SONG_TYPE, ALBUM_ART) } } ]
                } }
            ] } } })
            .to_string()
        }

        /// A songs answer with one row: `title` by `artist`, with `cover`.
        fn song_with_cover(title: &str, artist: &str, cover: &str) -> String {
            json!({ "contents": [ { "musicShelfRenderer": { "contents": [ { "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": "song0000001" },
                "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                    { "url": cover, "width": 544, "height": 544 }
                ] } } },
                "flexColumns": [
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ { "text": title } ] } } },
                    { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                        { "text": artist, "navigationEndpoint": {} }, { "text": " \u{2022} " },
                        { "text": "Be Not Nobody", "navigationEndpoint": {} }, { "text": " \u{2022} " },
                        { "text": "3:58" }
                    ] } } }
                ]
            } } ] } } ] })
            .to_string()
        }

        const ALBUM_ART: &str = "https://lh3.googleusercontent.com/benotnobody=w544-h544-l90-rj";
        const UPLOAD_STILL: &str = "https://i.ytimg.com/vi/abc12345678/hqdefault.jpg";

        fn version_source(next: &str, music: &str) -> YtDlpSource {
            YtDlpSource::new("yt-dlp-that-is-never-started")
                .with_gate(GateConfig::NONE)
                .with_next_endpoint(next)
                .with_music_endpoint(music)
        }

        fn version_of(s: &YtDlpSource, title: &str) -> Result<Option<TrackInfo>, SourceError> {
            s.song_version("yt:abc12345678", title, "Vanessa Carlton")
        }

        /// A songs answer with no rows.
        const NO_SONGS: &str = r#"{"contents":[{"musicShelfRenderer":{"contents":[]}}]}"#;

        #[test]
        fn the_artists_own_release_is_preferred_to_a_compilations_copy() {
            // The entry is the song as a compilation lists it ("2000's Chill"): the search ranks the artist's album first.
            let (music, asked) = testserver::once(
                200,
                &song_with_cover("A Thousand Miles", "Vanessa Carlton", ALBUM_ART),
            );
            // The radio is never asked: nothing listens there.
            let s = version_source("http://127.0.0.1:9/never", &music);
            let song = version_of(&s, "A Thousand Miles").unwrap().unwrap();
            assert_eq!(
                (song.key.as_str(), song.thumbnail.as_deref()),
                ("yt:song0000001", Some(ALBUM_ART))
            );
            assert!(
                asked
                    .recv()
                    .unwrap()
                    .contains("A Thousand Miles Vanessa Carlton")
            );
        }

        #[test]
        fn a_music_video_the_search_does_not_match_gives_the_song_youtube_music_pairs_it_with() {
            let (music, _) = testserver::once(200, NO_SONGS);
            let (next, _) = testserver::once(200, &radio_video_with_song());
            let s = version_source(&next, &music);
            let song = version_of(&s, "A Thousand Miles (Official Video)")
                .unwrap()
                .unwrap();
            assert_eq!(
                (
                    song.key.as_str(),
                    song.title.as_str(),
                    song.thumbnail.as_deref()
                ),
                ("yt:song0000001", "A Thousand Miles", Some(ALBUM_ART))
            );
        }

        #[test]
        fn a_song_the_search_does_not_find_is_its_own_version_with_its_album_art() {
            let (music, _) = testserver::once(200, NO_SONGS);
            let (next, _) = testserver::once(200, &radio_seed(SONG_TYPE, ALBUM_ART));
            let s = version_source(&next, &music);
            let song = version_of(&s, "A Thousand Miles").unwrap().unwrap();
            assert_eq!(song.key, "yt:abc12345678");
        }

        #[test]
        fn an_upload_by_a_channel_gets_the_song_from_its_artist_dash_title() {
            let (music, _) = testserver::once(
                200,
                &song_with_cover("A Thousand Miles", "Vanessa Carlton", ALBUM_ART),
            );
            let s = version_source("http://127.0.0.1:9/never", &music);
            let song = s
                .song_version(
                    "yt:abc12345678",
                    "Vanessa Carlton - A Thousand Miles (Lyrics)",
                    "2000s Chill Vibes",
                )
                .unwrap()
                .unwrap();
            assert_eq!(song.key, "yt:song0000001");
        }

        #[test]
        fn a_live_video_another_song_or_another_artist_has_no_song_version() {
            for (wanted, found_title, found_artist) in [
                (
                    "A Thousand Miles (Live at Paste)",
                    "A Thousand Miles",
                    "Vanessa Carlton",
                ),
                ("A Thousand Miles", "A Thousand Years", "Vanessa Carlton"),
                ("A Thousand Miles", "A Thousand Miles", "Someone Else"),
            ] {
                let (music, _) =
                    testserver::once(200, &song_with_cover(found_title, found_artist, ALBUM_ART));
                let (next, _) =
                    testserver::once(200, &radio_seed("MUSIC_VIDEO_TYPE_UGC", UPLOAD_STILL));
                let s = version_source(&next, &music);
                assert_eq!(
                    version_of(&s, wanted),
                    Ok(None),
                    "{wanted} / {found_title} by {found_artist}"
                );
            }
        }

        #[test]
        fn a_rate_limit_or_no_network_ends_the_search_and_a_broken_answer_moves_on() {
            let (music, _) = testserver::once(429, "{}");
            let s = version_source("http://127.0.0.1:9/never", &music);
            assert_eq!(
                version_of(&s, "A Thousand Miles"),
                Err(SourceError::RateLimited)
            );
            let (music, _) = testserver::once(200, "not json");
            let (next, _) = testserver::once(200, &radio_seed(SONG_TYPE, ALBUM_ART));
            let s = version_source(&next, &music);
            assert_eq!(
                version_of(&s, "A Thousand Miles").unwrap().map(|t| t.key),
                Some("yt:abc12345678".to_string())
            );
            assert!(s.song_version("file:/x.mp3", "T", "A").is_err());
        }

        /// A source whose yt-dlp can never start, so reaching it shows as `ToolMissing`.
        fn source(endpoint: &str) -> YtDlpSource {
            YtDlpSource::new("yt-dlp-that-is-never-started")
                .with_gate(GateConfig::NONE)
                .with_music_endpoint(endpoint)
        }

        #[test]
        fn a_songs_search_lists_the_songs_youtube_music_gives_without_running_yt_dlp() {
            let (url, _) = testserver::once(200, &one_song());
            let items = source(&url).search("neon", SearchFilter::Songs).unwrap();
            assert_eq!(items.len(), 1);
            let SearchItem::Track(t) = &items[0] else {
                panic!("not a track: {items:?}")
            };
            assert_eq!(
                (t.key.as_str(), t.title.as_str(), t.artist.as_str()),
                ("yt:song0000001", "Neon Harbor", "Lowtide")
            );
            assert_eq!(t.duration_ms, Some(225_000));
        }

        #[test]
        fn without_yt_dlp_what_youtube_music_said_is_the_answer() {
            for (status, body) in [(500, "{}"), (403, "{}"), (200, "<html>")] {
                let (url, _) = testserver::once(status, body);
                let r = source(&url).search("neon", SearchFilter::Songs);
                assert!(
                    matches!(&r, Err(e) if !matches!(e, SourceError::ToolMissing(_) | SourceError::Unsupported(_))),
                    "{status} {body}: {r:?}"
                );
            }
            // It listed nothing: no songs, not an error.
            let (url, _) = testserver::once(200, "{}");
            assert_eq!(source(&url).search("neon", SearchFilter::Songs), Ok(vec![]));
        }

        #[test]
        fn a_rate_limit_stops_the_search_instead_of_asking_yt_dlp_as_well() {
            let (url, _) = testserver::once(429, "{}");
            assert_eq!(
                source(&url).search("neon", SearchFilter::Songs),
                Err(SourceError::RateLimited)
            );
        }

        #[test]
        fn an_artist_page_opened_again_soon_is_shown_from_memory_without_a_request() {
            let page = include_str!("testdata/artist-radiohead.json");
            // The first opening asks for the page and then for its top songs' playlist (for their lengths; here it
            // answers nothing usable, and the page is shown without them).
            let (url, request) = testserver::many(&[(200, page), (200, "{}"), (200, page)]);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            let id = "UCr_iyUANcn9OX_yy9piYoLw";
            let first = s.artist(id).unwrap();
            assert!(
                request
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .contains("UCr_iyUANcn9OX_yy9piYoLw")
            );
            assert!(
                request
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .contains("OLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08QdG8")
            );
            assert_eq!(s.artist(id).unwrap(), first);
            assert!(
                request.recv_timeout(Duration::from_millis(200)).is_err(),
                "asked again"
            );
            // A bad id is still refused, cache or not.
            assert!(s.artist("nope").is_err());
        }

        #[test]
        fn a_page_kept_earlier_is_shown_when_youtube_cannot_be_reached_but_not_for_other_failures()
        {
            let cache = PageCache::new(Duration::ZERO, Duration::from_hours(1), 4);
            assert_eq!(
                remembered(&cache, "a", "t", Err(SourceError::Offline)),
                Err(SourceError::Offline),
                "nothing kept: the failure stands"
            );
            assert_eq!(remembered(&cache, "a", "t", Ok(1)), Ok(1));
            assert_eq!(cache.fresh("a"), None, "fresh for no time at all here");
            for e in [
                SourceError::Offline,
                SourceError::RateLimited,
                SourceError::Forbidden,
            ] {
                assert_eq!(remembered(&cache, "a", "t", Err(e)), Ok(1));
            }
            let parse = SourceError::Parse("x".into());
            assert_eq!(remembered(&cache, "a", "t", Err(parse.clone())), Err(parse));
        }

        #[test]
        fn charts_are_kept_for_the_country_asked_and_for_the_one_the_website_picked() {
            let page = include_str!("testdata/charts-us.json");
            let (url, request) = testserver::many(&[(200, page)]);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            let picked = s.charts(None).unwrap();
            assert!(request.try_recv().is_ok());
            assert_eq!(
                s.charts(Some("US")).unwrap(),
                picked,
                "the same page, from memory"
            );
            assert_eq!(s.charts(None).unwrap(), picked);
            assert!(s.charts(Some("usa")).is_err());
        }

        #[test]
        fn a_station_is_asked_of_youtube_music_and_a_bad_id_takes_no_request() {
            let page = include_str!("testdata/station-radiohead.json");
            let (url, request) = testserver::many(&[(200, page)]);
            let s = source("http://127.0.0.1:9/unused").with_next_endpoint(&url);
            assert!(s.station("x y", 5).is_err());
            assert_eq!(s.station("RDEMk8jEIzOyB2trfXZrSEVz_Q", 3).unwrap().len(), 3);
            assert!(request.try_recv().is_ok());
            assert!(matches!(
                source("http://127.0.0.1:9/x")
                    .without_music_search()
                    .station("RDEMx", 3),
                Err(SourceError::Unsupported(_))
            ));
        }

        #[test]
        fn videos_artists_playlists_and_everything_are_asked_of_youtube_music_too() {
            for filter in [
                SearchFilter::All,
                SearchFilter::Videos,
                SearchFilter::Artists,
                SearchFilter::Playlists,
            ] {
                // A tab that lists none of its kind is asked a second time without a filter: two answers.
                let song = one_song();
                let (url, request) = testserver::many(&[(200, &song), (200, &song)]);
                let r = source(&url).search("neon", filter);
                assert!(request.try_recv().is_ok(), "{filter:?} did not ask");
                // The answer holds one song: kept for All and Videos, and for the other two nothing is listed
                // (no yt-dlp here, so that is the answer).
                match filter {
                    SearchFilter::All | SearchFilter::Videos => {
                        assert!(matches!(&r, Ok(v) if v.len() == 1), "{filter:?}: {r:?}");
                    }
                    _ => assert_eq!(r, Ok(vec![]), "{filter:?}"),
                }
            }
            // Albums are asked of YouTube Music's albums tab (the song in the answer is not an album, and yt-dlp is
            // never asked for albums).
            let song = one_song();
            let (url, request) = testserver::many(&[(200, &song), (200, &song)]);
            assert_eq!(
                source(&url).search("neon", SearchFilter::Albums),
                Ok(vec![])
            );
            assert!(request.try_recv().is_ok());
        }

        #[test]
        fn explore_asks_youtube_music_directly_and_needs_music_search_on() {
            let page = r#"{"contents":{"singleColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"content":{"sectionListRenderer":{"contents":[
              {"musicCarouselShelfRenderer":{"header":{"musicCarouselShelfBasicHeaderRenderer":{"title":{"runs":[{"text":"Trending"}]}}},
               "contents":[{"musicResponsiveListItemRenderer":{"flexColumns":[
                 {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Neon Harbor","navigationEndpoint":{"watchEndpoint":{"videoId":"abc12345678"}}}]}}},
                 {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Lowtide","navigationEndpoint":{"browseEndpoint":{"browseId":"UC1"}}}]}}}]}}]}}
            ]}}}}]}}}"#;
            let (url, request) = testserver::once(200, page);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            let shelves = s.explore().unwrap();
            assert_eq!(shelves.len(), 1);
            assert!(request.try_recv().is_ok() || request.recv().is_ok());
            let off = source(&url).without_music_search();
            assert!(matches!(off.explore(), Err(SourceError::Unsupported(_))));
        }

        #[test]
        fn a_refused_argument_does_not_take_a_turn_in_the_gate() {
            // A long quiet gap: if the bad calls ran through the gate, the good one would wait for it.
            let gate = GateConfig {
                min_gap: std::time::Duration::from_secs(3),
                interactive_gap: std::time::Duration::from_secs(3),
                ..GateConfig::NONE
            };
            let (url, _) = testserver::once(200, r#"{"contents":{}}"#);
            let s = YtDlpSource::new("yt-dlp-that-is-never-started")
                .with_gate(gate)
                .with_music_endpoint("http://127.0.0.1:9/unused")
                .with_browse_endpoint(&url);
            assert!(matches!(s.genre("a b"), Err(SourceError::Failed(_))));
            assert!(matches!(
                s.playlist_tracks("a\"b"),
                Err(SourceError::Failed(_))
            ));
            let started = std::time::Instant::now();
            let _ = s.genre("ggMPkpop");
            assert!(
                started.elapsed() < std::time::Duration::from_secs(2),
                "{:?}",
                started.elapsed()
            );
        }

        #[test]
        fn with_the_switch_off_no_search_and_no_explore_makes_a_youtube_music_request() {
            // PYXEE_YTMUSIC_DIRECT=0 ends in `without_music_search()`. Both servers would answer if asked.
            let (search_url, search_request) = testserver::once(200, &one_song());
            let (browse_url, browse_request) = testserver::once(200, "{}");
            let s = source(&search_url)
                .with_browse_endpoint(&browse_url)
                .without_music_search();
            for filter in [
                SearchFilter::All,
                SearchFilter::Songs,
                SearchFilter::Videos,
                SearchFilter::Albums,
                SearchFilter::Artists,
                SearchFilter::Playlists,
            ] {
                let _ = s.search("neon", filter);
            }
            assert!(matches!(s.explore(), Err(SourceError::Unsupported(_))));
            let wait = Duration::from_millis(300);
            assert!(
                search_request.recv_timeout(wait).is_err(),
                "a search request was made"
            );
            assert!(
                browse_request.recv_timeout(wait).is_err(),
                "an Explore request was made"
            );
        }

        #[test]
        fn with_the_switch_on_a_songs_search_still_asks_youtube_music() {
            let (url, request) = testserver::once(200, &one_song());
            let s = source(&url);
            let found = s.search("neon", SearchFilter::Songs).unwrap();
            assert_ne!(found, [] as [SearchItem; 0]);
            assert!(request.recv_timeout(Duration::from_secs(2)).is_ok());
        }

        #[test]
        fn genres_genre_and_playlists_ask_youtube_music_directly_and_need_music_search_on() {
            let button = r#"{"musicNavigationButtonRenderer":{"buttonText":{"runs":[{"text":"K-Pop"}]},"clickCommand":{"browseEndpoint":{"browseId":"FEmusic_moods_and_genres_category","params":"ggMPkpop"}}}}"#;
            let page = format!(
                r#"{{"contents":{{"singleColumnBrowseResultsRenderer":{{"tabs":[{{"tabRenderer":{{"content":{{"sectionListRenderer":{{"contents":[{{"gridRenderer":{{"items":[{button}]}}}}]}}}}}}}}]}}}}}}"#
            );
            let (url, request) = testserver::once(200, &page);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            let genres = s.genres().unwrap();
            assert_eq!(genres.len(), 1);
            assert_eq!(genres[0].title, "K-Pop");
            assert!(request.recv().unwrap().contains("FEmusic_moods_and_genres"));

            let (url, request) = testserver::once(200, r#"{"contents":{}}"#);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            assert!(matches!(s.genre("ggMPkpop"), Err(SourceError::Parse(_))));
            assert!(request.recv().unwrap().contains("ggMPkpop"));

            let (url, request) = testserver::once(200, r#"{"musicShelfRenderer":{"contents":[]}}"#);
            let s = source("http://127.0.0.1:9/unused").with_browse_endpoint(&url);
            assert_eq!(s.playlist_tracks("RDCLAK5uy_a").unwrap(), vec![]);
            assert!(request.recv().unwrap().contains("VLRDCLAK5uy_a"));

            let off = source("http://127.0.0.1:9/unused").without_music_search();
            assert!(matches!(off.genres(), Err(SourceError::Unsupported(_))));
            assert!(matches!(off.genre("x"), Err(SourceError::Unsupported(_))));
            assert!(matches!(
                off.playlist_tracks("x"),
                Err(SourceError::Unsupported(_))
            ));
        }

        #[test]
        fn without_music_search_songs_go_to_yt_dlp_alone() {
            let (url, request) = testserver::once(200, &one_song());
            let s = source(&url).without_music_search();
            assert!(matches!(
                s.search("neon", SearchFilter::Songs),
                Err(SourceError::Unsupported(_))
            ));
            assert!(request.try_recv().is_err());
        }
    }

    // What is tried after what when a song's stream is looked for, with a stand-in yt-dlp that runs here too: a batch
    // file on Windows, a shell script elsewhere. Not on Android, which never runs yt-dlp.
    #[cfg(not(target_os = "android"))]
    mod fallbacks {
        use super::*;
        use crate::ytmusic::testserver;

        const DUMP: &str = r#"{"id":"abc12345678","title":"Neon Harbor","uploader":"Lowtide","duration":200.0,"url":"https://stream.example/a","ext":"m4a","acodec":"mp4a.40.2","abr":129.0}"#;
        const REFUSED: &str =
            "ERROR: [youtube] abc12345678: Video unavailable. This content isn't available";

        /// A stand-in yt-dlp: notes each run (its arguments) in the log, prints `DUMP` for a resolve and `TRACK` for
        /// a search. With `refuse_cookies`, a run that carries a cookie file fails as if that account could not see
        /// the video.
        fn stand_in(name: &str, refuse_cookies: bool) -> (PathBuf, PathBuf) {
            let dir =
                std::env::temp_dir().join(format!("pyxee-stand-in-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let log = dir.join("args.log");
            let _ = std::fs::remove_file(&log);
            #[cfg(windows)]
            let script = {
                let script = dir.join("yt-dlp.cmd");
                let refuse = if refuse_cookies {
                    format!(
                        "echo %* | findstr /C:\"--cookies \" >nul && (echo {REFUSED} 1>&2 & exit /b 1)\r\n"
                    )
                } else {
                    String::new()
                };
                std::fs::write(
                    &script,
                    format!(
                        "@echo off\r\necho run %*>>\"{}\"\r\n{refuse}echo %* | findstr /C:\"watch?v=\" >nul && (echo {DUMP}& exit /b 0)\r\necho {TRACK}\r\n",
                        log.display()
                    ),
                )
                .unwrap();
                script
            };
            #[cfg(unix)]
            let script = {
                use std::os::unix::fs::PermissionsExt;
                let script = dir.join("yt-dlp");
                let refuse = if refuse_cookies {
                    format!(
                        "case \"$*\" in *'--cookies '*) echo \"{REFUSED}\" >&2; exit 1;; esac\n"
                    )
                } else {
                    String::new()
                };
                std::fs::write(
                    &script,
                    format!(
                        "#!/bin/sh\necho \"run $*\" >> '{}'\n{refuse}case \"$*\" in *watch?v=*) printf '%s\\n' '{DUMP}' ;; *) printf '%s\\n' '{TRACK}' ;; esac\n",
                        log.display()
                    ),
                )
                .unwrap();
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
                script
            };
            (script, log)
        }

        fn runs(log: &Path) -> Vec<String> {
            std::fs::read_to_string(log)
                .map_or_else(|_| Vec::new(), |t| t.lines().map(str::to_owned).collect())
        }

        /// A gate whose cooldown is long enough to see: a 429 is remembered for the rest of the test.
        fn cooling() -> GateConfig {
            GateConfig {
                min_gap: Duration::ZERO,
                cooldown: Duration::from_mins(1),
                max_cooldown: Duration::ZERO,
                ..GateConfig::NONE
            }
        }

        fn with_player(script: &Path, endpoint: &str) -> YtDlpSource {
            YtDlpSource::new(script)
                .with_gate(cooling())
                .without_music_search()
                .with_player_endpoint(endpoint)
        }

        #[test]
        fn the_stand_in_answers_a_resolve_and_a_search() {
            let (script, log) = stand_in("plain", false);
            let s = YtDlpSource::new(&script)
                .with_gate(GateConfig::NONE)
                .without_music_search()
                .without_direct_streams();
            assert_eq!(
                s.resolve_stream("yt:abc12345678").unwrap().url,
                "https://stream.example/a"
            );
            assert_eq!(s.search("neon", SearchFilter::Videos).unwrap().len(), 1);
            assert_eq!(runs(&log).len(), 2);
        }

        #[test]
        fn a_bot_check_from_the_player_endpoint_hands_the_song_to_yt_dlp() {
            let bot = r#"{"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Sign in to confirm you’re not a bot"}}"#;
            let (script, log) = stand_in("bot", false);
            let (url, _) = testserver::many(&[(200, bot); 12]);
            let stream = with_player(&script, &url)
                .resolve_stream("yt:abc12345678")
                .unwrap();
            assert_eq!(stream.url, "https://stream.example/a");
            assert_eq!(runs(&log).len(), 1, "yt-dlp resolved it");
        }

        #[test]
        fn a_rate_limited_player_endpoint_still_lets_yt_dlp_try() {
            let (script, log) = stand_in("limited", false);
            let (url, _) = testserver::once(429, "{}");
            let stream = with_player(&script, &url)
                .resolve_stream("yt:abc12345678")
                .unwrap();
            assert_eq!(stream.url, "https://stream.example/a");
            assert_eq!(runs(&log).len(), 1);
        }

        #[test]
        fn an_unreachable_player_endpoint_still_lets_yt_dlp_try() {
            let (script, log) = stand_in("unreachable", false);
            let gone = {
                let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                format!("http://{}/", l.local_addr().unwrap())
            };
            let stream = with_player(&script, &gone)
                .resolve_stream("yt:abc12345678")
                .unwrap();
            assert_eq!(stream.url, "https://stream.example/a");
            assert_eq!(runs(&log).len(), 1);
        }

        #[test]
        fn yt_dlp_is_asked_again_without_cookies_when_the_run_with_them_fails() {
            let (script, log) = stand_in("cookies", true);
            let cookies = log.with_file_name("cookies.txt");
            std::fs::write(&cookies, "# Netscape HTTP Cookie File\n").unwrap();
            let s = YtDlpSource::new(&script)
                .with_gate(GateConfig::NONE)
                .without_music_search()
                .without_direct_streams()
                .with_cookies(Cookies::File(cookies));
            let stream = s.resolve_stream("yt:abc12345678").unwrap();
            assert_eq!(stream.url, "https://stream.example/a");
            let runs = runs(&log);
            assert_eq!(runs.len(), 2, "{runs:?}");
            assert!(runs[0].contains("--cookies "), "{runs:?}");
            assert!(!runs[1].contains("--cookies"), "{runs:?}");
        }

        #[test]
        fn a_rate_limited_youtube_music_search_falls_back_to_the_yt_dlp_search() {
            let (script, log) = stand_in("search-limited", false);
            let (url, _) = testserver::once(429, "{}");
            let s = YtDlpSource::new(&script)
                .with_gate(cooling())
                .without_direct_streams()
                .with_music_endpoint(&url);
            assert_eq!(s.search("neon", SearchFilter::Videos).unwrap().len(), 1);
            assert_eq!(runs(&log).len(), 1);
        }

        #[test]
        fn a_video_no_client_can_play_is_not_handed_to_yt_dlp() {
            let country = r#"{"playabilityStatus":{"status":"UNPLAYABLE","reason":"The uploader has not made this video available in your country"}}"#;
            let (script, log) = stand_in("country", false);
            let (url, _) = testserver::many(&[(200, country); 12]);
            assert!(matches!(
                with_player(&script, &url).resolve_stream("yt:abc12345678"),
                Err(SourceError::Unavailable(_))
            ));
            assert_eq!(runs(&log), Vec::<String>::new());
        }
    }

    // A shell script stands in for yt-dlp (`#!/bin/sh`). Not on Android: there is no `/bin/sh`, and the phone app never
    // runs yt-dlp.
    #[cfg(all(unix, not(target_os = "android")))]
    mod fake_tool {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        /// A stand-in yt-dlp: logs its arguments and prints canned output by request type.
        fn fake(name: &str, body: &str) -> (PathBuf, PathBuf) {
            let dir =
                std::env::temp_dir().join(format!("pyxee-fake-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let log = dir.join("args.log");
            let script = dir.join("yt-dlp");
            std::fs::write(
                &script,
                format!("#!/bin/sh\necho \"$@\" >> '{}'\n{body}\n", log.display()),
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            (script, log)
        }

        /// A source with no pacing, for tests that are not about pacing.
        fn quick(script: &Path) -> YtDlpSource {
            YtDlpSource::new(script)
                .with_gate(GateConfig::NONE)
                .without_music_search()
                .without_direct_streams()
        }

        fn runs_logged(log: &Path) -> usize {
            std::fs::read_to_string(log).map_or(0, |t| t.lines().count())
        }

        #[test]
        fn a_yt_dlp_that_is_found_is_never_started_while_the_switch_is_off() {
            fn said<T: std::fmt::Debug>(r: Result<T, SourceError>) -> String {
                match r {
                    Err(SourceError::Unsupported(m)) => m,
                    other => panic!("expected the switch to refuse, got {other:?}"),
                }
            }
            let (script, log) = fake("switch-off", &canned());
            let switch = ToolSwitch::new(false);
            let s = quick(&script).with_tool_switch(switch.clone());
            assert!(s.tool_installed());
            assert!(!s.tool_available());
            assert!(said(s.search("neon", SearchFilter::Videos)).contains("turned off"));
            assert!(said(s.resolve_stream("yt:abc12345678")).contains("turned off"));
            assert!(said(s.related("yt:abc12345678", 5)).contains("turned off"));
            assert_eq!(runs_logged(&log), 0, "the program was started");
            // On again: the next call runs it, with no restart.
            switch.set(true);
            assert!(s.tool_available());
            assert!(s.search("neon", SearchFilter::Videos).is_ok());
            assert_eq!(runs_logged(&log), 1);
        }

        fn canned() -> String {
            let dump = r#"{"id":"abc12345678","title":"Neon Harbor","uploader":"Lowtide","duration":200.0,"url":"https://stream.example/a","ext":"m4a","acodec":"mp4a.40.2","abr":129.0}"#;
            format!(
                r#"case "$*" in
  *list=RD*) printf '%s\n' '{TRACK}' '{second}' ;;
  *--flat-playlist*) printf '%s\n' '{TRACK}' '{PLAYLIST}' ;;
  *watch?v=*) printf '%s\n' '{dump}' ;;
esac"#,
                second = TRACK
                    .replace("abc12345678", "def12345678")
                    .replace("Neon Harbor", "Paper Planes"),
            )
        }

        #[test]
        fn related_keeps_to_songs_when_the_song_that_plays_is_a_music_video() {
            let entry = |id: &str, title: &str, channel: &str| {
                TRACK
                    .replace("abc12345678", id)
                    .replace("Neon Harbor", title)
                    .replace("Lowtide - Topic", channel)
            };
            let list = |lines: &[String]| {
                let quoted: Vec<String> = lines.iter().map(|l| format!("'{l}'")).collect();
                format!("printf '%s\\n' {}", quoted.join(" "))
            };
            let seed = entry("mv000000001", "Overdose", "Natori");
            let video = entry("vid00000002", "Some Video", "Other");
            let songs: Vec<String> = [
                ("son00000003", "Song A"),
                ("son00000004", "Song B"),
                ("son00000005", "Song C"),
            ]
            .iter()
            .map(|(id, title)| entry(id, title, "Lowtide - Topic"))
            .collect();

            let mut lines = vec![seed.clone(), video.clone()];
            lines.extend(songs.clone());
            let (script, _log) = fake("video-seed", &list(&lines));
            let related = quick(&script).related("yt:mv000000001", 5).unwrap();
            let titles: Vec<&str> = related.iter().map(|t| t.title.as_str()).collect();
            assert_eq!(
                titles,
                ["Song A", "Song B", "Song C"],
                "the video is left out"
            );

            // A mix with hardly any songs is used as it is, so autoplay does not run dry.
            let (script, _log) = fake("video-mix", &list(&[seed, video, songs[0].clone()]));
            let related = quick(&script).related("yt:mv000000001", 5).unwrap();
            assert_eq!(related.len(), 2);
        }

        #[test]
        fn a_bare_songs_list_is_replaced_by_the_video_search_once_and_a_good_one_is_kept() {
            let bare = r#"{"id":"s0000000001","title":"Song"}"#;
            let rich = r#"{"id":"v0000000001","title":"Song","uploader":"Artist","duration":100}"#;
            let body = format!(
                "case \"$*\" in\n  *music.youtube.com*) printf '%s\\n' '{bare}' '{bare}' ;;\n  *) printf '%s\\n' '{rich}' ;;\nesac"
            );
            let (script, log) = fake("bare-songs", &body);
            let s = quick(&script);
            let found = s.search("song", SearchFilter::Songs).unwrap();
            assert_eq!(runs_logged(&log), 2, "one songs run, one video run");
            match &found[..] {
                [SearchItem::Track(t)] => assert_eq!(
                    (t.artist.as_str(), t.duration_ms),
                    ("Artist", Some(100_000))
                ),
                other => panic!("{other:?}"),
            }
            // A songs list that is complete is used as it is: no second run.
            let good = r#"{"id":"s0000000002","title":"Song","uploader":"Artist","duration":100}"#;
            let (script, log) = fake("good-songs", &format!("printf '%s\\n' '{good}'"));
            quick(&script).search("song", SearchFilter::Songs).unwrap();
            assert_eq!(runs_logged(&log), 1);
        }

        #[test]
        fn search_resolve_and_related_drive_the_tool_with_the_right_arguments() {
            let (script, log) = fake("ok", &canned());
            let s = quick(&script);

            let found = s.search("lowtide", SearchFilter::All).unwrap();
            assert_eq!(found.len(), 2);
            let stream = s.resolve_stream("yt:abc12345678").unwrap();
            assert_eq!(
                (stream.url.as_str(), stream.ext.as_str()),
                ("https://stream.example/a", "m4a")
            );
            let related = s.related("yt:abc12345678", 5).unwrap();
            assert_eq!(related.len(), 1, "the seed itself is excluded");
            assert_eq!(related[0].title, "Paper Planes");

            let args = std::fs::read_to_string(log).unwrap();
            assert!(
                args.contains(
                    "--flat-playlist -j --no-warnings --playlist-end 20 ytsearch20:lowtide"
                ),
                "{args}"
            );
            assert!(
                args.contains(&format!(
                    "-f {FORMAT_SELECTOR} -j https://www.youtube.com/watch?v=abc12345678"
                )),
                "{args}"
            );
            assert!(args.contains("list=RDabc12345678"), "{args}");
        }

        /// A source that asks `endpoint` for stream addresses first, with `script` as the fallback.
        fn with_player(script: &Path, endpoint: &str) -> YtDlpSource {
            quick(script).with_player_endpoint(endpoint)
        }

        #[test]
        fn a_player_endpoint_that_gives_nothing_usable_falls_back_to_yt_dlp() {
            use crate::ytmusic::testserver;
            let unplayable =
                r#"{"playabilityStatus":{"status":"ERROR","reason":"Video unavailable"}}"#;
            for (name, status, body) in [
                ("html", 200, "<html>"),
                ("unplayable", 200, unplayable),
                ("refused", 403, "{}"),
            ] {
                let (script, log) = fake(&format!("player-{name}"), &canned());
                let (url, request) = testserver::once(status, body);
                let stream = with_player(&script, &url)
                    .resolve_stream("yt:abc12345678")
                    .unwrap();
                request.try_recv().unwrap();
                assert_eq!(stream.url, "https://stream.example/a", "{name}");
                assert_eq!(runs_logged(&log), 1, "{name}: yt-dlp resolved it");
            }
        }

        #[test]
        fn a_rate_limited_or_unreachable_player_endpoint_still_lets_yt_dlp_resolve_it() {
            use crate::ytmusic::testserver;
            let (script, log) = fake("player-limited", &canned());
            let (url, _) = testserver::once(429, "{}");
            let s = with_player(&script, &url);
            assert_eq!(
                s.resolve_stream("yt:abc12345678").unwrap().url,
                "https://stream.example/a"
            );
            let gone = {
                let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
                format!("http://{}/", l.local_addr().unwrap())
            };
            assert_eq!(
                with_player(&script, &gone)
                    .resolve_stream("yt:abc12345678")
                    .unwrap()
                    .url,
                "https://stream.example/a"
            );
            assert_eq!(runs_logged(&log), 2, "yt-dlp resolved both");
        }

        #[test]
        fn the_player_endpoint_takes_no_turn_in_the_gate_but_a_cooldown_refuses_it() {
            let (limited, log) = fake(
                "player-cooldown",
                "echo 'ERROR: HTTP Error 429: Too Many Requests' >&2; exit 1",
            );
            let gate = GateConfig {
                min_gap: Duration::ZERO,
                cooldown: Duration::from_mins(1),
                max_cooldown: Duration::ZERO,
                ..GateConfig::NONE
            };
            // Nothing listens at this address: if the gate let the request through, the answer would be Offline.
            let s = YtDlpSource::new(&limited)
                .with_gate(gate)
                .with_player_endpoint("http://127.0.0.1:9/never");
            assert_eq!(
                s.search("a", SearchFilter::All),
                Err(SourceError::RateLimited)
            );
            assert_eq!(
                s.resolve_stream("yt:abc12345678"),
                Err(SourceError::RateLimited)
            );
            assert_eq!(runs_logged(&log), 1);
        }

        #[test]
        fn with_a_yt_dlp_present_a_failing_direct_request_falls_to_it() {
            use crate::ytmusic::testserver;
            let (script, log) = fake("present-falls", &canned());
            let (url, _) = testserver::once(500, "{}");
            let s = YtDlpSource::new(&script)
                .with_gate(GateConfig::NONE)
                .with_music_endpoint(&url);
            assert_eq!(s.supported_filters().len(), 6); // YouTube Music answers albums too
            assert!(s.search("neon", SearchFilter::Songs).is_ok());
            assert_eq!(runs_logged(&log), 1);
        }

        #[test]
        fn without_a_yt_dlp_a_stream_the_player_endpoint_cannot_give_is_that_error_and_nothing_starts()
         {
            use crate::ytmusic::testserver;
            let unplayable =
                r#"{"playabilityStatus":{"status":"ERROR","reason":"Video unavailable"}}"#;
            let (url, _) = testserver::once(200, unplayable);
            let s = YtDlpSource::new("a-yt-dlp-that-is-nowhere-on-path")
                .with_gate(GateConfig::NONE)
                .with_player_endpoint(&url);
            let r = s.resolve_stream("yt:abc12345678");
            assert!(
                matches!(&r, Err(e) if !matches!(e, SourceError::ToolMissing(_))),
                "{r:?}"
            );
            // Nothing to ask for it at all: said so.
            let s = YtDlpSource::new("a-yt-dlp-that-is-nowhere-on-path").without_direct_streams();
            assert!(matches!(
                s.resolve_stream("yt:abc12345678"),
                Err(SourceError::Unsupported(_))
            ));
        }

        #[test]
        fn without_direct_streams_yt_dlp_resolves_alone() {
            let (script, log) = fake("player-off", &canned());
            // Would answer Offline if it were asked: nothing listens there.
            let s = with_player(&script, "http://127.0.0.1:9/never").without_direct_streams();
            let stream = s.resolve_stream("yt:abc12345678").unwrap();
            assert_eq!(stream.url, "https://stream.example/a");
            assert_eq!(runs_logged(&log), 1);
        }

        const RADIO_ANSWER: &str = r#"{"contents":{"playlistPanelRenderer":{"contents":[
            {"playlistPanelVideoRenderer":{"videoId":"abc12345678","title":{"runs":[{"text":"Seed"}]},
             "navigationEndpoint":{"watchEndpoint":{"watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":"MUSIC_VIDEO_TYPE_ATV"}}}}}},
            {"playlistPanelVideoRenderer":{"videoId":"next0000001","title":{"runs":[{"text":"Next Song"}]},
             "longBylineText":{"runs":[{"text":"Some Band"}]},"lengthText":{"runs":[{"text":"3:10"}]},
             "navigationEndpoint":{"watchEndpoint":{"watchEndpointMusicSupportedConfigs":{"watchEndpointMusicConfig":{"musicVideoType":"MUSIC_VIDEO_TYPE_ATV"}}}}}}
        ]}}}"#;

        #[test]
        fn the_songs_that_follow_a_song_come_from_youtube_music_without_a_yt_dlp_run() {
            use crate::ytmusic::testserver;
            let (script, log) = fake("radio-direct", &canned());
            let (url, _) = testserver::once(200, RADIO_ANSWER);
            let found = quick(&script)
                .with_next_endpoint(url)
                .related("yt:abc12345678", 5)
                .unwrap();
            assert_eq!(found.len(), 1, "the seed itself is excluded");
            assert_eq!(
                (
                    found[0].key.as_str(),
                    found[0].title.as_str(),
                    found[0].artist.as_str()
                ),
                ("yt:next0000001", "Next Song", "Some Band")
            );
            assert_eq!(found[0].duration_ms, Some(190_000));
            assert_eq!(runs_logged(&log), 0, "yt-dlp was started");
        }

        #[test]
        fn a_radio_that_gives_nothing_usable_or_is_rate_limited_falls_back_to_yt_dlp() {
            use crate::ytmusic::testserver;
            for (name, status, body) in [
                ("garbage", 200, "<html>"),
                ("empty", 200, "{}"),
                ("refused", 500, "{}"),
                ("limited", 429, "{}"),
            ] {
                let (script, log) = fake(&format!("radio-{name}"), &canned());
                let (url, _) = testserver::once(status, body);
                let found = quick(&script)
                    .with_next_endpoint(url)
                    .related("yt:abc12345678", 5)
                    .unwrap();
                assert_eq!(found.len(), 1, "{name}");
                assert_eq!(found[0].title, "Paper Planes", "{name}: yt-dlp's mix");
                assert_eq!(runs_logged(&log), 1, "{name}");
            }
        }

        #[test]
        fn tool_failures_become_clear_errors() {
            let (limited, _) = fake(
                "429",
                "echo 'ERROR: HTTP Error 429: Too Many Requests' >&2; exit 1",
            );
            assert_eq!(
                YtDlpSource::new(&limited).search("x", SearchFilter::All),
                Err(SourceError::RateLimited)
            );
            let (gone, _) = fake("gone", "echo 'ERROR: Video unavailable' >&2; exit 1");
            assert!(matches!(
                YtDlpSource::new(&gone)
                    .without_direct_streams()
                    .resolve_stream("yt:abc"),
                Err(SourceError::Unavailable(_))
            ));
        }

        #[test]
        fn a_hung_tool_is_stopped_and_counts_as_unreachable_not_as_a_bad_song() {
            let (slow, _) = fake("slow", "sleep 10");
            let s = YtDlpSource::new(&slow).with_timeout(Duration::from_millis(300));
            let t = Instant::now();
            assert_eq!(
                s.search("x", SearchFilter::All),
                Err(SourceError::Offline),
                "transient: the player stays on the song"
            );
            assert!(t.elapsed() < Duration::from_secs(3));
        }

        #[test]
        fn after_a_rate_limit_later_calls_are_refused_without_starting_the_tool() {
            let (limited, log) = fake(
                "cooldown",
                "echo 'ERROR: HTTP Error 429: Too Many Requests' >&2; exit 1",
            );
            let gate = GateConfig {
                min_gap: Duration::ZERO,
                cooldown: Duration::from_mins(1),
                max_cooldown: Duration::ZERO,
                ..GateConfig::NONE
            };
            let s = YtDlpSource::new(&limited)
                .with_gate(gate)
                .without_direct_streams();
            assert_eq!(
                s.search("a", SearchFilter::All),
                Err(SourceError::RateLimited)
            );
            assert_eq!(runs_logged(&log), 1);
            let t = Instant::now();
            // Every kind of call is refused, instantly, and none of them starts yt-dlp.
            assert_eq!(
                s.search("b", SearchFilter::Songs),
                Err(SourceError::RateLimited)
            );
            assert_eq!(s.resolve_stream("yt:abc"), Err(SourceError::RateLimited));
            assert_eq!(s.related("yt:abc", 5), Err(SourceError::RateLimited));
            assert!(t.elapsed() < Duration::from_secs(1));
            assert_eq!(runs_logged(&log), 1, "a retry storm reached the tool");
        }

        #[test]
        fn the_tool_is_used_again_once_the_cooldown_is_over() {
            // Rate limited on its first run (the wrapper has logged one line by then), fine after.
            let (flaky, log) = fake(
                "recover",
                &format!(
                    "if [ \"$(wc -l < \"$(dirname \"$0\")/args.log\")\" -le 1 ]; then\n  echo 'ERROR: HTTP Error 429: Too Many Requests' >&2; exit 1\nfi\nprintf '%s\\n' '{TRACK}'"
                ),
            );
            let gate = GateConfig {
                min_gap: Duration::ZERO,
                cooldown: Duration::from_millis(60),
                max_cooldown: Duration::ZERO,
                ..GateConfig::NONE
            };
            let s = YtDlpSource::new(&flaky).with_gate(gate);
            assert_eq!(
                s.search("a", SearchFilter::All),
                Err(SourceError::RateLimited)
            );
            std::thread::sleep(Duration::from_millis(120));
            assert_eq!(s.search("a", SearchFilter::All).unwrap().len(), 1);
            assert_eq!(runs_logged(&log), 2);
        }

        #[test]
        fn simultaneous_calls_run_the_tool_one_at_a_time() {
            // The stand-in records when it starts and ends; overlapping runs would interleave.
            let (slow, log) = fake("serial", "");
            let order = log.with_file_name("order.log");
            let body = format!(
                "echo start >> '{o}'\nsleep 0.04\necho end >> '{o}'\nprintf '%s\\n' '{TRACK}'",
                o = order.display()
            );
            let script = std::fs::read_to_string(&slow).unwrap();
            std::fs::write(&slow, format!("{script}{body}\n")).unwrap();
            let _ = std::fs::remove_file(&order);
            let s = std::sync::Arc::new(quick(&slow));
            let handles: Vec<_> = (0..5)
                .map(|i| {
                    let s = s.clone();
                    std::thread::spawn(move || s.search(&format!("q{i}"), SearchFilter::All))
                })
                .collect();
            for h in handles {
                assert_eq!(h.join().unwrap().unwrap().len(), 1);
            }
            let seen: Vec<String> = std::fs::read_to_string(&order)
                .unwrap()
                .lines()
                .map(str::to_string)
                .collect();
            let expected: Vec<String> = (0..5)
                .flat_map(|_| ["start".to_string(), "end".to_string()])
                .collect();
            assert_eq!(seen, expected, "yt-dlp runs overlapped");
        }

        #[test]
        fn cookies_reach_every_kind_of_call_and_are_absent_by_default() {
            let (script, log) = fake("cookies", &canned());
            let file = log.with_file_name("cookies.txt");
            std::fs::write(&file, "# Netscape HTTP Cookie File\n").unwrap();
            let s = quick(&script).with_cookies(Cookies::File(file.clone()));
            s.search("x", SearchFilter::All).unwrap();
            s.resolve_stream("yt:abc12345678").unwrap();
            s.related("yt:abc12345678", 3).unwrap();
            let lines: Vec<String> = std::fs::read_to_string(&log)
                .unwrap()
                .lines()
                .map(str::to_string)
                .collect();
            assert_eq!(lines.len(), 3);
            let want = format!("--ignore-config --cookies {}", file.display());
            assert!(lines.iter().all(|l| l.starts_with(&want)), "{lines:#?}");

            let (script, log) = fake("nocookies", &canned());
            quick(&script).search("x", SearchFilter::All).unwrap();
            let plain = std::fs::read_to_string(log).unwrap();
            assert!(!plain.contains("cookies"));
            assert!(plain.starts_with("--ignore-config "), "{plain}");

            let (script, log) = fake("browser", &canned());
            quick(&script)
                .with_cookies(Cookies::Browser("firefox:default".into()))
                .search("x", SearchFilter::All)
                .unwrap();
            assert!(
                std::fs::read_to_string(log)
                    .unwrap()
                    .starts_with("--ignore-config --cookies-from-browser firefox:default ")
            );
        }

        #[test]
        fn the_cache_folder_follows_ignore_config_and_never_defaults_to_the_profile_when_set() {
            let run = |name: &str, dir: Option<PathBuf>| {
                let (script, log) = fake(name, &canned());
                quick(&script)
                    .with_cache_dir(dir)
                    .search("x", SearchFilter::All)
                    .unwrap();
                std::fs::read_to_string(log).unwrap()
            };
            let dir = std::env::temp_dir().join("pyxee-yt-cache");
            let with = run("cachedir", Some(dir.clone()));
            let want = format!("--ignore-config --cache-dir {} ", dir.display());
            assert!(with.starts_with(&want), "{with}");
            let none = run("cacheoff", None);
            assert!(
                none.starts_with("--ignore-config --no-cache-dir "),
                "{none}"
            );
            assert!(!none.contains("--cache-dir"), "{none}");
        }

        #[test]
        fn the_js_runtime_follows_ignore_config_and_comes_before_cookies() {
            let run = |name: &str, rt: JsRuntime, cookies: Cookies| {
                let (script, log) = fake(name, &canned());
                quick(&script)
                    .with_js_runtime(rt)
                    .with_cookies(cookies)
                    .search("x", SearchFilter::All)
                    .unwrap();
                std::fs::read_to_string(log).unwrap()
            };
            let deno = run("jsdeno", JsRuntime::On("deno".into()), Cookies::None);
            assert!(
                deno.starts_with("--ignore-config --js-runtimes deno "),
                "{deno}"
            );
            let node = run("jsnode", JsRuntime::On("node".into()), Cookies::None);
            assert!(
                node.starts_with("--ignore-config --js-runtimes node "),
                "{node}"
            );
            let over = run(
                "jsover",
                JsRuntime::On("node:/opt/node/bin".into()),
                Cookies::Browser("firefox".into()),
            );
            assert!(
                over.starts_with("--ignore-config --js-runtimes node:/opt/node/bin --cookies-from-browser firefox "),
                "{over}"
            );
            let none = run("jsnone", JsRuntime::Off, Cookies::None);
            assert!(none.starts_with("--ignore-config "), "{none}");
            assert!(
                !none.contains("js-runtimes"),
                "no runtime found: nothing is added, {none}"
            );
        }

        #[test]
        fn partial_playlists_still_return_what_was_found() {
            let (partial, _) = fake(
                "partial",
                &format!("printf '%s\\n' '{TRACK}'; echo 'ERROR: Video unavailable' >&2; exit 1"),
            );
            assert_eq!(
                YtDlpSource::new(&partial)
                    .search("x", SearchFilter::All)
                    .unwrap()
                    .len(),
                1
            );
        }
    }

    #[test]
    fn the_updaters_copy_is_used_only_while_it_exists() {
        let dir = std::env::temp_dir().join(format!("pyxee-ytdlp-pref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let managed = dir.join("yt-dlp.exe");
        let src = YtDlpSource::new("installed/yt-dlp.exe").with_preferred(&managed);
        assert_eq!(src.current_path(), Path::new("installed/yt-dlp.exe"));
        std::fs::write(&managed, b"MZ").unwrap();
        assert_eq!(src.current_path(), managed.as_path());
        std::fs::remove_file(&managed).unwrap();
        assert_eq!(src.current_path(), Path::new("installed/yt-dlp.exe"));
        assert_eq!(
            YtDlpSource::new("a").current_path(),
            Path::new("a"),
            "no preferred copy configured"
        );
    }
}

#[cfg(test)]
mod speed_tests {
    use super::*;

    fn item(n: &str) -> SearchItem {
        SearchItem::Track(crate::TrackInfo {
            key: format!("yt:{n}"),
            title: n.to_string(),
            artist: "Artist".into(),
            duration_ms: Some(1000),
            thumbnail: None,
            album: None,
        })
    }

    #[test]
    fn the_same_search_is_answered_from_the_cache_and_an_empty_answer_is_not_kept() {
        let s = YtDlpSource::new("yt-dlp-that-is-never-started");
        let key = ("low tide".to_string(), "Songs".to_string());
        assert!(s.cached_search(&key).is_none());
        s.store_search(key.clone(), &[]);
        assert!(
            s.cached_search(&key).is_none(),
            "empty answers are not cached"
        );
        s.store_search(key.clone(), &[item("a"), item("b")]);
        assert_eq!(s.cached_search(&key).map(|v| v.len()), Some(2));
        let other = ("low tide".to_string(), "Videos".to_string());
        assert!(
            s.cached_search(&other).is_none(),
            "another filter is another search"
        );
    }

    #[test]
    fn the_cache_never_holds_more_than_its_limit() {
        let s = YtDlpSource::new("yt-dlp-that-is-never-started");
        for i in 0..(SEARCH_CACHE_MAX + 10) {
            s.store_search((format!("q{i}"), "All".into()), &[item("x")]);
        }
        let n = s.search_cache.lock().unwrap().len();
        assert_eq!(n, SEARCH_CACHE_MAX);
    }

    #[test]
    fn a_bare_songs_page_is_skipped_afterwards() {
        let s = YtDlpSource::new("yt-dlp-that-is-never-started");
        assert!(!s.songs_page_is_bare());
        s.note_songs_page_bare();
        assert!(s.songs_page_is_bare());
    }
}
