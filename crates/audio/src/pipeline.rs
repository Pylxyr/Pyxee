//! The playback pipeline: a producer thread decodes queued tracks (gaplessly) into a small buffer,
//! the output device drains it through a `Consumer`, and a `HeardTracker` turns "frames the device
//! consumed" into track-start/track-end events. Flushing is instant (skip, seek, stop).
//!
//! Lock order is always `source`, then `inner` or `pending`; the device callback only ever takes `inner`. The engine
//! thread never waits for the producer: `push` and `clear_queued` leave a note in `pending` for it to apply, and `flush`
//! cancels a read that is waiting for the network (see `Pipeline::cancel_token`).

use crate::CHANNELS;
use crate::analysis::TrackAnalysis;
use crate::eq::{EqControl, Equalizer};
use crate::gapless::{Event, FailKind, GaplessSource, PreparedTrack};
use crate::tune::{TuneControl, Tuner};
use pyxee_core::{EntryId, Heard, HeardTracker};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Output volume, 0-100, shared between the UI side (which sets it) and the audio callback.
/// The slider is perceptual, so the gain follows a curve (percent squared): 50% is a quarter of the
/// amplitude (-12 dB), which sounds like "half as loud" far better than a straight line would.
#[derive(Clone)]
pub struct Volume {
    percent: Arc<AtomicU32>,
    /// A multiplier in thousandths (1000 = unchanged) that the sleep timer uses to fade out; it never
    /// touches the user's volume setting.
    fade_permille: Arc<AtomicU32>,
    /// Another multiplier in thousandths, for the system lowering the music under something else for a moment (on
    /// Android, a navigation prompt asking for audio focus "may duck"). Apart from `fade_permille` so a sleep timer
    /// fading out and a prompt coming and going never undo each other.
    duck_permille: Arc<AtomicU32>,
}

#[must_use]
pub fn gain_for_percent(percent: u8) -> f32 {
    let x = f32::from(percent.min(100)) / 100.0;
    x * x
}

impl Volume {
    #[must_use]
    pub fn new(percent: u8) -> Self {
        Self {
            percent: Arc::new(AtomicU32::new(u32::from(percent.min(100)))),
            fade_permille: Arc::new(AtomicU32::new(1000)),
            duck_permille: Arc::new(AtomicU32::new(1000)),
        }
    }
    pub fn set_percent(&self, percent: u8) {
        self.percent
            .store(u32::from(percent.min(100)), Ordering::Relaxed);
    }
    #[must_use]
    pub fn percent(&self) -> u8 {
        self.percent.load(Ordering::Relaxed) as u8
    }
    /// 1.0 = no fade, 0.0 = silent. Values outside 0..=1 are clamped.
    pub fn set_fade(&self, factor: f32) {
        let f = if factor.is_finite() {
            factor.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.fade_permille
            .store((f * 1000.0).round() as u32, Ordering::Relaxed);
    }
    #[must_use]
    pub fn fade(&self) -> f32 {
        self.fade_permille.load(Ordering::Relaxed) as f32 / 1000.0
    }
    /// 1.0 = not ducked, 0.0 = silent. Values outside 0..=1 (and NaN) are taken as 1.0 or clamped, like `set_fade`.
    /// The change is ramped across the next buffer like any volume change, so it never clicks.
    pub fn set_duck(&self, factor: f32) {
        let f = if factor.is_finite() {
            factor.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.duck_permille
            .store((f * 1000.0).round() as u32, Ordering::Relaxed);
    }
    #[must_use]
    pub fn duck(&self) -> f32 {
        self.duck_permille.load(Ordering::Relaxed) as f32 / 1000.0
    }
    #[must_use]
    pub fn gain(&self) -> f32 {
        gain_for_percent(self.percent()) * self.fade() * self.duck()
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self::new(100)
    }
}

/// How one song goes into the next, shared between the UI side (which sets it) and the producer thread (which reads it
/// each time it fills the buffer): a crossfade of a fixed length (0 is off: songs join gaplessly, as they always did),
/// and automix, which chooses for each measured pair (see `crate::automix`) and falls back to the crossfade for a pair
/// that is not measured. Either only applies where one song follows another by itself; a skip, a seek or a stop is
/// always instant.
#[derive(Clone, Default)]
pub struct Crossfade {
    ms: Arc<AtomicU32>,
    automix: Arc<AtomicBool>,
}

impl Crossfade {
    /// The longest crossfade offered, in seconds.
    pub const MAX_SECS: u8 = 12;

    #[must_use]
    pub fn new(secs: u8) -> Self {
        let c = Self::default();
        c.set_secs(secs);
        c
    }
    /// Seconds, 0 (off) to `MAX_SECS`; more is taken as the longest.
    pub fn set_secs(&self, secs: u8) {
        self.ms.store(
            u32::from(secs.min(Self::MAX_SECS)) * 1000,
            Ordering::Relaxed,
        );
    }
    #[must_use]
    pub fn secs(&self) -> u8 {
        (self.ms() / 1000) as u8
    }
    #[must_use]
    pub fn ms(&self) -> u32 {
        self.ms.load(Ordering::Relaxed)
    }
    pub fn set_automix(&self, on: bool) {
        self.automix.store(on, Ordering::Relaxed);
    }
    #[must_use]
    pub fn automix(&self) -> bool {
        self.automix.load(Ordering::Relaxed)
    }
}

/// Seconds of audio kept decoded ahead of the device.
const BUFFER_SECS: usize = 2;
const CHUNK_SAMPLES: usize = 4096;
/// The longest the producer sleeps with a full buffer or with nothing queued. Every change that matters wakes it
/// at once; these only bound the harm if a wake-up were ever missed.
const FULL_LIMIT: Duration = Duration::from_millis(250);
const IDLE_LIMIT: Duration = Duration::from_millis(500);
/// With a full buffer the producer waits until this fraction of it (1/4: half a second of audio) is free,
/// then fills it up in one go, so playing costs a few wake-ups a second instead of one per chunk.
const REFILL_DIVISOR: usize = 4;
/// While a stream it needs is still downloading, the producer looks again this often (the download does not wake it).
const DOWNLOAD_POLL: Duration = Duration::from_millis(50);
/// When a stream runs dry the sound fades out over its last this-many ms instead of stopping on a sample (a click), and
/// fades back in over as long when it returns.
pub const CUT_FADE_MS: u32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeEvent {
    /// A track became audible or finished being heard.
    Heard(Heard),
    /// A track stopped producing audio (decode error, expired URL, empty).
    Failed {
        id: EntryId,
        kind: FailKind,
        message: String,
        /// Frames of the track that played before it failed (where to resume from).
        frames_emitted: u64,
    },
    /// The thread that decodes audio panicked and is gone: nothing more will be decoded until the pipeline is rebuilt.
    ProducerFailed { message: String },
}

/// The text of a panic payload (`catch_unwind`'s error), for the log and for a notice.
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string())
}

struct Inner {
    buf: VecDeque<f32>,
    tracker: HeardTracker,
    consumed: u64,
    /// Frames of silence handed to the device since the last real sample. They push the samples before them through
    /// the device's latency; without counting them, the last song of the queue would never be heard to its end.
    silence: u64,
    tx: Sender<PipeEvent>,
    /// The gain applied to the previous buffer; the next one ramps from here to the current target.
    gain: f32,
    /// The equalizer, between the buffer and the volume. It runs here, in the device callback, so that moving a band is
    /// heard at once instead of after the 2 s of audio that are already decoded.
    eq: Equalizer,
    /// Tempo and pitch, between the buffer and the equalizer (see `crate::tune`). With both at normal it copies the
    /// samples as they are.
    tuner: Tuner,
    /// The level the sound is let through at, 1 but at a cut: it falls to 0 over the last `CUT_FADE_MS` before a stream
    /// that is still downloading runs dry, and climbs back as fast once it returns.
    envelope: f32,
}

/// Something the engine thread wants done to the source, which only the producer thread may touch while it reads.
enum Change {
    Push(Box<PreparedTrack>),
    ClearQueued,
    Gain {
        id: u64,
        gain: f32,
        glide_ms: u32,
    },
    Analysis {
        id: u64,
        analysis: Arc<TrackAnalysis>,
    },
}

/// What the producer thread sleeps on, on every OS: it blocks until something changes (a track was queued, the buffer
/// has room again, the pipeline is dropped), so an idle player wakes it a few times a second instead of every few
/// milliseconds (on Windows it used to poll about 200 times a second).
struct Wake {
    epoch: Mutex<u64>,
    cv: Condvar,
    /// The producer is waiting for room in the buffer: the device side wakes it once there is enough.
    space_wanted: AtomicBool,
    /// How many times the producer's loop has run (an idle pipeline keeps this nearly still).
    runs: AtomicU64,
}

impl Wake {
    fn new() -> Self {
        Self {
            epoch: Mutex::new(0),
            cv: Condvar::new(),
            space_wanted: AtomicBool::new(false),
            runs: AtomicU64::new(0),
        }
    }

    /// Something the producer must look at changed.
    fn notify(&self) {
        *lock(&self.epoch) += 1;
        self.cv.notify_one();
    }

    /// Taken before the producer looks at its work: a `notify` after this makes the next `wait` return at once.
    fn epoch(&self) -> u64 {
        self.runs.fetch_add(1, Ordering::Relaxed);
        *lock(&self.epoch)
    }

    /// Waits for a `notify` since `seen`, but not longer than `limit`.
    fn wait(&self, seen: u64, limit: Duration) {
        let g = lock(&self.epoch);
        if *g == seen {
            drop(self.cv.wait_timeout(g, limit));
        }
    }

    /// Like `wait`, for a full buffer: the device side calls `space_freed` once enough has been played.
    fn wait_for_space(&self, seen: u64, limit: Duration) {
        self.space_wanted.store(true, Ordering::Relaxed);
        self.wait(seen, limit);
    }

    /// The device took audio out of the buffer: wake a producer that waits for room, once there is enough of it.
    fn space_freed(&self, free: usize, enough: usize) {
        if free >= enough
            && self.space_wanted.load(Ordering::Relaxed)
            && self.space_wanted.swap(false, Ordering::Relaxed)
        {
            self.notify();
        }
    }
}

struct Shared {
    wake: Wake,
    source: Mutex<GaplessSource>,
    /// How many seeks or skips are waiting for `source`: the producer leaves it free between its reads meanwhile.
    source_wanted: AtomicUsize,
    /// Changes waiting for the producer (taken only briefly; never held while reading).
    pending: Mutex<Vec<Change>>,
    inner: Mutex<Inner>,
    paused: AtomicBool,
    stop: AtomicBool,
    /// Set while a flush (or the drop) waits for the producer: reads that are waiting for the network give up.
    cancel: Arc<AtomicBool>,
    /// The producer stopped short because a stream it needs is not downloaded far enough (`GaplessSource::waiting`):
    /// once the buffer runs out the sound is cut, not stuttered.
    waiting: AtomicBool,
    queued_tracks: AtomicUsize,
    underruns: AtomicU64,
    volume: Volume,
    crossfade: Crossfade,
    rate: u32,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Takes the source lock for a seek or a skip, waiting a moment for the producer to let go of it. `None`: it did not
/// (it is waiting on a stalled stream), and the caller flushes and opens the song again instead.
fn lock_source_soon(s: &Shared) -> Option<MutexGuard<'_, GaplessSource>> {
    // A mutex goes to whoever asks first, and a producer with room to fill asks again at once, so on a busy machine
    // it would win every time. While this waits it keeps away from the lock between its reads.
    struct Waiting<'a>(&'a AtomicUsize);
    impl Drop for Waiting<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }
    s.source_wanted.fetch_add(1, Ordering::Relaxed);
    let _waiting = Waiting(&s.source_wanted);
    let deadline = Instant::now() + Duration::from_millis(200);
    loop {
        match s.source.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return None;
                }
                thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

pub struct Pipeline {
    shared: Arc<Shared>,
    producer: Option<JoinHandle<()>>,
}

/// Handed to the output device; `pull` is called from the audio callback.
#[derive(Clone)]
pub struct Consumer {
    shared: Arc<Shared>,
}

impl Pipeline {
    #[must_use]
    pub fn new(rate: u32, tx: Sender<PipeEvent>, volume: Volume) -> Self {
        Self::with_crossfade(rate, tx, volume, Crossfade::default())
    }

    /// Like `new`, with a crossfade between songs that follows `crossfade` as it changes.
    #[must_use]
    pub fn with_crossfade(
        rate: u32,
        tx: Sender<PipeEvent>,
        volume: Volume,
        crossfade: Crossfade,
    ) -> Self {
        Self::with_controls(rate, tx, volume, crossfade, EqControl::default())
    }

    /// Like `with_crossfade`, with the equalizer settings the listener changes through `eq` (see `crate::eq`).
    #[must_use]
    pub fn with_controls(
        rate: u32,
        tx: Sender<PipeEvent>,
        volume: Volume,
        crossfade: Crossfade,
        eq: EqControl,
    ) -> Self {
        Self::with_tuning(rate, tx, volume, crossfade, eq, TuneControl::default())
    }

    /// Like `with_controls`, with the tempo and pitch the listener changes through `tune` (see `crate::tune`).
    #[must_use]
    pub fn with_tuning(
        rate: u32,
        tx: Sender<PipeEvent>,
        volume: Volume,
        crossfade: Crossfade,
        eq: EqControl,
        tune: TuneControl,
    ) -> Self {
        let shared = Arc::new(Shared {
            wake: Wake::new(),
            source: Mutex::new(GaplessSource::new()),
            source_wanted: AtomicUsize::new(0),
            pending: Mutex::new(Vec::new()),
            inner: Mutex::new(Inner {
                // Room for all of it now, so the producer never grows it while it holds the lock the audio thread takes.
                buf: VecDeque::with_capacity(rate as usize * CHANNELS * BUFFER_SECS),
                tracker: HeardTracker::new(0),
                consumed: 0,
                silence: 0,
                tx,
                gain: volume.gain(),
                eq: Equalizer::new(rate, eq),
                tuner: Tuner::new(rate, tune),
                envelope: 1.0,
            }),
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            cancel: Arc::new(AtomicBool::new(false)),
            waiting: AtomicBool::new(false),
            queued_tracks: AtomicUsize::new(0),
            underruns: AtomicU64::new(0),
            volume,
            crossfade,
            rate,
        });
        let s = Arc::clone(&shared);
        let producer = spawn_named("pyxee-decode", move || {
            // A panic in a decoder must not leave the player silent without a word: say so, and let the engine tell
            // the listener. (The panic hook has already logged it with a backtrace.)
            if let Err(payload) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| produce(&s)))
            {
                let message = panic_message(payload.as_ref());
                log::error!("the audio producer thread panicked: {message}");
                let _ = lock(&s.inner)
                    .tx
                    .send(PipeEvent::ProducerFailed { message });
            }
        });
        Self {
            shared,
            producer: Some(producer),
        }
    }

    #[must_use]
    pub fn consumer(&self) -> Consumer {
        Consumer {
            shared: Arc::clone(&self.shared),
        }
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        self.shared.rate
    }

    /// Hand this to `HttpRangeSource::open_with_cancel`: while a flush is under way, a read of that source that is
    /// still waiting for data stops (it would otherwise hold the source lock for as long as the stream stalls).
    #[must_use]
    pub fn cancel_token(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shared.cancel)
    }

    /// Queues a prepared track to follow whatever is already queued. Does not wait for the producer, which may be
    /// stuck reading a stalled stream: the track joins the queue as soon as it is free.
    pub fn push(&self, t: PreparedTrack) {
        lock(&self.shared.pending).push(Change::Push(Box::new(t)));
        self.shared.wake.notify();
    }

    /// Drops tracks queued behind the current one (e.g. a cancelled prefetch); playback continues. Like `push`, it
    /// takes effect when the producer next looks, and never waits for it.
    pub fn clear_queued(&self) {
        lock(&self.shared.pending).push(Change::ClearQueued);
        self.shared.wake.notify();
    }

    /// Changes the level of a track that was pushed (see `GaplessSource::set_track_gain`). Like `push`, it takes
    /// effect when the producer next looks, and never waits for it. A track that is gone is left alone.
    pub fn set_track_gain(&self, id: EntryId, gain: f32, glide_ms: u32) {
        lock(&self.shared.pending).push(Change::Gain {
            id: id.0,
            gain,
            glide_ms,
        });
        self.shared.wake.notify();
    }

    /// Gives a track that was pushed what was measured of its song, for automix (see
    /// `GaplessSource::set_track_analysis`). Like `push`, it never waits for the producer.
    pub fn set_track_analysis(&self, id: EntryId, analysis: Arc<TrackAnalysis>) {
        lock(&self.shared.pending).push(Change::Analysis { id: id.0, analysis });
        self.shared.wake.notify();
    }

    /// Drops everything queued and everything already buffered, immediately.
    pub fn flush(&self) {
        // The producer holds the source lock while it reads, and a read can wait on a stalled stream for a
        // long time: tell it to give up before asking for the lock.
        self.shared.cancel.store(true, Ordering::SeqCst);
        let mut src = lock(&self.shared.source);
        *src = GaplessSource::new();
        lock(&self.shared.pending).clear();
        self.shared.cancel.store(false, Ordering::SeqCst);
        let mut inner = lock(&self.shared.inner);
        inner.buf.clear();
        inner.consumed = 0;
        inner.tracker.reset(0);
        inner.eq.reset();
        inner.tuner.reset();
        inner.envelope = 1.0;
        self.shared.waiting.store(false, Ordering::Relaxed);
        self.shared.queued_tracks.store(0, Ordering::Relaxed);
        drop(inner);
        drop(src);
        self.shared.wake.notify();
    }

    /// How many times the producer thread's loop has run since the pipeline was made (a test hook: an idle pipeline
    /// must keep this nearly still).
    #[must_use]
    pub fn producer_runs(&self) -> u64 {
        self.shared.wake.runs.load(Ordering::Relaxed)
    }

    /// Seeks the track that is playing inside its open source, without re-opening it: the decoded-ahead audio is
    /// dropped, tracks queued behind it stay queued, and the track is announced as started again at the new position.
    /// `false` (nothing was changed that a flush does not repair): the track is not the one playing, its source cannot
    /// seek in place, or the producer is busy (a stalled stream), and the caller flushes and re-opens it instead.
    #[must_use]
    pub fn seek_in_place(&self, id: EntryId, ms: u64) -> bool {
        // Not `cancel`: unlike a flush this must not break the read that is under way. A producer that is waiting for
        // the network holds the lock for as long as that takes, so give up after a moment.
        let Some(mut src) = lock_source_soon(&self.shared) else {
            return false;
        };
        if let Err(e) = src.seek_current(id.0, ms) {
            log::debug!("seek in place not possible: {e}");
            return false;
        }
        // The producer holds the source lock while it adds to the buffer and the tracker, so with it held here no
        // sample of the old position can be added after this clear. Lock order: source, then inner (as everywhere).
        let mut inner = lock(&self.shared.inner);
        inner.buf.clear();
        inner.consumed = 0;
        inner.tracker.reset(0);
        inner.eq.reset();
        inner.tuner.reset();
        inner.envelope = 1.0;
        true
    }

    /// Skips to the track `id` that was prepared and queued behind the one that is playing: what is playing and what
    /// was decoded ahead are dropped, and `id` starts at once, already opened and partly decoded. Like
    /// `seek_in_place`, `false` means nothing was changed that a flush does not repair: the track is not queued, or the
    /// producer is busy (a stalled stream), and the caller flushes and opens it the slow way.
    #[must_use]
    pub fn skip_to_queued(&self, id: EntryId) -> bool {
        let Some(mut src) = lock_source_soon(&self.shared) else {
            return false;
        };
        // The track may have been pushed a moment ago and not yet reached the queue.
        apply_pending(&self.shared, &mut src);
        if !src.skip_to_queued(id.0) {
            return false;
        }
        // The producer holds the source lock while it adds to the buffer and the tracker, so with it held here no
        // sample of the old track can be added after this clear. Lock order: source, then inner (as everywhere).
        let mut inner = lock(&self.shared.inner);
        inner.buf.clear();
        inner.consumed = 0;
        inner.tracker.reset(0);
        inner.eq.reset();
        inner.tuner.reset();
        inner.envelope = 1.0;
        drop(inner);
        self.shared
            .queued_tracks
            .store(src.queued(), Ordering::Relaxed);
        drop(src);
        self.shared.wake.notify();
        true
    }

    /// The next sound fades in over `CUT_FADE_MS`, as after a cut: for a song opened again in the middle (where it
    /// went silent before), which would otherwise begin on whatever sample it is at.
    pub fn fade_in(&self) {
        lock(&self.shared.inner).envelope = 0.0;
    }

    /// While paused the device gets silence and nothing is consumed, so nothing "plays".
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    /// The audible track and how many ms of it have actually been heard.
    #[must_use]
    pub fn heard_position(&self) -> Option<(EntryId, u64)> {
        let inner = lock(&self.shared.inner);
        inner
            .tracker
            .position()
            .map(|(id, frames)| (id, frames * 1000 / u64::from(self.shared.rate)))
    }

    /// The sound has run out because a stream that is still downloading is not far enough along: the song is cut
    /// (silent) until `crate::gapless::READY_SECS` of it are downloaded ahead.
    #[must_use]
    pub fn starving(&self) -> bool {
        self.shared.waiting.load(Ordering::Relaxed)
            && !self.shared.paused.load(Ordering::Relaxed)
            && lock(&self.shared.inner).buf.is_empty()
    }

    #[must_use]
    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.notify();
        self.shared.cancel.store(true, Ordering::SeqCst);
        if let Some(h) = self.producer.take() {
            let _ = h.join();
        }
    }
}

/// Applies what `push` and `clear_queued` left, in order. The caller holds the source lock.
fn apply_pending(s: &Shared, src: &mut GaplessSource) {
    let changes = std::mem::take(&mut *lock(&s.pending));
    for change in changes {
        match change {
            Change::Push(t) => src.push(*t),
            Change::ClearQueued => src.clear_queued(),
            Change::Gain { id, gain, glide_ms } => {
                src.set_track_gain(id, gain, glide_ms);
            }
            Change::Analysis { id, analysis } => {
                src.set_track_analysis(id, analysis);
            }
        }
    }
    s.queued_tracks.store(src.queued(), Ordering::Relaxed);
}

fn produce(s: &Shared) {
    let cap = s.rate as usize * CHANNELS * BUFFER_SECS;
    let mut tmp = vec![0f32; CHUNK_SAMPLES];
    loop {
        // The epoch comes first and `stop` after it: `Drop` sets `stop` and then notifies, so either this epoch already
        // counts that notify (and `stop` is visible), or the next wait sees a newer epoch and returns at once.
        let seen = s.wake.epoch();
        if s.stop.load(Ordering::Relaxed) {
            break;
        }
        let free = cap.saturating_sub(lock(&s.inner).buf.len());
        if free < CHUNK_SAMPLES {
            // Nothing to decode yet (the buffer is full, or paused), but queue changes must not wait for room.
            let mut busy = false;
            if !lock(&s.pending).is_empty() {
                match s.source.try_lock() {
                    Ok(mut src) => apply_pending(s, &mut src),
                    Err(_) => busy = true,
                }
            }
            if busy {
                thread::sleep(Duration::from_millis(5));
            } else {
                s.wake.wait_for_space(seen, FULL_LIMIT);
            }
            continue;
        }
        if s.source_wanted.load(Ordering::Relaxed) > 0 {
            thread::sleep(Duration::from_millis(5)); // a seek or skip is waiting for the lock: see `lock_source_soon`
        }
        let mut src = lock(&s.source);
        apply_pending(s, &mut src);
        let n = src.fill_auto(&mut tmp, s.crossfade.ms(), s.crossfade.automix());
        let events = src.drain_events();
        let waiting = src.waiting();
        s.queued_tracks.store(src.queued(), Ordering::Relaxed);
        if s.cancel.load(Ordering::SeqCst) {
            // A flush is waiting for the lock and throws all of this away. A track whose read it just
            // cancelled must not be reported as failed either.
            drop(src);
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        if n == 0 && events.is_empty() {
            drop(src);
            s.waiting.store(waiting, Ordering::Relaxed);
            s.wake
                .wait(seen, if waiting { DOWNLOAD_POLL } else { IDLE_LIMIT });
            continue;
        }
        let mut inner = lock(&s.inner);
        inner.buf.extend(&tmp[..n]);
        // Under the inner lock, together with the samples: the device side never sees "waiting" with samples that
        // came after it, or the other way round.
        s.waiting.store(waiting, Ordering::Relaxed);
        for e in events {
            match e {
                Event::Started { id, at_frame } => {
                    inner.tracker.track_started(EntryId(id), at_frame);
                }
                Event::Finished { id, at_frame, .. } => {
                    inner.tracker.track_ended(EntryId(id), at_frame);
                }
                Event::Timing {
                    id,
                    at_frame,
                    song_frame,
                    rate,
                } => {
                    inner
                        .tracker
                        .track_timing(EntryId(id), at_frame, song_frame, rate);
                }
                Event::Failed {
                    id,
                    kind,
                    message,
                    frames_emitted,
                    at_frame,
                } => {
                    inner.tracker.track_failed(EntryId(id), at_frame);
                    let _ = inner.tx.send(PipeEvent::Failed {
                        id: EntryId(id),
                        kind,
                        message,
                        frames_emitted,
                    });
                }
            }
        }
    }
}

/// Fades the sound out over the last `CUT_FADE_MS` before the buffer runs dry while the producer waits for a download
/// (`waiting`), and back in as fast when sound returns, so a stream that stalls stops and restarts without a click.
/// Otherwise (and normally) it leaves the samples alone.
/// `envelope` is the level the last frame was let through at, `left` the frames still in the buffer after `out`.
fn cut_envelope(envelope: &mut f32, left: usize, out: &mut [f32], waiting: bool, rate: u32) {
    #[allow(clippy::float_cmp)] // 1.0 is set exactly and means "untouched"
    if !waiting && *envelope == 1.0 {
        return;
    }
    let fade = (rate * CUT_FADE_MS / 1000).max(1) as usize;
    let frames = out.len() / CHANNELS;
    let step = 1.0 / fade as f32;
    let mut g = *envelope;
    for (i, frame) in out.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
        // Frames of sound still to come after this one before the buffer is empty.
        let to_come = left + (frames - 1 - i);
        let target = if waiting && to_come < fade {
            to_come as f32 / fade as f32
        } else {
            1.0
        };
        g = if target < g {
            target
        } else {
            (g + step).min(target)
        };
        for sample in frame {
            *sample *= g;
        }
    }
    *envelope = if waiting && left == 0 { 0.0 } else { g };
}

impl Consumer {
    /// Fills `out` (interleaved stereo) from the buffer, padding with silence on underrun.
    /// `latency_frames` is how long the device takes to actually sound what it was just given.
    /// Returns the number of real (non-padding) samples.
    pub fn pull(&self, out: &mut [f32], latency_frames: u64) -> usize {
        let s = &*self.shared;
        if s.paused.load(Ordering::Relaxed) {
            out.fill(0.0);
            return 0;
        }
        let mut inner = lock(&s.inner);
        // Tempo and pitch: `taken` is how much of the buffer went by (song time), `n` how much sound came out of it.
        let inner = &mut *inner;
        let filled = inner.tuner.fill(&mut inner.buf, out);
        let n = filled.written;
        let cap = s.rate as usize * CHANNELS * BUFFER_SECS;
        s.wake
            .space_freed(cap.saturating_sub(inner.buf.len()), cap / REFILL_DIVISOR);
        out[n..].fill(0.0);
        let waiting = s.waiting.load(Ordering::Relaxed);
        let left = inner.buf.len() / CHANNELS;
        cut_envelope(&mut inner.envelope, left, &mut out[..n], waiting, s.rate);
        inner.eq.process(&mut out[..n]);
        // Volume: ramp across this buffer so a change never clicks.
        let target = s.volume.gain();
        let from = inner.gain;
        // The gain is set to exact values (a target, or 1.0 for "untouched"): equal means the ramp can be skipped.
        #[allow(clippy::float_cmp)]
        let ramp_needed = n > 0 && (from != target || target != 1.0);
        if ramp_needed {
            let frames = (n / CHANNELS) as f32;
            for (i, frame) in out[..n]
                .as_chunks_mut::<CHANNELS>()
                .0
                .iter_mut()
                .enumerate()
            {
                let g = from + (target - from) * ((i + 1) as f32 / frames);
                for sample in frame {
                    *sample *= g;
                }
            }
        }
        // While silent, follow the setting; the ramp is only for changes during continuous sound.
        // (Otherwise the first buffer of the next track would ramp down from full volume: a loud blip.)
        inner.gain = target;
        if n < out.len() && s.queued_tracks.load(Ordering::Relaxed) > 0 {
            s.underruns.fetch_add(1, Ordering::Relaxed);
        }
        let padded = ((out.len() - n) / CHANNELS) as u64;
        inner.silence = if n == 0 {
            inner.silence.saturating_add(padded)
        } else {
            padded
        };
        inner.consumed += (filled.taken / CHANNELS) as u64;
        // What is still on its way to the speakers is the latency, less the silence queued behind the last sample; in
        // song time, which with tempo is not the same, plus what the stretcher still holds.
        let unheard = inner
            .tuner
            .song_frames(latency_frames.saturating_sub(inner.silence))
            + inner.tuner.lag_frames();
        inner.tracker.set_latency(unheard);
        let consumed = inner.consumed;
        let heard = inner.tracker.advance(consumed);
        for h in heard {
            let _ = inner.tx.send(PipeEvent::Heard(h));
        }
        n
    }
}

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
mod tests {
    use super::*;

    /// Left exactly as it was: the envelope must not touch a sample outside its fade, not even by a rounding error.
    fn untouched(g: f32) -> bool {
        g.to_bits() == 1.0f32.to_bits()
    }

    const RATE: u32 = 48_000;
    const FADE: usize = (RATE * CUT_FADE_MS / 1000) as usize;

    /// Plays `frames` frames of full-level sound in pulls of `pull` frames with `waiting` set, from a buffer holding
    /// `held` frames: the levels it let through, one per frame.
    fn pulls(
        envelope: &mut f32,
        held: usize,
        frames: usize,
        pull: usize,
        waiting: bool,
    ) -> Vec<f32> {
        let mut left = held;
        let mut levels = Vec::new();
        while levels.len() < frames {
            let n = pull
                .min(frames - levels.len())
                .min(left.max(if waiting { 0 } else { pull }));
            if n == 0 {
                break;
            }
            let mut out = vec![1.0; n * CHANNELS];
            left = left.saturating_sub(n);
            cut_envelope(envelope, left, &mut out, waiting, RATE);
            levels.extend(out.iter().step_by(CHANNELS));
        }
        levels
    }

    #[test]
    fn a_stream_that_runs_dry_fades_out_on_its_last_frames_and_back_in_when_it_returns() {
        let mut env = 1.0;
        let out = pulls(&mut env, 2_000, 2_000, 480, true);
        assert_eq!(out.len(), 2_000);
        assert!(
            out[..2_000 - FADE].iter().all(|&g| untouched(g)),
            "untouched until the last {FADE} frames"
        );
        assert!(
            out[2_000 - FADE..].windows(2).all(|w| w[1] <= w[0]),
            "only goes down"
        );
        assert!(out[1_999] < 1e-6, "silent at the cut: {}", out[1_999]);
        let biggest_step = out
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            biggest_step <= 1.0 / FADE as f32 + 1e-6,
            "a ramp, not a step: {biggest_step}"
        );
        assert_eq!(env, 0.0);
        // The stream is back.
        let back = pulls(&mut env, 10_000, 1_000, 256, false);
        assert!(
            back[0] > 0.0 && back[0] < 0.01,
            "starts from silence: {}",
            back[0]
        );
        assert!(back.windows(2).all(|w| w[1] >= w[0]));
        assert!((back[FADE - 1] - 1.0).abs() < 1e-5 && back[FADE..].iter().all(|&g| untouched(g)));
        assert_eq!(env, 1.0, "untouched again");
    }

    #[test]
    fn sound_that_is_not_waiting_for_a_download_is_left_alone() {
        let mut env = 1.0;
        let out = pulls(&mut env, 1_000, 1_000, 333, false);
        assert!(out.iter().all(|&g| untouched(g)));
    }

    #[test]
    fn a_download_that_catches_up_in_the_middle_of_the_fade_comes_back_without_a_step() {
        let mut env = 1.0;
        // Waiting, with 100 frames left after this pull: the fade is under way.
        let mut out = vec![1.0; 100 * CHANNELS];
        cut_envelope(&mut env, 100, &mut out, true, RATE);
        let low = env;
        assert!(low < 1.0 && low > 0.0);
        // The producer is back: the level climbs from where it was.
        let mut out = vec![1.0; 100 * CHANNELS];
        cut_envelope(&mut env, 5_000, &mut out, false, RATE);
        assert!(out[0] >= low && out[0] - low <= 1.0 / FADE as f32 + 1e-6);
    }
}
