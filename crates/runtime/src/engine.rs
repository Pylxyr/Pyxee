//! The real engine: turns the player's `Effect`s into resolving, decoding and playing, and turns what
//! the pipeline reports back into `EngineEvent`s. It owns no thread: the caller drives it with
//! `handle` (an effect arrived) and `poll` (time passed), which also makes it testable step by step.
//!
//! Heavy work (resolve, open, prefill) runs on short-lived worker threads and comes back through a
//! channel tagged with a generation, so results for a track the user already skipped are dropped.

use crate::analyzer::{self, Analyzer, Input};
use crate::audio_cache::AudioCache;
use crate::leveling::Leveling;
use crate::sponsor::SponsorBlock;
use pyxee_audio::AudioError;
use pyxee_audio::analysis::TrackAnalysis;
use pyxee_audio::decode::{LibavSource, SampleSource};
use pyxee_audio::eq::EqControl;
use pyxee_audio::gapless::{FailKind, PreparedTrack};
use pyxee_audio::http::{
    AddressRenewal, BufferProbe, CompletionHook, HttpRangeSource, TransferGuard,
};
use pyxee_audio::pipeline::{Consumer, Crossfade, PipeEvent, Pipeline, Volume};
use pyxee_audio::tune::TuneControl;
use pyxee_core::{Command, Effect, EngineEvent, EntryId, Failure, Heard, Track, TrackDetails};
use pyxee_sources::sponsorblock::Skipper;
use pyxee_sources::{MusicSource, SourceError, StreamInfo, StreamMeta, TrackInfo};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RECOVER_AFTER: Duration = Duration::from_millis(600);
/// A song whose sound has been cut this long because its stream stopped arriving is given up on: it is closed and the
/// player brings it back by itself where it stopped (`Failure::Offline`, see `pyxee_core::Revival`). Shorter outages are
/// ridden out by the download, which keeps retrying, and the song goes on once `READY_SECS` are downloaded again.
pub const STARVE_LIMIT: Duration = Duration::from_secs(12);
/// How often the engine looks at its queues. Quick while something is being started or is about to change (a seek, the
/// end of a song, a stall being watched); slower mid-song, where the only regular work is the once-a-second position
/// report; slowest when nothing is audible.
const POLL_BUSY: Duration = Duration::from_millis(25);
const POLL_PLAYING: Duration = Duration::from_millis(100);
const POLL_IDLE: Duration = Duration::from_millis(250);
/// The quick poll goes on this long after any command (a seek re-opens the song; its first sound is waited for).
const BUSY_AFTER_COMMAND: Duration = Duration::from_secs(2);
/// A song this close to its end is watched closely: the next one becomes audible, and the UI hears of it, at once.
const NEAR_END_MS: u64 = 4_000;
/// A part to step over that ends this close to the end of the song takes the player to the next song instead.
const END_JOIN_MS: u64 = 500;
/// How long the level of a song that is already heard takes to move: after it was measured for the first time (slowly
/// enough to pass unnoticed), and after the listener changed a levelling setting (quickly enough to answer them).
const MEASURED_GLIDE_MS: u32 = 4_000;
const SETTING_GLIDE_MS: u32 = 300;

/// Where the engine reports to. The app forwards these to the `Player`.
pub trait Host: Send + Sync + 'static {
    fn engine_event(&self, e: EngineEvent);
    fn command(&self, c: Command);
    /// Something the listener should be told that is not part of the player state (a song was skipped,
    /// a stream was cut off). Shown as a message in the UI.
    fn notice(&self, _message: String) {}
    /// What audio the stream of queue entry `id` carries (for example `Opus · 139 kbps`), once it has opened.
    fn quality(&self, _id: u64, _label: String) {}
    /// The shape of the song of queue entry `id` (see `TrackAnalysis::shape`), once it is open and measured.
    fn shape(&self, _id: u64, _bins: Vec<u8>) {}
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// Why a song cannot be played, in words for the listener.
pub fn skip_reason(f: &Failure) -> String {
    match f {
        Failure::Unavailable => {
            "it isn't available (it may be private, removed or blocked in your region)".into()
        }
        Failure::Decode => "its audio could not be read".into(),
        Failure::Expired(Some(code)) => format!("YouTube refused to send it (HTTP {code})"),
        Failure::Expired(None) => {
            "YouTube refused to send it (its stream address was rejected)".into()
        }
        Failure::Offline => "you appear to be offline".into(),
        Failure::RateLimited => "the music service is limiting requests".into(),
        Failure::Tool(m) | Failure::Output(m) | Failure::Other(m) | Failure::FileMissing(m) => {
            m.clone()
        }
    }
}

/// `upcoming`: the song has not been reached yet (a prefetch failed), so it *will* be skipped.
pub fn skipped_notice(title: &str, f: &Failure, upcoming: bool) -> String {
    let when = if upcoming {
        "it will be skipped"
    } else {
        "it was skipped"
    };
    format!(
        "\u{201c}{title}\u{201d} can't be played, so {when}: {}. The log has details.",
        skip_reason(f)
    )
}

pub fn early_end_notice(title: &str, heard_ms: u64, expected_ms: u64) -> String {
    format!(
        "\u{201c}{title}\u{201d} stopped early, at {} of {}. The stream was cut off. The log has details.",
        clock(heard_ms),
        clock(expected_ms)
    )
}

/// A song whose stream failed after it had started playing (so it ends where it was cut off).
pub fn stopped_early_notice(title: &str, f: &Failure) -> String {
    format!(
        "\u{201c}{title}\u{201d} stopped early: {}. The log has details.",
        skip_reason(f)
    )
}

/// A song that ends well before its known length (and not because of a seek) was cut off.
pub fn ended_early(heard_ms: u64, expected_ms: Option<u64>) -> bool {
    expected_ms.is_some_and(|e| e > 15_000 && heard_ms * 10 < e * 6 && e - heard_ms > 10_000)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Start,
    Prefetch,
}

enum Work {
    Prepared {
        generation: u64,
        token: u64,
        id: EntryId,
        purpose: Purpose,
        result: Result<(Box<PreparedTrack>, SongLevel), Failure>,
    },
    /// A source finished being measured (see `crate::analyzer`).
    Analyzed {
        identity: String,
    },
    /// The entry plays its song version instead (a music video's or an upload's): the queue entry becomes that song.
    Version {
        id: EntryId,
        song: TrackInfo,
    },
    /// The stream's own metadata, sent as soon as a stream opened (even if the user has moved on).
    Details {
        id: EntryId,
        meta: StreamMeta,
    },
    /// What audio a stream carries, sent as soon as it opened (like `Details`, whether or not the user has moved on).
    Quality {
        id: EntryId,
        label: String,
    },
    Radio(Result<Vec<TrackInfo>, SourceError>),
}

type UrlCache = Arc<Mutex<HashMap<String, (StreamInfo, Instant)>>>;

/// What is known about how loud the source of an opened track is.
#[derive(Debug, Clone, Default)]
struct SongLevel {
    /// The identity its measurement is kept under (see `crate::analyzer`).
    identity: Option<String>,
    /// How far above the reference level the source says it is.
    hint_db: Option<f64>,
}

/// Where songs are sent to be measured.
#[derive(Clone)]
struct Measure {
    analyzer: Arc<Analyzer>,
    done: Sender<Work>,
}

impl Measure {
    fn submit(&self, identity: &str, input: Input) {
        let (done, name) = (self.done.clone(), identity.to_string());
        self.analyzer.submit(identity.to_string(), input, move |_| {
            let _ = done.send(Work::Analyzed { identity: name });
        });
    }
}

pub fn failure_from_source(e: &SourceError) -> Failure {
    match e {
        SourceError::Offline => Failure::Offline,
        SourceError::RateLimited => Failure::RateLimited,
        // Refused (HTTP 403) after every option was tried: said as what it is, like a refused stream address. Refusals
        // in a row hold back yt-dlp in the gate, and what it refuses then is a rate limit: the queue is not skipped
        // through.
        SourceError::Forbidden => Failure::Expired(Some(403)),
        SourceError::Unavailable(_) => Failure::Unavailable,
        SourceError::ToolMissing(_) | SourceError::Parse(_) | SourceError::ToolBroken(_) => {
            Failure::Tool(e.to_string())
        }
        other => Failure::Other(other.to_string()),
    }
}

pub fn failure_from_audio(e: &AudioError) -> Failure {
    match e {
        AudioError::UrlExpired(c) => Failure::Expired(Some(*c)),
        AudioError::Network(_) => Failure::Offline,
        AudioError::RateLimited => Failure::RateLimited,
        _ => Failure::Decode,
    }
}

pub struct Engine {
    host: Arc<dyn Host>,
    source: Arc<dyn MusicSource>,
    rate: u32,
    volume: Volume,
    /// How long one song fades into the next (0 = off); the pipeline follows it, also after it is rebuilt.
    crossfade: Crossfade,
    /// The equalizer's settings; the pipeline follows them, also after it is rebuilt.
    eq: EqControl,
    /// Tempo and pitch; the pipeline follows them, also after it is rebuilt.
    tune: TuneControl,
    pipeline: Pipeline,
    pipe_rx: Receiver<PipeEvent>,
    work_tx: Sender<Work>,
    work_rx: Receiver<Work>,
    cache: UrlCache,
    /// Songs kept on disk after they were played (none in the tests).
    audio_cache: Option<Arc<AudioCache>>,
    /// Bumped by anything that flushes the pipeline; older worker results are stale.
    generation: u64,
    /// `generation`, readable from the workers: one still waiting for yt-dlp's turn for a song the listener has since
    /// left drops out of the line instead of running (see `pyxee_sources::gate::abandon_when`).
    live_generation: Arc<AtomicU64>,
    /// Bumped when the wanted prefetch changes or is cancelled.
    prefetch_token: u64,
    start_id: Option<EntryId>,
    /// The start that `start_id` names failed: nothing is being waited for any more (`start_id` itself stays, as the
    /// track that was asked for).
    start_failed: Option<EntryId>,
    /// The track asked for by the latest StartTrack/Seek is in the pipeline (nothing may be queued before it).
    start_queued: bool,
    /// A prefetched track that finished before the start track did; queued right after it.
    held_prefetch: Option<Box<PreparedTrack>>,
    /// The song whose prefetch is done and still waiting, queued in the pipeline or in `held_prefetch`: a skip to it
    /// starts it at once instead of opening it again.
    prefetched: Option<EntryId>,
    /// The song the listener is (logically) on: updated when a track becomes audible, so a seek always
    /// re-opens *this* song, not the one the session originally started with.
    current: Option<(EntryId, Track)>,
    /// Every track the engine was told about in this session (for titles and lengths in logs and notices).
    known: HashMap<EntryId, Track>,
    /// The song version of each entry key asked about this session (see `version_of`): `None` when it has none. Shared
    /// with the threads that open songs, so each key is asked once.
    versions: Versions,
    /// Last heard position of each track, in ms from its start (including a seek offset).
    last_heard_ms: HashMap<EntryId, u64>,
    prefetch_req: Option<(EntryId, String)>,
    /// The next song is not downloaded yet because the connection is metered (see `fetch_ahead`): it is when that
    /// changes, or when it is reached.
    prefetch_waiting: bool,
    // Permission for the pending preparation. A completed track has its own HTTP guard.
    prefetch_revision: Option<u64>,
    prefetch_due: bool,
    /// Whether downloading and measuring ahead may happen now (not on a metered connection unless allowed).
    fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead,
    offsets: HashMap<EntryId, u64>,
    audible: HashSet<EntryId>,
    /// Tracks that died after being heard: (why, frames played before it died).
    failed_later: HashMap<EntryId, (FailKind, u64)>,
    suppress_heard: bool,
    skip_audible_for: Option<EntryId>,
    paused: bool,
    /// The song and whole second of the last position report: the next one is made when that changes.
    last_position_second: Option<(EntryId, u64)>,
    seen_underruns: u64,
    stalled_since: Option<(EntryId, Instant)>,
    /// The song whose sound is cut because its download fell behind, and since when (not counted while paused).
    starving_since: Option<(EntryId, Instant)>,
    /// The song given up on after `STARVE_LIMIT`: nothing more is reported for it until something new starts.
    cut_off: Option<EntryId>,
    /// When to send `Command::Revive` (see `Effect::ScheduleRevival`).
    revive_at: Option<(EntryId, u8, Instant)>,
    /// `STARVE_LIMIT`, shorter in tests.
    starve_limit: Duration,
    /// Polling stays quick until then (set by every command).
    busy_until: Instant,
    /// The parts of a song that are stepped over (`None`: there is no such thing, as in most tests).
    sponsor: Option<SponsorBlock>,
    skipper: Skipper,
    /// The song `skipper` is following.
    skip_id: Option<EntryId>,
    /// Where `skipper`'s clock starts.
    started: Instant,
    /// Whether songs are brought to a common level (see `crate::leveling`).
    leveling: Leveling,
    /// The settings of `leveling` as last applied: a change reaches what is already open.
    leveling_seen: u64,
    /// Measures songs and remembers the results (`None`: nothing is measured, as in most tests).
    analyzer: Option<Arc<Analyzer>>,
    /// What is known about the loudness of each opened track of this session.
    levels: HashMap<EntryId, SongLevel>,
}

impl Engine {
    pub fn new(
        host: Arc<dyn Host>,
        source: Arc<dyn MusicSource>,
        rate: u32,
        volume: Volume,
        crossfade: Crossfade,
        eq: EqControl,
        tune: TuneControl,
    ) -> Self {
        let (pipe_tx, pipe_rx) = channel();
        let (work_tx, work_rx) = channel();
        Self {
            host,
            source,
            rate,
            volume: volume.clone(),
            crossfade: crossfade.clone(),
            eq: eq.clone(),
            tune: tune.clone(),
            pipeline: Pipeline::with_tuning(rate, pipe_tx, volume, crossfade, eq, tune),
            pipe_rx,
            work_tx,
            work_rx,
            cache: Arc::new(Mutex::new(HashMap::new())),
            audio_cache: None,
            leveling: Leveling::default(),
            leveling_seen: 0,
            analyzer: None,
            levels: HashMap::new(),
            generation: 0,
            live_generation: Arc::new(AtomicU64::new(0)),
            prefetch_token: 0,
            start_id: None,
            start_failed: None,
            start_queued: false,
            held_prefetch: None,
            prefetched: None,
            current: None,
            known: HashMap::new(),
            versions: Versions::default(),
            last_heard_ms: HashMap::new(),
            prefetch_req: None,
            prefetch_waiting: false,
            prefetch_revision: None,
            prefetch_due: false,
            fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead::new(),
            offsets: HashMap::new(),
            audible: HashSet::new(),
            failed_later: HashMap::new(),
            suppress_heard: false,
            skip_audible_for: None,
            paused: false,
            last_position_second: None,
            seen_underruns: 0,
            stalled_since: None,
            starving_since: None,
            cut_off: None,
            revive_at: None,
            starve_limit: STARVE_LIMIT,
            busy_until: Instant::now(),
            sponsor: None,
            skipper: Skipper::default(),
            skip_id: None,
            started: Instant::now(),
        }
    }

    /// How long a song's sound may stay cut by a download that fell behind before it is closed (`STARVE_LIMIT`).
    #[cfg(test)]
    pub fn set_starve_limit(&mut self, limit: Duration) {
        self.starve_limit = limit;
    }

    /// Turns on stepping over the parts of a song that are not the song (see `sponsor`).
    pub fn set_sponsorblock(&mut self, sponsor: SponsorBlock) {
        self.sponsor = Some(sponsor);
    }

    /// Follows `leveling` (see `leveling`).
    pub fn set_leveling(&mut self, leveling: Leveling) {
        self.leveling_seen = leveling.revision();
        self.leveling = leveling;
    }

    /// What decides whether the next song is downloaded and songs measured ahead of time (see `fetch_ahead`).
    pub fn set_fetch_ahead(&mut self, fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead) {
        self.fetch_ahead = fetch_ahead;
    }

    /// Songs are measured by `analyzer` as they are opened: their loudness (see `leveling`) and shape.
    pub fn set_analyzer(&mut self, analyzer: Arc<Analyzer>) {
        self.analyzer = Some(analyzer);
    }

    /// What was measured of the song of track `id`, if it has been.
    fn measured(&self, id: EntryId) -> Option<Arc<TrackAnalysis>> {
        let identity = self.levels.get(&id)?.identity.as_deref()?;
        self.analyzer.as_ref()?.get(identity)
    }

    /// Tells the host the shape of the track `id`, if it has been measured.
    fn tell_shape(&self, id: EntryId) {
        if let Some(a) = self.measured(id).filter(|a| !a.shape.is_empty()) {
            self.host.shape(id.0, a.shape.clone());
        }
    }

    /// What the track `id` is multiplied by, with what is known about it now.
    fn gain_of(&self, id: EntryId) -> f32 {
        let Some(level) = self.levels.get(&id) else {
            return 1.0;
        };
        let measured = level
            .identity
            .as_deref()
            .and_then(|i| self.analyzer.as_ref()?.get(i));
        self.leveling.gain(measured.as_deref(), level.hint_db)
    }

    /// Brings the level of the track `id`, which may already be open, up to date.
    fn relevel(&mut self, id: EntryId, glide_ms: u32) {
        let gain = self.gain_of(id);
        match &mut self.held_prefetch {
            Some(t) if t.id() == id.0 => t.set_gain(gain),
            _ => self.pipeline.set_track_gain(id, gain, glide_ms),
        }
    }

    /// A source was measured: every open track that plays it takes the result. A song that is already heard at the
    /// level its source stated stays there (a correction mid-song would be noticed more than it helps).
    fn on_analyzed(&mut self, identity: &str) {
        let ids: Vec<(EntryId, bool)> = self
            .levels
            .iter()
            .filter(|(_, l)| l.identity.as_deref() == Some(identity))
            .map(|(id, l)| (*id, l.hint_db.is_some()))
            .collect();
        for (id, stated) in ids {
            self.tell_shape(id);
            // Automix plans with it, for the song's way in and its way out.
            if let Some(a) = self.measured(id) {
                match &mut self.held_prefetch {
                    Some(t) if t.id() == id.0 => t.set_analysis(a),
                    _ => self.pipeline.set_track_analysis(id, a),
                }
            }
            if !(stated && self.audible.contains(&id)) {
                self.relevel(id, MEASURED_GLIDE_MS);
            }
        }
    }

    fn follow_leveling(&mut self) {
        let revision = self.leveling.revision();
        if revision == self.leveling_seen {
            return;
        }
        self.leveling_seen = revision;
        let ids: Vec<EntryId> = self.levels.keys().copied().collect();
        for id in ids {
            self.relevel(id, SETTING_GLIDE_MS);
        }
    }

    /// Hand this to the output device.
    pub fn consumer(&self) -> Consumer {
        self.pipeline.consumer()
    }

    /// How long the thread that drives `poll()` may wait for a command before polling again. Quick while a song is
    /// being started, just after a command, near the end of a song and while a fault is being watched (events from the
    /// pipeline and the workers are answered within a few ms); 100 ms mid-song, where nothing is due but the
    /// once-a-second position report; slow when nothing is audible (idle, paused), where the wait ends at once anyway
    /// when a command arrives (a quarter of a second is as often as a worker's result or the output-device check needs
    /// to be looked at).
    pub fn poll_interval(&self) -> Duration {
        // `start_id` stays set for as long as the song plays: it is a start that is still being waited for only until
        // that song has been heard.
        let starting = self.start_id.is_some_and(|id| {
            !self.audible.contains(&id) && self.start_failed != Some(id) && self.cut_off != Some(id)
        });
        // A song that failed to load is still the current one (so `is_playing` holds), but nothing is audible or on its
        // way: the engine is as idle as when paused.
        let failed = self
            .start_id
            .is_some_and(|id| self.start_failed == Some(id) && !self.audible.contains(&id));
        if starting {
            POLL_BUSY
        } else if failed {
            POLL_IDLE
        } else if self.is_playing() {
            if self.watch_closely() {
                POLL_BUSY
            } else {
                POLL_PLAYING
            }
        } else {
            POLL_IDLE
        }
    }

    /// Something is about to change, or is being waited for, while a song plays.
    fn watch_closely(&self) -> bool {
        Instant::now() < self.busy_until
            || self.stalled_since.is_some()
            || self.starving_since.is_some()
            || self.suppress_heard
            || self.skip_audible_for.is_some()
            || !self.failed_later.is_empty()
            || self.held_prefetch.is_some()
            || self.near_end()
    }

    /// The song that plays has at most `NEAR_END_MS` left (a song of unknown length is never "near").
    fn near_end(&self) -> bool {
        let Some((id, track)) = &self.current else {
            return false;
        };
        track.duration_ms.is_some_and(|total| {
            total.saturating_sub(self.last_heard_ms.get(id).copied().unwrap_or(0)) <= NEAR_END_MS
        })
    }

    /// Something is loaded and not paused: silence from the device would be a fault, not a pause.
    pub fn is_playing(&self) -> bool {
        self.current.is_some() && !self.paused
    }

    /// The output moved to a device that runs at another sample rate. Everything decoded for the old rate is
    /// useless, so the pipeline is rebuilt at `rate` and the song that was playing is reopened where it was heard
    /// (like a seek: it is not a new song, and the prefetch of the next one is asked for again). Take the new
    /// `consumer()` afterwards. Nothing happens when the rate is unchanged.
    pub fn change_rate(&mut self, rate: u32) {
        if rate == self.rate {
            return;
        }
        log::info!("output rate changed from {} to {rate} Hz", self.rate);
        let at = self
            .current
            .as_ref()
            .map(|(id, _)| self.last_heard_ms.get(id).copied().unwrap_or(0));
        let (pipe_tx, pipe_rx) = channel();
        self.bump_generation();
        self.rate = rate;
        self.pipeline = Pipeline::with_tuning(
            rate,
            pipe_tx,
            self.volume.clone(),
            self.crossfade.clone(),
            self.eq.clone(),
            self.tune.clone(),
        );
        self.pipe_rx = pipe_rx;
        self.held_prefetch = None;
        self.prefetched = None;
        self.stalled_since = None;
        self.starving_since = None;
        if let (Some((id, track)), Some(ms)) = (self.current.clone(), at) {
            self.start(id, &track, ms, true);
            if !self.prefetch_waiting
                && let Some((pid, pkey)) = self.prefetch_req.clone()
            {
                self.spawn_prefetch(pid, pkey);
            }
        }
    }

    /// Songs that play to the end of their download are kept in `cache`, and a kept song plays from it.
    pub fn set_audio_cache(&mut self, cache: Arc<AudioCache>) {
        self.audio_cache = Some(cache);
    }

    pub fn handle(&mut self, effect: Effect) {
        // What the listener did (play, seek, pause...) is followed closely for a moment; bookkeeping effects (saving the
        // session, prefetching) arrive about once a second and must not keep the quick poll going all song long.
        if matches!(
            effect,
            Effect::StartTrack { .. }
                | Effect::Seek { .. }
                | Effect::Pause
                | Effect::Resume
                | Effect::Stop
        ) {
            self.busy_until = Instant::now() + BUSY_AFTER_COMMAND;
        }
        match effect {
            Effect::StartTrack {
                id,
                track,
                start_ms,
            } => {
                self.revive_at = None;
                log::info!(
                    "start: \"{}\" ({}) at {} ms",
                    track.title,
                    track.key,
                    start_ms
                );
                self.known.clear();
                self.levels.retain(|k, _| *k == id);
                self.last_heard_ms.clear();
                // A song that was prefetched (the next one, reached by a skip) is already open and partly decoded.
                if !(start_ms == 0 && self.start_prefetched(id, &track)) {
                    self.start(id, &track, start_ms, false);
                }
            }
            Effect::Prefetch { id, track } => {
                self.prefetch_due = false;
                self.prefetch_req = Some((id, track.key.clone()));
                self.known.insert(id, track.clone());
                if self.fetch_ahead.allowed() {
                    log::info!("prefetch: \"{}\" ({})", track.title, track.key);
                    self.prefetch_waiting = false;
                    self.want_ranges(&track);
                    self.spawn_prefetch(id, track.key);
                } else {
                    // On a metered connection the next song is opened when it is reached (or when the network is
                    // no longer metered, see `tick`).
                    log::info!(
                        "prefetch waits (metered connection): \"{}\" ({})",
                        track.title,
                        track.key
                    );
                    self.prefetch_waiting = true;
                }
            }
            Effect::CancelPrefetch => {
                self.prefetch_waiting = false;
                self.prefetch_req = None;
                self.prefetch_token += 1;
                self.held_prefetch = None;
                self.prefetched = None;
                self.pipeline.clear_queued();
            }
            Effect::Pause => {
                self.paused = true;
                self.pipeline.set_paused(true);
                // Nothing is reported while paused, so the window shows exactly where it stopped.
                self.report_position();
            }
            Effect::Resume => {
                self.paused = false;
                self.pipeline.set_paused(false);
            }
            Effect::Stop => {
                log::info!("stop");
                self.revive_at = None;
                self.starving_since = None;
                self.bump_generation();
                self.current = None;
                self.known.clear();
                self.levels.clear();
                self.prefetch_req = None;
                self.start_id = None;
                self.held_prefetch = None;
                self.prefetched = None;
                self.suppress_heard = false;
                self.pipeline.flush();
                self.pipeline.set_paused(false);
                self.paused = false;
            }
            Effect::Seek { ms } => {
                self.note_listener_seek(ms);
                self.seek_now(ms);
            }
            Effect::NeedRadio { seed, count } => {
                let (source, tx) = (Arc::clone(&self.source), self.work_tx.clone());
                crate::spawn_named("pyxee-radio", move || {
                    let _ = tx.send(Work::Radio(pyxee_sources::gate::background(|| {
                        source.related(&seed.key, count)
                    })));
                });
            }
            Effect::ScheduleRevival {
                id,
                attempt,
                after_ms,
            } => {
                log::info!(
                    "{}: trying again by itself in {} s (attempt {attempt})",
                    self.describe(id),
                    after_ms / 1000
                );
                self.revive_at = Some((
                    id,
                    attempt,
                    Instant::now() + Duration::from_millis(after_ms),
                ));
            }
            Effect::Persist => {}
        }
    }

    /// Moves inside the song that is playing to `ms`.
    fn seek_now(&mut self, ms: u64) {
        // Jump inside the song that is playing now. Its "audible again" is not a new track.
        if let Some((id, track)) = self.current.clone() {
            log::info!("seek: \"{}\" ({}) to {} ms", track.title, track.key, ms);
            if self.pipeline.seek_in_place(id, ms) {
                // The song stays open: nothing is resolved, opened or downloaded again, the connection and
                // everything already downloaded are reused, and a song queued behind it stays queued.
                self.suppress_heard = false;
                self.skip_audible_for = Some(id);
                self.offsets.insert(id, ms);
                self.audible.remove(&id);
                self.stalled_since = None;
                self.starving_since = None;
            } else {
                // Not possible (the song is not the one in the pipeline any more, its source cannot seek
                // in place, or the producer is waiting on the network): open it again at the offset.
                self.start(id, &track, ms, true);
                if let Some((pid, pkey)) = self.prefetch_req.clone() {
                    self.spawn_prefetch(pid, pkey);
                }
            }
        } else {
            log::warn!("seek to {ms} ms ignored: no song is playing");
        }
    }

    fn start(&mut self, id: EntryId, track: &Track, start_ms: u64, is_seek: bool) {
        self.bump_generation();
        self.pipeline.flush();
        if start_ms > 0 {
            // Opened in the middle (a resume after a failure, a seek that could not stay in place): it fades in rather
            // than begin on whatever sample it is at.
            self.pipeline.fade_in();
        }
        if !is_seek {
            // A new song starts playing even if the previous one was paused.
            self.paused = false;
        }
        self.pipeline.set_paused(self.paused && is_seek);
        self.suppress_heard = false;
        self.skip_audible_for = is_seek.then_some(id);
        self.offsets.clear();
        self.offsets.insert(id, start_ms);
        self.audible.clear();
        self.failed_later.clear();
        self.stalled_since = None;
        self.starving_since = None;
        self.cut_off = None;
        self.start_id = Some(id);
        self.start_failed = None;
        self.start_queued = false;
        self.held_prefetch = None;
        self.prefetched = None;
        self.known.insert(id, track.clone());
        self.current = Some((id, track.clone()));
        self.want_ranges(track);
        if !is_seek {
            self.prefetch_req = None;
        }
        self.spawn_prepare(id, track.key.clone(), start_ms, Purpose::Start);
    }

    /// Starts `id` from the prefetch that is waiting for it, if there is one: the song that is playing and everything
    /// decoded ahead are dropped and `id` plays from its first sample, with nothing resolved, opened or downloaded
    /// again. `false` (nothing changed that `start` does not repair) when `id` was not prefetched, its prefetch is not
    /// done or was dropped, or the producer is busy: the caller then starts it the usual way.
    fn start_prefetched(&mut self, id: EntryId, track: &Track) -> bool {
        if self.prefetched != Some(id) {
            return false;
        }
        if let Some(ready) = self.held_prefetch.take() {
            // It was ready before the song that is playing was: nothing else is queued, so it goes in alone.
            self.pipeline.flush();
            self.push_track(ready);
        } else if !self.pipeline.skip_to_queued(id) && !self.pipeline.seek_in_place(id, 0) {
            // Not queued any more: the decoder (which reads a couple of seconds ahead, and all of a short song) may
            // already have reached it. It is open, so it goes back to its start in place, as a seek to 0 does.
            return false;
        }
        log::info!(
            "start: {} was prefetched and starts at once",
            self.describe(id)
        );
        self.bump_generation();
        // What `start` sets up for a song, minus opening it.
        self.paused = false;
        self.pipeline.set_paused(false);
        self.suppress_heard = false;
        self.skip_audible_for = None;
        self.offsets.clear();
        self.offsets.insert(id, 0);
        self.audible.clear();
        self.failed_later.clear();
        self.stalled_since = None;
        self.starving_since = None;
        self.cut_off = None;
        self.start_id = Some(id);
        self.start_failed = None;
        self.start_queued = true;
        self.prefetched = None;
        self.prefetch_req = None;
        self.known.insert(id, track.clone());
        self.current = Some((id, track.clone()));
        self.want_ranges(track);
        true
    }

    /// Queues a prepared track, after telling it how long its song is and where in it the track was opened: the audio
    /// side needs that to know when the end is near, for a crossfade. A song of unknown length is joined gaplessly.
    fn push_track(&self, mut t: Box<PreparedTrack>) {
        let id = EntryId(t.id());
        t.set_gain(self.gain_of(id));
        if let Some(a) = self.measured(id) {
            t.set_analysis(a);
        }
        let duration = self
            .known
            .get(&id)
            .and_then(|k| k.duration_ms)
            .or_else(|| t.media_duration_ms());
        t.set_duration_hint(duration, self.offsets.get(&id).copied().unwrap_or(0));
        self.pipeline.push(*t);
    }

    fn bump_generation(&mut self) {
        self.generation += 1;
        self.live_generation
            .store(self.generation, Ordering::SeqCst);
    }

    /// The entry `id` plays its song version `song`: the engine's copies of it (for re-opening it after a seek or a
    /// failure, and for logs) and the player's queue entry become that song.
    fn on_version(&mut self, id: EntryId, song: &TrackInfo) {
        let details = TrackDetails {
            version: Some(crate::dto::track_of(song)),
            ..TrackDetails::default()
        };
        if let Some(t) = self.known.get_mut(&id) {
            let was = t.key.clone();
            if !t.fill(&details) {
                return; // already that song
            }
            log::info!("{was} plays as its song version {}", t.key);
            let now = t.clone();
            if let Some((current, track)) = &mut self.current
                && *current == id
            {
                *track = now.clone();
            }
            if let Some((next, key)) = &mut self.prefetch_req
                && *next == id
            {
                key.clone_from(&now.key);
            }
        }
        self.host
            .engine_event(EngineEvent::TrackDetails { id, details });
    }

    /// A prefetch that waited for a metered connection starts once ahead is allowed again.
    fn follow_fetch_ahead(&mut self) {
        if !self.prefetch_waiting || !self.fetch_ahead.allowed() {
            return;
        }
        self.prefetch_waiting = false;
        if let Some((id, key)) = self.prefetch_req.clone() {
            log::info!("prefetch: {key} (the connection allows it now)");
            if let Some(track) = self.known.get(&id).cloned() {
                self.want_ranges(&track);
            }
            self.spawn_prefetch(id, key);
        }
    }

    fn spawn_prefetch(&mut self, id: EntryId, key: String) {
        self.prefetch_token += 1;
        self.prefetch_revision = (!self.prefetch_due).then(|| self.fetch_ahead.revision());
        self.prefetch_waiting = !self.prefetch_due && !self.fetch_ahead.allowed();
        if self.prefetch_waiting {
            return;
        }
        self.prefetched = None;
        self.offsets.insert(id, 0);
        self.spawn_prepare(id, key, 0, Purpose::Prefetch);
    }

    fn spawn_prepare(&self, id: EntryId, key: String, start_ms: u64, purpose: Purpose) {
        // The next song waits behind searches and the song being played, unless the player is waiting for it now.
        let background = purpose == Purpose::Prefetch && !self.prefetch_due;
        let disk = self.audio_cache.clone();
        let permission: Option<TransferGuard> = if purpose == Purpose::Prefetch {
            self.prefetch_revision.map(|revision| {
                let policy = self.fetch_ahead.clone();
                Arc::new(move || policy.allowed() && policy.revision() == revision) as TransferGuard
            })
        } else {
            None
        };
        // A `YouTube` entry plays its song version, the artist's own release, when it has one (see `play_version`).
        let ask = self
            .known
            .get(&id)
            .filter(|t| t.key == key && is_youtube(t))
            .map(|t| (t.title.clone(), t.artist.clone()));
        let versions = Arc::clone(&self.versions);
        let (source, cache, rate, tx, cancel) = (
            Arc::clone(&self.source),
            Arc::clone(&self.cache),
            self.rate,
            self.work_tx.clone(),
            self.pipeline.cancel_token(),
        );
        let (generation, token) = (self.generation, self.prefetch_token);
        let live = Arc::clone(&self.live_generation);
        // Measuring for automix and leveling waits on a metered connection, like downloading ahead.
        let measure = self
            .analyzer
            .as_ref()
            .filter(|_| self.fetch_ahead.allowed())
            .map(|a| Measure {
                analyzer: Arc::clone(a),
                done: self.work_tx.clone(),
            });
        crate::spawn_named("pyxee-load", move || {
            let details_tx = tx.clone();
            let on_meta = move |meta: StreamMeta| {
                let _ = details_tx.send(Work::Details { id, meta });
            };
            let quality_tx = tx.clone();
            let on_quality = move |label: String| {
                let _ = quality_tx.send(Work::Quality { id, label });
            };
            let permitted = permission.clone();
            let run = || {
                if permission.as_ref().is_some_and(|allow| !allow()) {
                    return Err(Failure::Offline);
                }
                let key = match &ask {
                    Some((title, artist)) => {
                        play_version(&*source, &versions, &tx, id, key.clone(), title, artist)
                    }
                    None => key.clone(),
                };
                let job = PrepareJob {
                    id,
                    key: &key,
                    start_ms,
                    measure,
                    // A song opened to follow the one heard downloads only its start until that one is settled.
                    held: purpose == Purpose::Prefetch,
                    permission,
                    renew: Some({
                        let (source, cache, key) =
                            (Arc::clone(&source), Arc::clone(&cache), key.clone());
                        Arc::new(move || renew_address(&*source, &cache, &key)) as AddressRenewal
                    }),
                };
                prepare(
                    &*source,
                    &cache,
                    disk.as_ref(),
                    rate,
                    &job,
                    &cancel,
                    &Reports {
                        meta: &on_meta,
                        quality: &on_quality,
                    },
                )
            };
            // A song the listener skipped while it waited for its turn is not resolved at all: the one they landed on
            // would otherwise wait behind a yt-dlp run for every song they passed.
            let run = || {
                pyxee_sources::gate::abandon_when(
                    move || {
                        live.load(Ordering::SeqCst) != generation
                            || permitted.as_ref().is_some_and(|allow| !allow())
                    },
                    run,
                )
            };
            // A panic here (a parser, the player script) would end the thread without an answer and leave the song
            // loading for ever: it becomes a failed song instead, which the player skips.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if background {
                    pyxee_sources::gate::background(run)
                } else {
                    run()
                }
            }))
            .unwrap_or_else(|payload| {
                let message = pyxee_audio::pipeline::panic_message(payload.as_ref());
                log::error!("loading a song panicked: {message}");
                Err(Failure::Other(
                    "Pyxee could not load this song (a bug): see the log.".into(),
                ))
            })
            .map(|(track, level)| (Box::new(track), level));
            let _ = tx.send(Work::Prepared {
                generation,
                token,
                id,
                purpose,
                result,
            });
        });
    }

    /// Call often (every ~20 ms): delivers finished work and pipeline events, and the position clock.
    pub fn poll(&mut self) {
        while let Ok(w) = self.work_rx.try_recv() {
            self.on_work(w);
        }
        while let Ok(e) = self.pipe_rx.try_recv() {
            self.on_pipe(e);
        }
        self.tick();
    }

    fn on_work(&mut self, w: Work) {
        match w {
            Work::Analyzed { identity } => self.on_analyzed(&identity),
            Work::Quality { id, label } => self.host.quality(id.0, label),
            Work::Version { id, song } => self.on_version(id, &song),
            Work::Details { id, meta } => {
                let details = TrackDetails {
                    artist: meta.artist,
                    duration_ms: meta.duration_secs.map(|s| (s * 1000.0).round() as u64),
                    thumbnail: meta.thumbnail,
                    version: None,
                };
                let news = match self.known.get_mut(&id) {
                    Some(t) => {
                        let filled = t.fill(&details);
                        if filled {
                            log::info!(
                                "details for {}: artist={:?} duration_ms={:?}",
                                t.key,
                                t.artist,
                                t.duration_ms
                            );
                        }
                        filled // false: nothing new
                    }
                    None => true,
                };
                if news {
                    self.host
                        .engine_event(EngineEvent::TrackDetails { id, details });
                }
            }
            Work::Prepared {
                generation,
                token,
                id,
                purpose,
                result,
            } => {
                if generation != self.generation
                    || (purpose == Purpose::Prefetch && token != self.prefetch_token)
                {
                    return; // the user moved on
                }
                if purpose == Purpose::Prefetch
                    && self.prefetch_revision.is_some_and(|r| {
                        r != self.fetch_ahead.revision() || !self.fetch_ahead.allowed()
                    })
                {
                    // A revoked request is neither a successful prefetch nor a failed song.
                    if let Some((pid, key)) = self.prefetch_req.clone() {
                        self.spawn_prefetch(pid, key);
                    }
                    return;
                }
                match (purpose, result) {
                    (Purpose::Start, Ok((t, level))) => {
                        log::info!("ready: {}", self.describe(id));
                        self.levels.insert(id, level);
                        self.tell_shape(id);
                        self.push_track(t);
                        self.start_queued = true;
                        // The next track may have been ready first (a seek re-opens the current track,
                        // which can be slow); it follows, never leads.
                        if let Some(next) = self.held_prefetch.take() {
                            self.push_track(next);
                        }
                    }
                    (Purpose::Prefetch, Ok((mut t, level))) => {
                        self.levels.insert(id, level);
                        self.tell_shape(id);
                        if self.start_queued || self.start_id.is_none() {
                            self.push_track(t);
                        } else {
                            t.set_gain(self.gain_of(id));
                            if let Some(a) = self.measured(id) {
                                t.set_analysis(a);
                            }
                            self.held_prefetch = Some(t);
                        }
                        self.prefetched = Some(id);
                        self.host.engine_event(EngineEvent::Prefetched { id });
                    }
                    (Purpose::Start, Err(failure)) => {
                        let failure = self.refine(id, failure);
                        log::warn!("could not start {}: {failure:?}", self.describe(id));
                        self.start_failed = Some(id);
                        self.held_prefetch = None;
                        self.prefetched = None;
                        self.notify_skip(id, &failure, false);
                        self.host
                            .engine_event(EngineEvent::LoadFailed { id, failure });
                    }
                    (Purpose::Prefetch, Err(failure)) => {
                        let failure = self.refine(id, failure);
                        log::warn!("could not prefetch {}: {failure:?}", self.describe(id));
                        self.notify_skip(id, &failure, true);
                        self.host
                            .engine_event(EngineEvent::PrefetchFailed { id, failure });
                    }
                }
            }
            Work::Radio(Ok(found)) => {
                let tracks = found.iter().map(crate::dto::track_of).collect();
                self.host.command(Command::AppendRadio(tracks));
            }
            Work::Radio(Err(e)) => {
                log::warn!("autoplay: could not load similar songs: {e}");
                let failure = failure_from_source(&e);
                self.host.notice(format!(
                    "Autoplay couldn't load similar songs: {}. It will try again with the next song.",
                    skip_reason(&failure)
                ));
                self.host.command(Command::RadioFailed(failure));
            }
        }
    }

    fn on_pipe(&mut self, e: PipeEvent) {
        match e {
            PipeEvent::Failed {
                id,
                kind,
                message,
                frames_emitted,
            } => {
                log::warn!(
                    "{} stopped producing audio after {} ms: {kind:?}: {message}",
                    self.describe(id),
                    frames_emitted * 1000 / u64::from(self.rate)
                );
                if self.audible.contains(&id) {
                    // Still playing what was buffered before the failure; report it when it is heard.
                    self.failed_later.insert(id, (kind, frames_emitted));
                } else if self.start_id == Some(id) {
                    self.start_failed = Some(id);
                    let failure = self.refine(id, failure_for(kind));
                    self.notify_skip(id, &failure, false);
                    self.host
                        .engine_event(EngineEvent::LoadFailed { id, failure });
                } else {
                    let failure = self.refine(id, failure_for(kind));
                    self.notify_skip(id, &failure, true);
                    self.host
                        .engine_event(EngineEvent::PrefetchFailed { id, failure });
                }
            }
            PipeEvent::ProducerFailed { message } => {
                log::error!("the audio decoder thread stopped: {message}");
                self.host.notice(
                    "Audio decoding stopped unexpectedly. Restart Pyxee to get sound back.".into(),
                );
                if let Some(id) = self.start_id {
                    self.host.engine_event(EngineEvent::LoadFailed {
                        id,
                        failure: Failure::Output("The audio decoder stopped unexpectedly.".into()),
                    });
                }
            }
            PipeEvent::Heard(_) if self.suppress_heard => {}
            PipeEvent::Heard(Heard::Audible(id)) => {
                self.audible.insert(id);
                if self.prefetched == Some(id) {
                    self.prefetched = None; // it is playing now, not waiting
                    self.prefetch_req = None;
                    self.prefetch_due = false;
                }
                self.stalled_since = None;
                log::info!("audible: {}", self.describe(id));
                if let Some(t) = self.known.get(&id) {
                    self.current = Some((id, t.clone()));
                }
                if self.skip_audible_for == Some(id) {
                    self.skip_audible_for = None; // same track, resumed after a seek
                } else {
                    self.host.engine_event(EngineEvent::Audible { id });
                }
            }
            PipeEvent::Heard(Heard::Ended(id)) => match self.failed_later.remove(&id) {
                Some((FailKind::Expired(code), frames)) => {
                    // The URL died mid-song: never reuse it from the cache.
                    if let Some(t) = self.known.get(&id) {
                        log::warn!(
                            "{}: the server stopped the stream (HTTP {code}); re-resolving",
                            t.key
                        );
                        forget(&self.cache, &t.key);
                        self.source.invalidate(&t.key);
                    }
                    // Resume exactly where it stopped, whatever the position clock last reported.
                    let ms = self.offsets.get(&id).copied().unwrap_or(0)
                        + frames * 1000 / u64::from(self.rate);
                    self.host.engine_event(EngineEvent::Position { id, ms });
                    // Tracks queued behind it must not be announced while it is re-resolved.
                    self.suppress_heard = true;
                    self.host.engine_event(EngineEvent::UrlExpired { id });
                }
                Some((kind @ (FailKind::Network | FailKind::RateLimited), frames)) => {
                    // The stream gave out mid-song for a reason that passes: open it again exactly where it stopped,
                    // by itself, instead of moving on to the next song.
                    let at_ms = self.offsets.get(&id).copied().unwrap_or(0)
                        + frames * 1000 / u64::from(self.rate);
                    log::warn!(
                        "{}: the stream gave out at {at_ms} ms ({kind:?}); it will be opened again there",
                        self.describe(id)
                    );
                    self.host
                        .engine_event(EngineEvent::Position { id, ms: at_ms });
                    self.suppress_heard = true;
                    self.cut_off = Some(id);
                    self.host.engine_event(EngineEvent::Interrupted {
                        id,
                        failure: failure_for(kind),
                        at_ms,
                    });
                }
                failed => {
                    let heard = self.last_heard_ms.get(&id).copied().unwrap_or(0);
                    let expected = self.known.get(&id).and_then(|t| t.duration_ms);
                    log::info!(
                        "ended: {} after {} ms (expected {:?} ms)",
                        self.describe(id),
                        heard,
                        expected
                    );
                    if let (Some((kind, _)), Some(t)) = (failed, self.known.get(&id)) {
                        let failure = self.refine(id, failure_for(kind));
                        self.host.notice(stopped_early_notice(&t.title, &failure));
                    } else if ended_early(heard, expected) {
                        let title = self.known.get(&id).map_or("A song", |t| t.title.as_str());
                        log::warn!(
                            "{} was cut off: heard {heard} ms of {expected:?} ms",
                            self.describe(id)
                        );
                        self.host
                            .notice(early_end_notice(title, heard, expected.unwrap_or(0)));
                    }
                    self.host.engine_event(EngineEvent::Ended { id });
                    // The player waits for the requested next song after a natural end. It is now
                    // foreground work, even when the connection never became unmetered.
                    if self
                        .current
                        .as_ref()
                        .is_some_and(|(current, _)| *current == id)
                        && self.prefetched.is_none()
                        && let Some((pid, key)) = self.prefetch_req.clone()
                    {
                        self.prefetch_due = true;
                        if self.prefetch_waiting {
                            self.spawn_prefetch(pid, key);
                        }
                    }
                }
            },
        }
    }

    /// `"Title" (key)` for log lines.
    fn describe(&self, id: EntryId) -> String {
        match self.known.get(&id) {
            Some(t) => format!("\"{}\" ({})", t.title, t.key),
            None => format!("track {}", id.0),
        }
    }

    /// Tell the listener when a song is skipped for a reason that will not go away by itself.
    /// Says what is really wrong when a song on this PC cannot be played because its file is gone. The decoder only
    /// knows "could not be read" (and, for a drive that was unplugged, nothing better), and the music services' wording
    /// ("private, removed or blocked in your region") means nothing for a file.
    fn refine(&self, id: EntryId, failure: Failure) -> Failure {
        if !matches!(
            failure,
            Failure::Unavailable | Failure::Decode | Failure::Other(_)
        ) {
            return failure;
        }
        let Some(track) = self.known.get(&id) else {
            return failure;
        };
        match pyxee_sources::key::parse(&track.key) {
            Some(pyxee_sources::key::TrackKey::File(path)) => {
                pyxee_sources::local::missing_reason(std::path::Path::new(path))
                    .map_or(failure, Failure::FileMissing)
            }
            _ => failure,
        }
    }

    fn notify_skip(&self, id: EntryId, failure: &Failure, upcoming: bool) {
        if failure.is_transient() {
            return; // the player bar already shows "offline" / "rate limited" with a Retry
        }
        let title = self
            .known
            .get(&id)
            .map_or_else(|| "A song".to_string(), |t| t.title.clone());
        self.host.notice(skipped_notice(&title, failure, upcoming));
    }

    /// A position report each time the song's clock changes by a whole second (the window shows whole seconds, and
    /// every report costs it a frame: four a second made a playing window draw four times as often). Nothing while
    /// paused, or while the same second goes on.
    fn report_position_if_new_second(&mut self) {
        let Some((id, ms)) = self.pipeline.heard_position() else {
            return;
        };
        let second = (
            id,
            (self.offsets.get(&id).copied().unwrap_or(0) + ms) / 1000,
        );
        if self.last_position_second != Some(second) {
            self.report_position();
        }
    }

    /// Reports the heard position now, exactly.
    fn report_position(&mut self) {
        if self.suppress_heard {
            return;
        }
        let Some((id, ms)) = self.pipeline.heard_position() else {
            return;
        };
        let total = self.offsets.get(&id).copied().unwrap_or(0) + ms;
        self.last_position_second = Some((id, total / 1000));
        self.host
            .engine_event(EngineEvent::Position { id, ms: total });
    }

    /// Asks for the parts of `track` that are not the song, so they are known by the time they are reached.
    fn want_ranges(&self, track: &Track) {
        if let Some(sb) = &self.sponsor {
            sb.want(&track.key, track.duration_ms);
        }
    }

    fn clock_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The listener moved within the song: a part that holds the new position is played through, not stepped over.
    fn note_listener_seek(&mut self, to_ms: u64) {
        let Some(sb) = &self.sponsor else {
            return;
        };
        let Some((id, track)) = &self.current else {
            return;
        };
        if self.skip_id != Some(*id) {
            self.skip_id = Some(*id);
            self.skipper.reset();
        }
        let segments = sb.segments(&track.key).unwrap_or_default();
        self.skipper.user_seek(&segments, to_ms, self.clock_ms());
    }

    /// Steps over the part of the song at `at_ms` (what is heard of `id`) if it is one that is not the song: a jump
    /// to its end, or to the next song when the part runs to the end of this one.
    fn skip_if_due(&mut self, id: EntryId, at_ms: u64) {
        let Some(sb) = self.sponsor.clone() else {
            return;
        };
        if self.paused || self.suppress_heard {
            return;
        }
        let Some(track) = self.known.get(&id) else {
            return;
        };
        let (key, length) = (track.key.clone(), track.duration_ms);
        // Asked on every poll: a lookup started under older settings, or one that failed (offline for a moment, a
        // rate limit), is made again by itself. `want` does nothing while one is known, running or recently failed.
        sb.want(&key, length);
        if self.skip_id != Some(id) {
            self.skip_id = Some(id);
            self.skipper.reset();
        }
        let Some(segments) = sb.segments(&key) else {
            return;
        };
        let Some(to) = self.skipper.check(&segments, at_ms, self.clock_ms()) else {
            return;
        };
        log::info!(
            "sponsorblock: {} {} ms -> {} ms",
            self.describe(id),
            at_ms,
            to
        );
        if length.is_some_and(|total| to + END_JOIN_MS >= total) {
            self.host.command(Command::Next);
        } else {
            self.seek_now(to);
        }
    }

    fn tick(&mut self) {
        self.follow_leveling();
        self.follow_fetch_ahead();
        let now = Instant::now();
        if let Some((id, attempt, at)) = self.revive_at
            && now >= at
        {
            self.revive_at = None;
            self.host.command(Command::Revive { id, attempt });
        }
        let underruns = self.pipeline.underruns();
        let heard = self.pipeline.heard_position();
        self.watch_starvation(heard.map(|(id, _)| id), now);
        if let Some((id, ms)) = heard {
            self.last_heard_ms
                .insert(id, self.offsets.get(&id).copied().unwrap_or(0) + ms);
            if !self.paused && underruns > self.seen_underruns && self.stalled_since.is_none() {
                self.stalled_since = Some((id, now));
                self.host.engine_event(EngineEvent::Stalled { id });
            }
            if let Some((sid, since)) = self.stalled_since
                && underruns == self.seen_underruns
                && now.duration_since(since) > RECOVER_AFTER
            {
                self.stalled_since = None;
                self.host.engine_event(EngineEvent::Recovered { id: sid });
            }
            self.skip_if_due(id, self.offsets.get(&id).copied().unwrap_or(0) + ms);
            self.report_position_if_new_second();
        }
        if underruns != self.seen_underruns {
            self.seen_underruns = underruns;
            if let Some((id, _)) = self.stalled_since {
                self.stalled_since = Some((id, now)); // still starving: restart the recovery timer
            }
        }
    }
}

impl Engine {
    /// Follows a song whose sound is cut because its download fell behind (see `Pipeline::starving`): it is reported
    /// as stalled at once, and after `STARVE_LIMIT` (not counting pauses) it is given up on where it stopped, for the
    /// player to bring back by itself. A song that has not been heard yet (it is waiting for `READY_SECS` of its start,
    /// as the one asked for or as the one that follows a song that ended) is given up on the same way.
    fn watch_starvation(&mut self, heard: Option<EntryId>, now: Instant) {
        // What the sound waits for: the song heard, else the song asked for, else the one queued to follow.
        let waited = heard.or_else(|| {
            self.start_id
                .filter(|s| {
                    self.start_queued && !self.audible.contains(s) && self.start_failed != Some(*s)
                })
                .or(self.prefetched)
        });
        let Some(id) = waited.filter(|id| {
            !self.paused
                && !self.suppress_heard
                && self.cut_off != Some(*id)
                && self.pipeline.starving()
        }) else {
            if let Some((was, _)) = self.starving_since.take()
                && !self.paused
            {
                log::info!("{}: the download caught up; playing on", self.describe(was));
            }
            return;
        };
        let Some((_, since)) = self.starving_since.filter(|(s, _)| *s == id) else {
            log::warn!(
                "{}: waiting for the download at {} ms; the sound is cut until it is ahead again",
                self.describe(id),
                self.last_heard_ms.get(&id).copied().unwrap_or(0)
            );
            self.starving_since = Some((id, now));
            if heard.is_some() && self.stalled_since.is_none() {
                self.stalled_since = Some((id, now));
                self.host.engine_event(EngineEvent::Stalled { id });
            }
            return;
        };
        if now.duration_since(since) < self.starve_limit {
            return;
        }
        self.starving_since = None;
        self.cut_off = Some(id);
        if heard.is_none() && self.start_id == Some(id) {
            // Asked for and never heard: a start that failed. Nothing of it may play later.
            log::warn!(
                "could not start {}: nothing arrived for {} s",
                self.describe(id),
                self.starve_limit.as_secs()
            );
            self.bump_generation();
            self.pipeline.flush();
            self.start_failed = Some(id);
            self.host.engine_event(EngineEvent::LoadFailed {
                id,
                failure: Failure::Offline,
            });
            return;
        }
        let at_ms = if heard.is_some() {
            self.last_heard_ms.get(&id).copied().unwrap_or(0)
        } else {
            self.offsets.get(&id).copied().unwrap_or(0)
        };
        log::warn!(
            "{}: nothing arrived for {} s; closing it, to open it again at {at_ms} ms",
            self.describe(id),
            self.starve_limit.as_secs()
        );
        // Songs queued behind it must not be announced while it waits.
        self.suppress_heard = true;
        if heard.is_some() {
            self.host
                .engine_event(EngineEvent::Position { id, ms: at_ms });
        }
        self.host.engine_event(EngineEvent::Interrupted {
            id,
            failure: Failure::Offline,
            at_ms,
        });
    }
}

fn failure_for(kind: FailKind) -> Failure {
    match kind {
        FailKind::Expired(c) => Failure::Expired(Some(c)),
        FailKind::Network => Failure::Offline,
        FailKind::RateLimited => Failure::RateLimited,
        FailKind::Decode | FailKind::Empty => Failure::Decode,
    }
}

/// Where a stream lives, for logs (the full URL carries a token and is long).
fn host_of(url: &str) -> &str {
    if url.starts_with("http") {
        url.split('/').nth(2).unwrap_or("?")
    } else {
        "a local file"
    }
}

fn resolve_cached(
    source: &dyn MusicSource,
    cache: &UrlCache,
    key: &str,
    refresh: bool,
) -> Result<StreamInfo, SourceError> {
    if !refresh
        && let Some((s, at)) = cache.lock().ok().and_then(|c| c.get(key).cloned())
        && pyxee_sources::resolution::fresh(&s.url, at.elapsed())
    {
        return Ok(s);
    }
    if refresh {
        source.invalidate(key);
    }
    let s = source.resolve_stream(key)?;
    log::info!(
        "resolved {key}: ext={} acodec={:?} abr={:?} from {}",
        s.ext,
        s.acodec,
        s.abr_kbps,
        host_of(&s.url)
    );
    Ok(s)
}

/// Remembers a stream URL, but only after it has really opened: a URL the server refused must
/// never be served from the cache again.
fn remember(cache: &UrlCache, key: &str, s: &StreamInfo) {
    if let Ok(mut c) = cache.lock() {
        c.retain(|_, (s, at)| pyxee_sources::resolution::fresh(&s.url, at.elapsed()));
        c.insert(key.to_string(), (s.clone(), Instant::now()));
    }
}

fn forget(cache: &UrlCache, key: &str) {
    if let Ok(mut c) = cache.lock() {
        c.remove(key);
    }
}

/// Opens a stream with the in-process libav decoder (no ffmpeg process is ever started). A format
/// it cannot read fails here with the format named in the log, and the song is skipped: `yt-dlp` is
/// asked only for formats the minimal build plays (see `FORMAT_SELECTOR`), so this is the safety net.
/// With a stream, the probe of its download (see `BufferProbe`); `held` opens that download held back.
fn open_stream(
    s: &StreamInfo,
    start_ms: u64,
    cancel: &Arc<AtomicBool>,
    keep: Option<&CompletionHook>,
    held: bool,
    permission: Option<&TransferGuard>,
    renew: Option<&AddressRenewal>,
) -> Result<(Box<dyn SampleSource>, Option<BufferProbe>), AudioError> {
    let remote = s.url.starts_with("http");
    let mut probe = None;
    let mut open = || -> Result<LibavSource, AudioError> {
        if remote {
            let http = HttpRangeSource::open_guarded(
                &s.url,
                &s.headers,
                Arc::clone(cancel),
                keep.cloned(),
                held,
                permission.cloned(),
            )?;
            let http = match renew {
                Some(r) => http.with_renewal(Arc::clone(r)),
                None => http,
            };
            probe = Some(http.probe());
            LibavSource::open(Box::new(http))
        } else {
            // A path, or on Android a `content://` address the system opens (see `pyxee_sources::content`).
            LibavSource::open(Box::new(pyxee_sources::content::open(
                std::path::Path::new(&s.url),
            )?))
        }
    };
    let mut src = open().inspect_err(|e| {
        if !matches!(e, AudioError::UrlExpired(_) | AudioError::Network(_)) {
            log::warn!(
                "cannot decode this stream (ext={}, acodec={:?}): {e}",
                s.ext,
                s.acodec
            );
        }
    })?;
    if start_ms > 0 {
        match src.seek_ms(start_ms) {
            Ok(()) => {}
            Err(e @ (AudioError::UrlExpired(_) | AudioError::Network(_))) => return Err(e),
            Err(e) => {
                // This format cannot seek in place: open it again and decode through the offset
                // rather than give up on the song.
                log::warn!("seeking to {start_ms} ms failed ({e}); decoding up to it instead");
                src = open()?;
                src.skip_ms(start_ms);
            }
        }
    }
    Ok((Box::new(src), probe))
}

/// What `prepare` tells the engine about a stream once it has opened.
struct Reports<'a> {
    /// The song's own details (artist, length, cover).
    meta: &'a dyn Fn(StreamMeta),
    /// What audio the stream carries (`Opus · 139 kbps`).
    quality: &'a dyn Fn(String),
}

/// What one `prepare` is for: which queue entry, which song, and where in it to begin.
/// The song version found for each entry key (see `play_version`); `None` when there is none.
type Versions = Arc<Mutex<HashMap<String, Option<TrackInfo>>>>;

/// A `YouTube` entry: its song version is looked up before it is opened. Any entry may need it, whatever its cover: a
/// music video or an upload, and also a song as a compilation or someone's playlist lists it, whose cover is that
/// release's and not the artist's.
fn is_youtube(t: &Track) -> bool {
    matches!(
        pyxee_sources::key::parse(&t.key),
        Some(pyxee_sources::key::TrackKey::Youtube(_))
    )
}

/// The key to open for the entry `id` (`key`, called `title`, by `artist`): its song version when it has one, which
/// is reported so that the entry becomes that song, else `key`. Each key is asked once per session; a failed question
/// (a rate limit, no network) is not remembered, and the entry plays as it is.
fn play_version(
    source: &dyn MusicSource,
    versions: &Versions,
    tx: &Sender<Work>,
    id: EntryId,
    key: String,
    title: &str,
    artist: &str,
) -> String {
    let remembered = versions.lock().ok().and_then(|v| v.get(&key).cloned());
    let found = match remembered {
        Some(found) => found,
        None => match source.song_version(&key, title, artist) {
            Ok(found) => {
                if let Ok(mut v) = versions.lock() {
                    v.insert(key.clone(), found.clone());
                }
                found
            }
            Err(e) => {
                log::info!("song version of {key} could not be looked up ({e}); it plays as it is");
                return key;
            }
        },
    };
    let Some(song) = found else {
        return key;
    };
    let play = song.key.clone();
    let _ = tx.send(Work::Version { id, song });
    play
}

struct PrepareJob<'a> {
    id: EntryId,
    key: &'a str,
    start_ms: u64,
    /// Where to send the song to be measured (`None`: it is not measured).
    measure: Option<Measure>,
    /// Open its download held back (see `BufferProbe::set_held`).
    held: bool,
    permission: Option<TransferGuard>,
    /// A fresh address for the song when the server refuses its address part way through (see [`renew_address`]).
    renew: Option<AddressRenewal>,
}

/// A fresh stream address for `key`, asked for while the song plays on from what has already arrived. A refused address
/// that is not old yet means `YouTube` limited the visitor id it was asked with (it serves the start of each song, then
/// HTTP 403): a new id ends that, so it is renewed first. An expired one only needs asking again.
fn renew_address(
    source: &dyn MusicSource,
    cache: &UrlCache,
    key: &str,
) -> Option<(String, Vec<(String, String)>)> {
    let young = cache.lock().ok().and_then(|c| {
        c.get(key)
            .map(|(s, at)| pyxee_sources::resolution::fresh(&s.url, at.elapsed()))
    });
    if young != Some(false) {
        log::info!("{key}: a young stream address was refused; renewing the visitor id");
        pyxee_sources::innertube::forget_visitor_data();
    }
    forget(cache, key);
    match resolve_cached(source, cache, key, true) {
        Ok(fresh) => {
            remember(cache, key, &fresh);
            Some((fresh.url, fresh.headers))
        }
        Err(e) => {
            log::warn!("{key}: no fresh stream address ({e})");
            None
        }
    }
}

/// What the range reader calls when a stream has arrived completely: it is kept (when it should be) and measured.
fn measure_when_whole(
    measure: Measure,
    identity: String,
    keep: Option<CompletionHook>,
) -> CompletionHook {
    Arc::new(move |chunks: &[Arc<Vec<u8>>]| {
        if let Some(keep) = &keep {
            keep(chunks);
        }
        measure.submit(&identity, Input::Chunks(chunks.to_vec()));
    })
}

fn prepare(
    source: &dyn MusicSource,
    cache: &UrlCache,
    disk: Option<&Arc<AudioCache>>,
    rate: u32,
    job: &PrepareJob,
    cancel: &Arc<AtomicBool>,
    report: &Reports,
) -> Result<(PreparedTrack, SongLevel), Failure> {
    let PrepareJob {
        id,
        key,
        start_ms,
        ref measure,
        held,
        ref permission,
        ref renew,
    } = *job;
    let build = |stream: &StreamInfo,
                 loudness: Option<f64>|
     -> Result<(PreparedTrack, SongLevel), AudioError> {
        let identity = analyzer::identity(key, &stream.url, &stream.ext);
        let unmeasured = measure
            .as_ref()
            .zip(identity.as_ref())
            .filter(|(m, i)| m.analyzer.get(i).is_none());
        let remote = stream.url.starts_with("http");
        // A stream is measured once all of it has arrived; the same moment it may be kept on disk.
        let keep = disk.and_then(|d| d.hook_for(key, &stream.ext, loudness));
        let hook = match unmeasured.filter(|_| remote) {
            Some((m, i)) => Some(measure_when_whole(m.clone(), i.clone(), keep)),
            None => keep,
        };
        let (src, probe) = open_stream(
            stream,
            start_ms,
            cancel,
            hook.as_ref(),
            held,
            permission.as_ref(),
            renew.as_ref(),
        )?;
        let mut track = PreparedTrack::new(id.0, src, rate)?;
        if let Some(probe) = probe {
            track.set_buffer(probe);
        }
        if let Some((m, i)) = unmeasured.filter(|_| !remote) {
            m.submit(i, Input::File(std::path::PathBuf::from(&stream.url)));
        }
        let level = SongLevel {
            identity,
            hint_db: loudness,
        };
        Ok((track, level))
    };
    // A song kept from an earlier play needs no network, no address and no yt-dlp.
    if let Some((path, ext)) = disk.and_then(|d| d.lookup(key)) {
        let kept = StreamInfo {
            url: path.display().to_string(),
            ext: ext.to_string(),
            ..StreamInfo::default()
        };
        match build(&kept, AudioCache::loudness(&path)) {
            Ok(opened) => {
                log::info!("{key}: playing the copy kept on this PC");
                if let Some(label) = crate::quality::label(&kept) {
                    (report.quality)(label);
                }
                return Ok(opened);
            }
            Err(e) => {
                log::warn!("{key}: the kept copy cannot be played ({e}); forgetting it");
                if let Some(d) = disk {
                    d.remove(key);
                }
            }
        }
    }
    if permission.as_ref().is_some_and(|allow| !allow()) {
        return Err(Failure::Offline);
    }
    let cached = cache.lock().is_ok_and(|c| c.contains_key(key));
    let stream = resolve_cached(source, cache, key, false).map_err(|e| failure_from_source(&e))?;
    match build(&stream, stream.meta.loudness_db) {
        Ok(opened) => {
            remember(cache, key, &stream);
            (report.meta)(stream.meta.clone());
            if let Some(label) = crate::quality::label(&stream) {
                (report.quality)(label);
            }
            Ok(opened)
        }
        Err(AudioError::UrlExpired(code)) => {
            // The server refused this URL (stale, or refused for these headers): drop it and
            // resolve again, once.
            forget(cache, key);
            // An address asked for a moment ago is not stale. YouTube refuses fresh addresses like this when it has
            // limited the visitor id they were asked for: it serves the first part of each song, then nothing (HTTP
            // 403), and the id is kept between runs, so every song stops after a few seconds. A new id ends it.
            if cached {
                log::warn!(
                    "{key}: the server refused the stream URL (HTTP {code}); resolving again"
                );
            } else {
                log::warn!(
                    "{key}: the server refused a stream URL just resolved (HTTP {code}); renewing the visitor id and \
                     resolving again"
                );
                pyxee_sources::innertube::forget_visitor_data();
            }
            if permission.as_ref().is_some_and(|allow| !allow()) {
                return Err(Failure::Offline);
            }
            let fresh =
                resolve_cached(source, cache, key, true).map_err(|e| failure_from_source(&e))?;
            match build(&fresh, fresh.meta.loudness_db) {
                Ok(opened) => {
                    remember(cache, key, &fresh);
                    (report.meta)(fresh.meta.clone());
                    if let Some(label) = crate::quality::label(&fresh) {
                        (report.quality)(label);
                    }
                    Ok(opened)
                }
                Err(e) => Err(failure_from_audio(&e)),
            }
        }
        Err(e) => Err(failure_from_audio(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyxee_audio::gapless::GaplessSource;
    use pyxee_sources::{SearchFilter, SearchItem};

    /// A source whose every song is one local fixture, said to be `loudness` dB above the reference.
    struct Loud(Option<f64>);

    impl MusicSource for Loud {
        fn search(&self, _q: &str, _f: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
            Ok(Vec::new())
        }
        fn resolve_stream(&self, _key: &str) -> Result<StreamInfo, SourceError> {
            Ok(StreamInfo {
                url: pyxee_audio::test_fixtures()
                    .join("a_44k.wav")
                    .display()
                    .to_string(),
                ext: "wav".into(),
                meta: StreamMeta {
                    loudness_db: self.0,
                    ..StreamMeta::default()
                },
                ..StreamInfo::default()
            })
        }
        fn related(&self, _k: &str, _c: usize) -> Result<Vec<TrackInfo>, SourceError> {
            Ok(Vec::new())
        }
        fn suggest(&self, _p: &str) -> Result<Vec<String>, SourceError> {
            Ok(Vec::new())
        }
        fn supported_filters(&self) -> Vec<SearchFilter> {
            Vec::new()
        }
    }

    /// The loudest sample of the first second of the song `Loud(loudness)` opens as, levelled by `leveling`.
    fn peak(loudness: Option<f64>, leveling: &Leveling, key: &str) -> f32 {
        let cache: UrlCache = Arc::new(Mutex::new(HashMap::new()));
        let job = PrepareJob {
            id: EntryId(1),
            key,
            start_ms: 0,
            measure: None,
            held: false,
            permission: None,
            renew: None,
        };
        let nothing = |_: StreamMeta| {};
        let none = |_: String| {};
        let (mut track, level) = prepare(
            &Loud(loudness),
            &cache,
            None,
            48_000,
            &job,
            &Arc::new(AtomicBool::new(false)),
            &Reports {
                meta: &nothing,
                quality: &none,
            },
        )
        .unwrap_or_else(|_| panic!("the fixture opens"));
        track.set_gain(leveling.gain(None, level.hint_db));
        let mut g = GaplessSource::new();
        g.push(track);
        let mut out = vec![0f32; 48_000 * 2];
        assert_eq!(g.fill(&mut out), out.len());
        out.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    #[test]
    fn a_loud_song_is_opened_turned_down_and_only_when_levelling_is_on() {
        let on = Leveling::new(true);
        let plain = peak(None, &on, "yt:aaaaaaaaaaa");
        assert!(plain > 0.01, "the fixture has sound: {plain}");
        let down = peak(Some(6.0), &on, "yt:bbbbbbbbbbb");
        assert!(
            (down / plain - 0.501).abs() < 0.01,
            "6 dB down: {plain} -> {down}"
        );
        assert!((peak(Some(6.0), &Leveling::new(false), "yt:ccccccccccc") - plain).abs() < 1e-6);
        // At or below the reference, or unknown: untouched.
        assert!((peak(Some(-4.0), &on, "yt:ddddddddddd") - plain).abs() < 1e-6);
        assert!((peak(Some(0.0), &on, "yt:eeeeeeeeeee") - plain).abs() < 1e-6);
    }
}
