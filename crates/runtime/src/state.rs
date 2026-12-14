//! The shared state of a running Pyxee, and the one place that turns player changes into UI events and engine work.
//!
//! Nothing here knows which UI is attached: the desktop's Tauri window and the Android app both implement [`Ui`] and
//! get the same typed [`UiEvent`]s, pushed as they happen (the UI never polls the player).

use crate::analyzer::Analyzer;
use crate::audio_cache::AudioCache;
use crate::dto::{
    LibrarySnapshotDto, NoticeDto, OfflineDto, PlayerStateDto, PositionDto, ProgressDto,
    QualityDto, ShapeDto, state_dto,
};
use crate::library_service::LibraryService;
use crate::session;
use pyxee_core::{Effect, EngineEvent, Player};
use pyxee_sources::MusicSource;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

pub const STATE_EVENT: &str = "player-state";
/// Carries only `seq` and the position while nothing else about the player changed (see `publish`).
pub const POSITION_EVENT: &str = "player-position";
pub const LIBRARY_EVENT: &str = "library-changed";
pub const NOTICE_EVENT: &str = "notice";
/// What audio a song's stream carries ("Opus · 139 kbps"), sent once its stream is open.
pub const QUALITY_EVENT: &str = "stream-quality";
/// The loudness shape of a queue entry's song, for the seek line, sent once it is open and measured.
pub const SHAPE_EVENT: &str = "song-shape";
/// How far keeping the chosen lists offline is (see `offline`).
pub const OFFLINE_EVENT: &str = "offline-changed";
/// How far Refresh covers is: songs checked of all.
pub const COVER_PROGRESS_EVENT: &str = "cover-progress";

/// What the runtime tells the UI, as it happens.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    /// The whole player: queue, current entry, transport, position. Sent when anything but the position changed.
    State(PlayerStateDto),
    /// Only the position moved (and `seq`): the queue does not travel again.
    Position(PositionDto),
    /// The library (likes, playlists, history counts) changed.
    Library(LibrarySnapshotDto),
    /// Something the listener should be told that is not part of the player state.
    Notice(NoticeDto),
    /// What audio a queue entry's stream carries.
    Quality(QualityDto),
    /// The loudness shape of a queue entry's song.
    Shape(ShapeDto),
    /// The lists kept offline, and how many of their songs are on this device.
    Offline(OfflineDto),
    /// How far Refresh covers is.
    CoverProgress(ProgressDto),
}

impl UiEvent {
    /// The event's name on the desktop's event bus (the UI listens by these names).
    pub fn name(&self) -> &'static str {
        match self {
            Self::State(_) => STATE_EVENT,
            Self::Position(_) => POSITION_EVENT,
            Self::Library(_) => LIBRARY_EVENT,
            Self::Notice(_) => NOTICE_EVENT,
            Self::Quality(_) => QUALITY_EVENT,
            Self::Shape(_) => SHAPE_EVENT,
            Self::Offline(_) => OFFLINE_EVENT,
            Self::CoverProgress(_) => COVER_PROGRESS_EVENT,
        }
    }

    /// Whether a UI that is asleep (a hidden window's page) may skip it and read the state again when it wakes. The
    /// rest are one-off messages that would be lost.
    pub fn skippable_while_asleep(&self) -> bool {
        matches!(
            self,
            Self::State(_) | Self::Position(_) | Self::Library(_) | Self::Offline(_)
        )
    }
}

/// The UI attached to the runtime, and the system integration that follows the player (the desktop's tray and media
/// keys, Android's media session). Called from the runtime's threads, never with the player locked.
pub trait Ui: Send + Sync + 'static {
    /// Delivers an event to the UI. Must not block on the UI thread.
    fn emit(&self, event: UiEvent);
    /// After every published state, before the UI hears of it: for the system's media controls.
    fn on_state(&self, _state: &PlayerStateDto) {}
    /// Every engine event, after the player took it in (toasts on a song change, scrobbling).
    fn on_engine_event(&self, _event: &EngineEvent) {}
    /// The output device chosen in the settings (the system's id for it); `None` follows the system default.
    fn chosen_output(&self) -> Option<String> {
        None
    }
}

/// A UI that hears nothing: tests, and the time before the real one attaches.
pub struct NoUi;
impl Ui for NoUi {
    fn emit(&self, _event: UiEvent) {}
}

pub struct AppState {
    pub log: crate::logging::LogInfo,
    pub log_error: Option<String>,
    pub volume: pyxee_audio::pipeline::Volume,
    /// Seconds one song fades into the next (0 = off), read by the audio engine.
    pub crossfade: pyxee_audio::pipeline::Crossfade,
    /// Whether loud songs are turned down to a common level, read by the audio engine.
    pub leveling: crate::leveling::Leveling,
    /// Whether the next song may be downloaded and songs measured ahead of time: not on a metered connection unless
    /// the listener allowed it (see `pyxee_shell::fetch_ahead`). Read by the audio engine.
    pub fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead,
    /// Whether a yt-dlp that is found may be run (Settings > Updates > Use yt-dlp), read by the music source. Off until
    /// the UI says otherwise, so a yt-dlp left over from an older install is never started on its own. Stays off where
    /// yt-dlp cannot run (Android).
    pub ytdlp: pyxee_sources::ytdlp::ToolSwitch,
    /// The equalizer settings, shared with the audio callback (see `pyxee_audio::eq`).
    pub eq: pyxee_audio::eq::EqControl,
    /// Tempo and pitch, shared with the audio callback (see `pyxee_audio::tune`).
    pub tune: pyxee_audio::tune::TuneControl,
    /// Which parts of a song are stepped over, and the ranges found (see `sponsor`), read by the audio engine.
    pub sponsorblock: crate::sponsor::SponsorBlock,
    pub library: Mutex<LibraryService>,
    pub source: Arc<dyn MusicSource>,
    pub player: Mutex<Player>,
    /// Songs kept after they play, and the lyrics looked up meanwhile.
    pub audio_cache: Arc<AudioCache>,
    /// Lyrics looked up this session, and how long to leave the lyrics service alone.
    pub lyrics: crate::lyrics::LyricsMemory,
    /// What was measured about songs (loudness, where they start and end), so each is measured once.
    pub analyzer: Arc<Analyzer>,
    /// The lists kept offline, whose songs are downloaded in the background into `audio_cache`.
    pub offline: Arc<crate::offline::Offline>,
    /// A backup chosen for a restore and waiting for a yes, and the library a restore replaced (for Undo).
    pub backup: crate::library_backup::BackupState,
    /// Number of the last state published; only changed while `player` is locked.
    pub seq: AtomicU64,
    /// The last state published, with `seq` and the position zeroed: what a new state is compared with to see whether
    /// only the position moved. Only changed while `player` is locked.
    pub last_published: Mutex<Option<PlayerStateDto>>,
    pub engine: Mutex<Sender<Effect>>,
    pub session_path: Option<PathBuf>,
    /// The bytes of the session file as last written, so an unchanged session is not written again.
    pub last_saved: Mutex<Vec<u8>>,
    /// Wakes the thread that writes the session (see `request_save`).
    pub save_signal: Arc<session::SaveSignal>,
    /// Where events go. Replaced when a UI attaches or leaves (Android's activity comes and goes; the service and this
    /// state stay).
    ui: Mutex<Arc<dyn Ui>>,
}

impl AppState {
    /// The player, locked. A panic on some thread while it held the lock poisons the mutex; refusing the lock after
    /// that made every command a silent no-op, so the lock is taken anyway: the player is plain data, and a half-applied
    /// change is better than a window that no longer answers. (The panic itself is logged by the panic hook.)
    pub fn player(&self) -> MutexGuard<'_, Player> {
        self.player.lock().unwrap_or_else(|poisoned| {
            log::error!("the player state was poisoned by a panic; carrying on with it");
            poisoned.into_inner()
        })
    }

    /// The UI attached now.
    pub fn ui(&self) -> Arc<dyn Ui> {
        Arc::clone(
            &self
                .ui
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Attaches another UI (or [`NoUi`] when the last one left). The new one should read the state once
    /// ([`state_dto`] of [`AppState::player`]); from then on it hears every change.
    pub fn set_ui(&self, ui: Arc<dyn Ui>) {
        *self
            .ui
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ui;
    }

    /// Sends an event to the UI attached now.
    pub fn emit(&self, event: UiEvent) {
        self.ui().emit(event);
    }

    /// Asks for the session to be saved soon, by the writer thread: nothing here waits for the disk, which is what
    /// the thread that reports playback must not do (a write and flush can take a long time while an antivirus
    /// scans it). Use `save_session` where it has to be on disk when the call returns (quitting).
    pub fn request_save(&self) {
        self.save_signal.request();
    }

    /// Saves the session now, on this thread.
    pub fn save_session(&self) {
        let Some(path) = &self.session_path else {
            return;
        };
        // Held from before the player is read: two savers at once (the writer thread and quitting) must write in the
        // order they looked, or the older state could be the one that stays on disk.
        let Ok(mut last) = self.last_saved.lock() else {
            return;
        };
        let persisted = self.player().persisted();
        if let Err(e) = session::save_if_changed(path, &persisted, &mut last) {
            log::warn!("could not save session: {e}");
        }
    }

    /// The state as the UI sees it now, numbered like the last one published.
    pub fn snapshot(&self) -> PlayerStateDto {
        let p = self.player();
        let mut dto = state_dto(&p);
        dto.seq = self.seq.load(Ordering::SeqCst);
        dto
    }
}

/// The parts of [`AppState`] that each platform decides; the rest start from their defaults.
pub struct Parts {
    pub log: crate::logging::LogInfo,
    pub log_error: Option<String>,
    pub ytdlp: pyxee_sources::ytdlp::ToolSwitch,
    pub library: LibraryService,
    pub source: Arc<dyn MusicSource>,
    pub player: Player,
    pub audio_cache: Arc<AudioCache>,
    pub analyzer: Arc<Analyzer>,
    pub offline: Arc<crate::offline::Offline>,
    pub engine: Sender<Effect>,
    pub session_path: Option<PathBuf>,
    pub save_signal: Arc<session::SaveSignal>,
    pub ui: Arc<dyn Ui>,
}

impl AppState {
    pub fn new(parts: Parts) -> Self {
        Self {
            log: parts.log,
            log_error: parts.log_error,
            volume: pyxee_audio::pipeline::Volume::default(),
            crossfade: pyxee_audio::pipeline::Crossfade::default(),
            leveling: crate::leveling::Leveling::default(),
            fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead::for_platform(cfg!(
                target_os = "android"
            )),
            ytdlp: parts.ytdlp,
            eq: pyxee_audio::eq::EqControl::default(),
            tune: pyxee_audio::tune::TuneControl::default(),
            sponsorblock: crate::sponsor::SponsorBlock::default(),
            library: Mutex::new(parts.library),
            source: parts.source,
            player: Mutex::new(parts.player),
            audio_cache: parts.audio_cache,
            lyrics: crate::lyrics::LyricsMemory::default(),
            analyzer: parts.analyzer,
            offline: parts.offline,
            backup: crate::library_backup::BackupState::default(),
            seq: AtomicU64::new(0),
            last_published: Mutex::new(None),
            engine: Mutex::new(parts.engine),
            session_path: parts.session_path,
            last_saved: Mutex::new(Vec::new()),
            save_signal: parts.save_signal,
            ui: Mutex::new(parts.ui),
        }
    }
}

/// Runs `f` against the player, forwards the resulting effects to the engine (or saves the
/// session for `Persist`), and pushes the new state to the UI.
pub fn publish(state: &AppState, f: impl FnOnce(&mut Player) -> Vec<Effect>) {
    // Effects go to the engine while the player is still locked: two threads publishing at once must reach the
    // engine in the order their changes were made to the player (a Pause must not overtake the Resume before it).
    // Lock order is always player, then engine; nothing locks them the other way round.
    let mut p = state.player();
    let effects = f(&mut p);
    let mut dto = state_dto(&p);
    dto.seq = state.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let mut save = false;
    if let Ok(tx) = state.engine.lock() {
        for e in effects {
            if e == Effect::Persist {
                save = true;
            } else {
                let _ = tx.send(e);
            }
        }
    }
    // Only the position moved (the 4 Hz tick): the queue, with every title and thumbnail, does not need to travel.
    let mut key = dto.clone();
    key.seq = 0;
    key.position_ms = 0;
    let only_position = match state.last_published.lock() {
        Ok(mut last) => {
            let same = last.as_ref() == Some(&key);
            *last = Some(key);
            same
        }
        Err(_) => false,
    };
    drop(p);
    if save {
        state.request_save();
    }
    let ui = state.ui();
    ui.on_state(&dto);
    if only_position {
        ui.emit(UiEvent::Position(PositionDto {
            seq: dto.seq,
            position_ms: dto.position_ms,
        }));
    } else {
        ui.emit(UiEvent::State(dto));
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Runs a library change; on success tells the UI the library changed.
pub fn with_library<T>(
    state: &AppState,
    f: impl FnOnce(&mut LibraryService) -> Result<T, String>,
) -> Result<T, String> {
    let result = {
        let mut lib = state
            .library
            .lock()
            .map_err(|_| "The library is unavailable.".to_string())?;
        f(&mut lib)
    };
    if result.is_ok() {
        emit_library(state);
    }
    result
}

pub fn emit_library(state: &AppState) {
    // The lists kept offline may have changed with it.
    state.offline.poke();
    let snapshot = match state.library.lock() {
        Ok(lib) => lib.snapshot(),
        Err(_) => return,
    };
    match snapshot {
        Ok(s) => state.emit(UiEvent::Library(s)),
        Err(e) => log::warn!("could not read the library: {e}"),
    }
}
