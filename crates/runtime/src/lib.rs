//! Pyxee's runtime: the player, the audio engine and its thread, the library, the session, the offline cache and the
//! measuring of songs, put together and driven, with no UI toolkit in sight.
//!
//! Both apps run on it. The desktop app (`pyxee-app`, Tauri) and the Android app (`pyxee-android`, through its FFI
//! crate) each build a [`Config`], call [`start`], and attach a [`Ui`] that receives typed [`UiEvent`]s as they happen.
//! A CI check keeps this crate free of any `tauri*` dependency (`scripts/check_tauri_free.py`).

pub mod albums;
pub mod analyzer;
pub mod api;
pub mod artists;
pub mod audio_cache;
pub mod covers;
pub mod dto;
pub mod engine;

/// Starts a thread with a name, which traces, `top -H` and crash reports show. Linux keeps 15 bytes of it, so names stay
/// that short; and a Rust thread without one takes its creator's (on Android, `DefaultDispatch`), hiding the engine.
/// Failing to start a thread means the system is out of resources: as with `thread::spawn`, that panics, naming it.
pub(crate) fn spawn_named<F, T>(name: &'static str, f: F) -> std::thread::JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    debug_assert!(
        name.len() <= 15,
        "thread name {name} is longer than Linux keeps"
    );
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .unwrap_or_else(|e| panic!("cannot start the {name} thread: {e}"))
}

#[cfg(test)]
mod engine_tests;
pub mod lastfm;
pub mod leveling;
pub mod library_backup;
pub mod library_service;
pub mod list_import;
pub mod logging;
pub mod lyrics;
pub mod offline;
pub mod quality;
pub mod recorder;
pub mod runner;
pub mod session;
pub mod sim;
pub mod sponsor;
pub mod state;

pub use state::{AppState, NoUi, Ui, UiEvent, emit_library, now_ms, publish, with_library};

use pyxee_core::Player;
use pyxee_sources::jsruntime::JsRuntime;
use pyxee_sources::local::LocalSource;
use pyxee_sources::ytdlp::{Cookies, ToolSwitch, YtDlpSource};
use pyxee_sources::{CompositeSource, MusicSource, innertube, ytmusic};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

/// Developer tools: the simulated engine with demo tracks (`PYXEE_SIM`), the performance log (`PYXEE_PERF`) and the
/// seek-bar fill modes. On in every debug build; a release build has none of them unless built with `dev-tools`.
pub const DEV_TOOLS: bool = cfg!(any(debug_assertions, feature = "dev-tools"));

/// Where a running Pyxee keeps its files, and the parts each platform supplies.
pub struct Config {
    /// The data folder (`library.db`, `session.json`, the logs). `None` runs from memory alone.
    pub data_dir: Option<PathBuf>,
    /// Songs kept for playing offline (can take gigabytes: a cache folder, not the data folder).
    pub audio_dir: Option<PathBuf>,
    /// Lyrics looked up while songs are kept.
    pub lyrics_dir: Option<PathBuf>,
    /// What was measured about songs (loudness, where they start and end).
    pub analysis_dir: Option<PathBuf>,
    /// What the platform found about its data folder before logging could start (written to the log first).
    pub notes: Vec<pyxee_shell::datadir::Note>,
    /// Where songs and searches come from (see [`music_source`]).
    pub source: Arc<dyn MusicSource>,
    /// The switch the source's yt-dlp obeys (stays off where yt-dlp cannot run).
    pub ytdlp: ToolSwitch,
    /// The UI attached at start ([`NoUi`] when there is none yet).
    pub ui: Arc<dyn Ui>,
    /// The log level when `PYXEE_LOG` sets none: how a platform without environment variables (Android) turns the log
    /// on. `None` keeps it off, as in every release build.
    pub log_level: Option<String>,
}

/// The music source: `YouTube` and `YouTube` Music asked directly, yt-dlp (`remote`, only while its switch is on) as the
/// fallback, and the files on this device. Developer builds can change it with `PYXEE_*` variables (read here).
pub fn music_source(
    remote: YtDlpSource,
    switch: &ToolSwitch,
    ytdlp_cache: Option<PathBuf>,
) -> Arc<dyn MusicSource> {
    let mut remote = remote
        .with_tool_switch(switch.clone())
        .with_cookies(Cookies::from_env())
        .with_cache_dir(ytdlp_cache)
        .with_js_runtime(JsRuntime::from_env());
    // `PYXEE_YTMUSIC_DIRECT=0` keeps Pyxee from asking YouTube Music's own API (songs search, Explore).
    if !ytmusic::direct_requests_allowed_from_env() {
        log::info!("YouTube Music direct requests are off (PYXEE_YTMUSIC_DIRECT)");
        remote = remote.without_music_search();
    }
    // `PYXEE_DIRECT_STREAMS=0`: every song's stream address is found by yt-dlp alone.
    if !innertube::direct_streams_allowed_from_env() {
        log::info!(
            "direct stream requests are off (PYXEE_DIRECT_STREAMS): yt-dlp resolves every song"
        );
        remote = remote.without_direct_streams();
    }
    // Search-box suggestions ask Google for completions of what is being typed, so they are off unless a developer
    // build turns them on with `PYXEE_SUGGESTIONS=1`.
    if !ytmusic::suggestions_allowed_from_env() {
        log::info!(
            "search suggestions are off (the default; PYXEE_SUGGESTIONS=1 turns them on in a developer build)"
        );
        remote = remote.without_suggestions();
    }
    Arc::new(CompositeSource {
        remote,
        local: LocalSource,
    })
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

/// Starts Pyxee: logging, the session and library from the data folder, the offline cache, the engine thread and the
/// session writer. Returns the state every command goes through. Call once per process.
pub fn start(config: Config) -> Arc<AppState> {
    let data_dir = config.data_dir;
    // Before anything is written: a data folder made now is for its owner alone (an existing one is left as it is).
    if let Some(dir) = &data_dir {
        let _ = pyxee_shell::datadir::create_private(dir);
        config.source.persist_stream_data(dir);
    }
    // Logging first, so everything that follows (and every panic) is recorded.
    let log_dir = data_dir
        .as_ref()
        .map_or_else(|| std::env::temp_dir().join("pyxee"), |d| d.join("logs"));
    let (log, log_error) = logging::init(&log_dir, config.log_level.as_deref());
    if let Some(e) = &log_error {
        eprintln!("{e}");
    }
    for note in &config.notes {
        if note.warn {
            log::warn!("data folder: {}", note.text);
        } else {
            log::info!("data folder: {}", note.text);
        }
    }
    // Leftovers of a save that a crash or a power cut cut short (nothing is saving yet, so none is in use).
    if let Some(dir) = &data_dir {
        let swept = pyxee_shell::atomic::sweep_stale(dir);
        if swept > 0 {
            log::info!("removed {swept} leftover temporary file(s) from the data folder");
        }
    }
    let session_path = data_dir.as_ref().map(|d| d.join("session.json"));
    let player = session_path
        .as_deref()
        .and_then(session::load)
        .map_or_else(|| Player::new(seed()), Player::restore);
    let library = library_service::LibraryService::open_or_memory(
        data_dir.as_ref().map(|d| d.join("library.db")).as_deref(),
    );
    let audio_cache = Arc::new(
        audio_cache::AudioCache::open(
            config.audio_dir,
            data_dir.as_ref().map(|d| d.join("audio-cache.json")),
        )
        .with_lyrics(config.lyrics_dir),
    );
    let analyzer = analyzer::Analyzer::new(config.analysis_dir);
    // The lists kept offline, whose songs are downloaded in the background into the cache above.
    let offline = Arc::new(offline::Offline::load(
        data_dir.as_ref().map(|d| d.join("offline-lists.json")),
    ));
    let (tx, rx) = mpsc::channel();
    let save_signal = Arc::new(session::SaveSignal::default());
    let state = Arc::new(AppState::new(state::Parts {
        log,
        log_error,
        ytdlp: config.ytdlp,
        library,
        source: config.source,
        player,
        audio_cache,
        analyzer,
        offline,
        engine: tx,
        session_path,
        save_signal: Arc::clone(&save_signal),
        ui: config.ui,
    }));
    runner::spawn(Arc::clone(&state), rx);
    offline::spawn(&state);
    // The session is written here, off the thread that reports playback; a burst of requests (every pause, skip and
    // seek asks) becomes one write a moment later. Quitting saves on its own thread.
    {
        let state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("pyxee-session".into())
            .spawn(move || {
                loop {
                    if save_signal.wait(std::time::Duration::from_hours(1)) {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        state.save_session();
                    }
                }
            })
            .ok();
    }
    state
}
