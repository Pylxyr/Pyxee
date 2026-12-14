//! Joins tracks sample-accurately. The next track is opened and pre-decoded while the
//! current one plays, so the boundary is just "keep copying from the next buffer".
//!
//! With a crossfade the boundary is a blend instead: during the last seconds of a song the queued one starts under it
//! and the two are mixed with an equal-power curve. That needs the exact end of the song, and a stream does not say
//! where it ends until the decoder has got there, so a track that knows its length (see
//! `PreparedTrack::set_duration_hint`) is decoded a little ahead of the listener near its end. A track whose length is
//! unknown, or a next song that is not queued yet, simply joins gaplessly as before.
//!
//! With automix on, each pair of measured songs gets its own way into the next (see `crate::automix`): a gapless join,
//! an outro mix, or a beat-matched mix for which the end of the first song is bent to the second one's tempo through a
//! time stretcher of its own (the second song always plays as it is). While a song is bent the source reports which
//! frame of it is heard at which output frame ([`Event::Timing`]), so positions stay in song time. The stream is then
//! split into low and high frequencies from its first sample (an all-pass, so nothing changes while it is not faded), so
//! that the bass can be handed over in the middle of a mix without the phase of the bass jumping at its edges.
//!
//! A streamed track carries a `BufferProbe` (see `PreparedTrack::set_buffer`): the source never reads into a part of a
//! stream that is not downloaded yet, so it never waits on the network while the producer holds it. A song starts, and
//! goes on after it ran dry, only once `READY_SECS` of it are downloaded ahead (or all of the rest is); while it plays
//! it is read as long as more than `GUARD_BYTES` are there. Until then `fill` hands out what it has and `waiting` says
//! why it stopped. The song queued behind the one heard is held back (only its start is downloaded) until the one heard
//! is downloaded to its end, or `LEAD_SECS` ahead.

use crate::analysis::TrackAnalysis;
use crate::automix::{self, Crossover, Limiter, MixKind, MixPlan, Transition};
use crate::decode::SampleSource;
use crate::http::BufferProbe;
use crate::resample::StreamResampler;
use crate::tune::{TuneControl, Tuner};
use crate::{AudioError, CHANNELS};
use std::collections::VecDeque;
use std::sync::Arc;

/// Pre-decode this much of a track before it is queued (frames at output rate / 4 ≈ 250 ms).
const PREFILL_DIVISOR: usize = 4;
/// A stream is only read while more than this is downloaded past the decoder: more than libav takes in one read (32 KiB,
/// `IO_BUF` in `pxdec.c`) and than one block of output decodes from, so a read never waits for the network.
pub const GUARD_BYTES: u64 = 64 * 1024;
/// Seconds of a song that must be downloaded ahead of the decoder before it starts, and before it goes on after it ran
/// dry: a stream that comes back slowly then plays in stretches of at least this long, not in stutters.
pub const READY_SECS: u64 = 3;
/// The song queued behind the one heard downloads its whole self only once the one heard has this much downloaded ahead
/// (or all of it): until then the bandwidth goes to what is heard.
pub const LEAD_SECS: u64 = 30;
/// The rate a stream of unknown length is taken to have when seconds are turned into bytes (320 kbps: more than any
/// stream played here, so a wait is never too short).
const FALLBACK_BYTES_PER_SEC: u64 = 40_000;
/// A song's stated length is only an estimate. The decoder starts reading ahead this many seconds before the earliest
/// point where a crossfade could begin, so a length that is a few seconds too long still finds the real end in time.
const WATCH_MARGIN_SECS: u64 = 8;
/// A crossfade never takes more than this share (1/3) of a song, so a short song keeps most of its own length (and a
/// song that ends in the middle of the fade is never mistaken for one that was cut off).
const MAX_FADE_DIVISOR: usize = 3;
/// A fade shorter than this (frames at output rate / 20 ≈ 50 ms) is not worth doing: the songs join gaplessly.
const MIN_FADE_DIVISOR: u64 = 20;
/// The most frames a bent song is played in one go (its speed is looked at again after each), and the frames an
/// automix mix is worked out in.
const BEND_BLOCK: usize = 1024;
const MIX_BLOCK: usize = 512;
/// A bent song whose mix is called off goes back to its own speed over this many seconds of it.
const UNBEND_SECS: f64 = 4.0;
/// A mix point passed by less than this (a block edge) still starts the mix; further (a seek landed past it) it is
/// left to the crossfade setting.
const LATE_SECS: f64 = 0.05;
/// After the overlap the limiter keeps working on the second song until it has let go, but not longer than this.
const RELEASE_CAP_SECS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `at_frame` is the cumulative output frame where the track begins.
    Started { id: u64, at_frame: u64 },
    /// `frames_emitted` counts frames handed to the output, not wall-clock time or reported duration.
    /// `at_frame` is the cumulative output frame where the track ends (exclusive).
    Finished {
        id: u64,
        frames_emitted: u64,
        at_frame: u64,
    },
    Failed {
        id: u64,
        kind: FailKind,
        message: String,
        /// Frames of this track that were produced before it failed.
        frames_emitted: u64,
        at_frame: u64,
    },
    /// From output frame `at_frame` on, the track `id` is heard at frame `song_frame` of its song (counted from where
    /// it was opened) and moves `rate` song frames per output frame. Only automix sends these: when it bends a song's
    /// tempo, and when it starts a song where its sound begins.
    Timing {
        id: u64,
        at_frame: u64,
        song_frame: u64,
        rate: f64,
    },
}

/// Why a track stopped producing audio, in terms a caller can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// The stream URL was rejected (HTTP 401/403/410): re-resolve and resume.
    Expired(u16),
    Network,
    /// The stream server answered HTTP 429: transient, like `Network`.
    RateLimited,
    Decode,
    /// The track decoded to nothing.
    Empty,
}

impl From<&AudioError> for FailKind {
    fn from(e: &AudioError) -> Self {
        match e {
            AudioError::UrlExpired(c) => FailKind::Expired(*c),
            AudioError::Network(_) => FailKind::Network,
            AudioError::RateLimited => FailKind::RateLimited,
            _ => FailKind::Decode,
        }
    }
}

/// A track that is opened, resampling-ready and partly decoded.
pub struct PreparedTrack {
    id: u64,
    src: Box<dyn SampleSource>,
    rs: StreamResampler,
    out_rate: u32,
    pending: Vec<f32>,
    pos: usize,
    src_done: bool,
    emitted: u64,
    scratch: Vec<f32>,
    /// How long the song is, if the caller knows (milliseconds), and where in it this track was opened.
    duration_ms: Option<u64>,
    start_ms: u64,
    /// What this song's level is multiplied by (volume levelling).
    gain: Gain,
    /// What was measured of the song, for automix.
    analysis: Option<Arc<TrackAnalysis>>,
    /// How much of a streamed song is downloaded ahead of its decoder (`None`: a file, always there).
    buffer: Option<BufferProbe>,
    /// It ran dry (or has not started): it is read again only once `READY_SECS` are downloaded ahead.
    starved: bool,
}

/// A song's own level. It can glide to a new value, so a song that is measured while it plays does not jump.
#[derive(Debug, Clone, Copy)]
struct Gain {
    now: f32,
    target: f32,
    /// How much `now` moves per frame on its way to `target`.
    step: f32,
}

impl Default for Gain {
    fn default() -> Self {
        Self {
            now: 1.0,
            target: 1.0,
            step: 0.0,
        }
    }
}

/// The most a song is ever turned up or down by levelling (20 dB).
const MAX_GAIN: f32 = 10.0;

impl Gain {
    fn clean(g: f32) -> Option<f32> {
        g.is_finite().then(|| g.clamp(0.0, MAX_GAIN))
    }

    #[allow(clippy::float_cmp)] // exact values: 1.0 means "leave the samples alone"
    fn apply(&mut self, samples: &mut [f32]) {
        if self.now == 1.0 && self.target == 1.0 {
            return;
        }
        for frame in samples.chunks_mut(CHANNELS) {
            if self.now != self.target {
                self.now = if self.now < self.target {
                    (self.now + self.step).min(self.target)
                } else {
                    (self.now - self.step).max(self.target)
                };
            }
            for s in frame {
                *s *= self.now;
            }
        }
    }
}

fn append_stereo(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    match channels {
        1 => out.extend(input.iter().flat_map(|&s| [s, s])),
        2 => out.extend_from_slice(input),
        n => {
            for f in input.chunks_exact(n) {
                out.extend_from_slice(&f[..2]);
            }
        }
    }
}

impl PreparedTrack {
    /// Does the slow work (resampler setup and first decode) up front.
    pub fn new(id: u64, src: Box<dyn SampleSource>, out_rate: u32) -> Result<Self, AudioError> {
        let rs = StreamResampler::new(src.sample_rate(), out_rate)?;
        let mut t = Self {
            id,
            src,
            rs,
            out_rate,
            pending: Vec::new(),
            pos: 0,
            src_done: false,
            emitted: 0,
            scratch: Vec::new(),
            duration_ms: None,
            start_ms: 0,
            gain: Gain::default(),
            analysis: None,
            buffer: None,
            starved: false,
        };
        let target = out_rate as usize * CHANNELS / PREFILL_DIVISOR;
        while !t.src_done && t.pending.len() < target {
            t.decode_more()?;
        }
        Ok(t)
    }

    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Tells the track how long its song is and where in it this track was opened (`start_ms`, 0 for a track that
    /// starts at the beginning). A crossfade needs this to know when the end is near; without it the track is only
    /// ever joined gaplessly. A length of 0 counts as unknown.
    pub fn set_duration_hint(&mut self, duration_ms: Option<u64>, start_ms: u64) {
        self.duration_ms = duration_ms.filter(|d| *d > 0);
        self.start_ms = start_ms;
    }

    /// Multiplies this song's level by `gain` wherever it is heard: alone, joined to the next or in a crossfade. A
    /// gain above 1 turns it up, which the caller must only ask for when the song's peaks leave room (see levelling).
    /// Anything that is not a number is ignored.
    pub fn set_gain(&mut self, gain: f32) {
        if let Some(g) = Gain::clean(gain) {
            self.gain = Gain {
                now: g,
                target: g,
                step: 0.0,
            };
        }
    }

    /// Moves this song's level to `gain` over `ms` of the song (0: at once), for a song that is already heard.
    pub fn glide_gain(&mut self, gain: f32, ms: u32) {
        let Some(g) = Gain::clean(gain) else { return };
        let frames = (u64::from(ms) * u64::from(self.out_rate) / 1000).max(1) as f32;
        self.gain.target = g;
        self.gain.step = (g - self.gain.now).abs() / frames;
        if ms == 0 {
            self.gain.now = g;
        }
    }

    /// The download this track reads from (see the module notes). From now on it starts, and goes on after it runs
    /// dry, only once `READY_SECS` of it are downloaded ahead.
    pub fn set_buffer(&mut self, probe: BufferProbe) {
        self.buffer = Some(probe);
        self.starved = true;
    }

    /// Bytes of the stream that make `secs` of the song, from its size and length (or `FALLBACK_BYTES_PER_SEC`).
    fn bytes_for(&self, secs: u64, total: u64) -> u64 {
        match self.duration_ms.or_else(|| self.src.duration_ms()) {
            Some(ms) if ms >= 1000 => total.saturating_mul(secs * 1000) / ms,
            _ => FALLBACK_BYTES_PER_SEC * secs,
        }
    }

    /// Whether the next `samples` can be produced without waiting for the network. A track that runs dry here is
    /// `starved` until `READY_SECS` are downloaded ahead again.
    fn flowing(&mut self, samples: usize) -> bool {
        let Some(probe) = &self.buffer else {
            return true;
        };
        if self.src_done || (!self.starved && self.pending.len() - self.pos >= samples) {
            return true;
        }
        let ahead = probe.ahead();
        let total = probe.total();
        let ok = ahead.to_end
            || ahead.failed
            || ahead.bytes
                >= if self.starved {
                    self.bytes_for(READY_SECS, total).max(GUARD_BYTES)
                } else {
                    GUARD_BYTES
                };
        self.starved = !ok;
        ok
    }

    /// Downloaded to its end, or far enough ahead that the song queued behind it may have the bandwidth.
    fn settled(&self) -> bool {
        let Some(probe) = &self.buffer else {
            return true;
        };
        let ahead = probe.ahead();
        ahead.to_end || ahead.failed || ahead.bytes >= self.bytes_for(LEAD_SECS, probe.total())
    }

    fn hold(&self, held: bool) {
        if let Some(probe) = &self.buffer {
            probe.set_held(held);
        }
    }

    /// What was measured of this track's song (see `crate::analysis`): automix needs it for the song and the next.
    pub fn set_analysis(&mut self, analysis: Arc<TrackAnalysis>) {
        self.analysis = Some(analysis);
    }

    /// Where in its song the track was opened, in frames.
    fn start_frames(&self) -> u64 {
        self.start_ms * u64::from(self.out_rate) / 1000
    }

    /// Decodes and drops `frames` frames; how many there were (fewer at the end of the track).
    fn skip(&mut self, frames: usize) -> Result<usize, AudioError> {
        let mut scratch = vec![0f32; 4096];
        let (mut left, mut done) = (frames * CHANNELS, 0);
        while left > 0 {
            let k = left.min(scratch.len());
            let n = self.copy(&mut scratch[..k])?;
            done += n;
            left -= n;
            if n < k {
                break;
            }
        }
        Ok(done / CHANNELS)
    }

    /// The length the media itself states, when it does.
    #[must_use]
    pub fn media_duration_ms(&self) -> Option<u64> {
        self.src.duration_ms()
    }

    /// How many frames this track is expected to produce in all, from the length it was given.
    fn expected_total_frames(&self) -> Option<u64> {
        let d = self.duration_ms?;
        Some(d.saturating_sub(self.start_ms) * u64::from(self.out_rate) / 1000)
    }

    /// Frames that are decoded and not played yet. Only the whole rest of the track once `src_done` is set.
    fn ready_frames(&self) -> usize {
        (self.pending.len() - self.pos) / CHANNELS
    }

    /// Decodes until more than `frames` are waiting, or the source ends (so with `src_done` still unset, there is
    /// more than `frames` left of the track). The listener's position does not move. `Ok(false)`: it stopped short
    /// because the stream is not downloaded that far yet (see `flowing`).
    fn decode_ahead(&mut self, frames: usize) -> Result<bool, AudioError> {
        while !self.src_done && self.ready_frames() <= frames {
            if self.buffer.is_some() && !self.flowing(usize::MAX) {
                return Ok(false);
            }
            // Played audio is dropped from the front once it is half of what is held, so this does not move the
            // whole buffer on every read.
            if self.pos > 0 && self.pos * 2 >= self.pending.len() {
                self.pending.drain(..self.pos);
                self.pos = 0;
            }
            self.decode_more()?;
        }
        Ok(true)
    }

    /// Jumps to `ms` in the same open source: what was decoded ahead is dropped and the resampler starts over (a
    /// seek is a discontinuity anyway). Counting of `emitted` starts again, as it does for a track opened at an offset.
    /// On an error the track is in an unknown state and must be thrown away (the caller re-opens it).
    fn seek(&mut self, ms: u64) -> Result<(), AudioError> {
        self.src.seek_ms(ms)?;
        self.rs = StreamResampler::new(self.src.sample_rate(), self.out_rate)?;
        // The new place has to be downloaded ahead like a start.
        self.starved = self.buffer.is_some();
        self.pending.clear();
        self.pos = 0;
        self.src_done = false;
        self.emitted = 0;
        self.start_ms = ms;
        Ok(())
    }

    fn decode_more(&mut self) -> Result<(), AudioError> {
        self.scratch.clear();
        if self.src.read(&mut self.scratch)? {
            let mut stereo = Vec::with_capacity(self.scratch.len());
            append_stereo(&self.scratch, self.src.channels(), &mut stereo);
            self.rs.process(&stereo, &mut self.pending)?;
        } else {
            self.src_done = true;
            self.rs.finish(&mut self.pending)?;
        }
        Ok(())
    }

    /// Copies up to `out.len()` samples; returns fewer only when the track has ended.
    fn copy(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
        let mut n = 0;
        while n < out.len() {
            if self.pos >= self.pending.len() {
                if self.src_done {
                    break;
                }
                self.pending.clear();
                self.pos = 0;
                self.decode_more()?;
                continue;
            }
            let take = (out.len() - n).min(self.pending.len() - self.pos);
            out[n..n + take].copy_from_slice(&self.pending[self.pos..self.pos + take]);
            self.pos += take;
            n += take;
        }
        self.gain.apply(&mut out[..n]);
        self.emitted += (n / CHANNELS) as u64;
        Ok(n)
    }
}

/// Speed along a stretch of a song: from `from_rate` at song frame `from_pos` to `to_rate` at `to_pos`, along a
/// raised cosine (no sudden change of speed at either end); the end speed beyond.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    from_pos: f64,
    to_pos: f64,
    from_rate: f64,
    to_rate: f64,
}

impl Ramp {
    fn rate(&self, pos: f64) -> f64 {
        if self.to_pos <= self.from_pos {
            return self.to_rate;
        }
        let u = ((pos - self.from_pos) / (self.to_pos - self.from_pos)).clamp(0.0, 1.0);
        let s = 0.5 - 0.5 * (u * std::f64::consts::PI).cos();
        self.from_rate + (self.to_rate - self.from_rate) * s
    }
}

/// The song that plays, bent in tempo on its way into a beat-matched mix: its audio goes through a time stretcher of
/// its own (see `crate::tune`), which keeps the pitch.
struct Bend {
    tuner: Tuner,
    /// Audio of the song taken from the track and not yet from the stretcher.
    feed: VecDeque<f32>,
    /// The track's `emitted` when the bend began: the frame of the song (from where it was opened) the feed starts at.
    base: u64,
    /// Where the track was opened in its song, in frames.
    offset: u64,
    /// Frames of song the stretcher has taken from the feed.
    taken: u64,
    ramp: Ramp,
    /// The track has nothing more: what is left is in the feed and the stretcher.
    dry: bool,
    scratch: Vec<f32>,
}

impl Bend {
    fn new(track: &PreparedTrack, ramp: Ramp) -> Self {
        Self {
            tuner: Tuner::new(track.out_rate, TuneControl::default()),
            feed: VecDeque::new(),
            base: track.emitted,
            offset: track.start_frames(),
            taken: 0,
            ramp,
            dry: false,
            scratch: vec![0.0; 4096],
        }
    }

    /// The frame of the song (from where the track was opened) that is heard now.
    fn heard(&self) -> u64 {
        self.base + self.taken.saturating_sub(self.tuner.lag_frames())
    }

    /// The same, from the start of the song.
    fn pos(&self) -> f64 {
        (self.offset + self.heard()) as f64
    }

    /// Aims the ramp at `rate` by song frame `to`, from the speed it has now (nothing changes if it already is).
    fn retarget(&mut self, pos: f64, to: f64, rate: f64) {
        if (self.ramp.to_pos - to).abs() < 0.5 && (self.ramp.to_rate - rate).abs() < 1e-12 {
            return;
        }
        self.ramp = Ramp {
            from_pos: pos,
            to_pos: to,
            from_rate: self.ramp.rate(pos),
            to_rate: rate,
        };
    }

    /// Plays the next `out.len()` samples at `rate`; fewer only once the song is over.
    fn fill(
        &mut self,
        track: &mut PreparedTrack,
        out: &mut [f32],
        rate: f64,
    ) -> Result<usize, AudioError> {
        self.tuner.set_speed(Some(rate));
        // Enough for the stretcher's latency (a fraction of a second) and this block at any speed it may run at.
        let need = (track.out_rate as usize / 2 + out.len()) * CHANNELS;
        while !self.dry && self.feed.len() < need {
            let n = track.copy(&mut self.scratch)?;
            self.feed.extend(&self.scratch[..n]);
            self.dry = n < self.scratch.len();
        }
        let filled = self.tuner.fill(&mut self.feed, out);
        self.taken += (filled.taken / CHANNELS) as u64;
        Ok(filled.written)
    }
}

#[derive(Default)]
pub struct GaplessSource {
    current: Option<PreparedTrack>,
    queue: VecDeque<PreparedTrack>,
    events: Vec<Event>,
    /// Cumulative frames produced so far; event positions are measured on this timeline.
    total_frames: u64,
    /// A crossfade under way: `current` is the song that is fading out and this is the one fading in.
    mix: Option<Mix>,
    /// Where the incoming song's share of a mixed block is decoded to (kept to avoid allocating per block).
    mix_scratch: Vec<f32>,
    /// The same for the outgoing song's share of an automix block.
    out_scratch: Vec<f32>,
    /// Automix: the low and high split of the stream that plays (see the module notes). It carries on across gapless
    /// joins and is made or dropped only where the stream starts from silence.
    split: Option<Crossover>,
    /// The last sound came from a track that is still going, or was joined by the next: the stream is unbroken.
    flowing: bool,
    /// The automix plan for the pair (song that plays, next song), made once per pair.
    planned: Option<(u64, u64, Transition)>,
    /// The song that plays, bent to the next one's tempo.
    bend: Option<Bend>,
    /// The last `fill` stopped because a stream it needed is not downloaded far enough (see the module notes).
    waiting: bool,
}

/// The song fading in during a crossfade.
struct Mix {
    incoming: PreparedTrack,
    /// Length of the fade and how much of it is done (frames).
    total: usize,
    done: usize,
    /// The incoming song ended (or broke) before the fade did; reported once the fade is over.
    end: Option<MixEnd>,
    /// The incoming song's own low and high split, when the stream is split; it becomes the stream's after the fade.
    split_in: Option<Crossover>,
    /// An automix mix: its curves and its limiter.
    auto: Option<AutoMix>,
}

struct AutoMix {
    kind: MixKind,
    limiter: Limiter,
    /// Mixed and limited frames not yet handed out (the mix is worked out a lookahead ahead of what is played).
    ready: VecDeque<[f32; CHANNELS]>,
    /// Frames of the incoming song worked out after the overlap, while the limiter lets go.
    after: usize,
    /// The limiter has let go and given back what it held: once `ready` is empty the mix is over.
    released: bool,
}

enum MixEnd {
    Finished,
    Failed(AudioError),
}

/// What to do with the song that is playing next.
#[derive(Debug, Clone, PartialEq)]
enum Plan {
    /// Copy at most this many samples from it.
    Copy(usize),
    /// Start fading into the queued song; the fade is this many frames long.
    Mix(usize),
    /// Play at most this many samples of it through its bend.
    Bend(usize),
    /// Start this automix mix into the queued song.
    Auto(MixPlan),
    /// Nothing until the stream the plan needs is downloaded further.
    Wait,
}

/// The gains for the outgoing and the incoming song at `t` (0 = the fade begins, 1 = it is over). Equal power:
/// the two squares always add up to 1, so the loudness stays level through the fade.
#[must_use]
pub fn fade_gains(t: f32) -> (f32, f32) {
    let angle = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

/// Decides when the fade begins. `fade` is the length wanted (frames), `min_fade` the shortest one worth doing,
/// `emitted` how much of the song has been played and `remaining` how much is left; the song's end is known (the
/// decoder has reached it). The fade is shortened to a third of a short song, and begins when exactly that much of
/// the song is left.
fn plan(fade: usize, min_fade: usize, emitted: usize, remaining: usize) -> Plan {
    let length = emitted + remaining;
    let fade = fade.min(length / MAX_FADE_DIVISOR);
    if fade < min_fade.max(1) || remaining == 0 {
        return Plan::Copy(usize::MAX);
    }
    if remaining > fade {
        Plan::Copy((remaining - fade) * CHANNELS)
    } else if remaining >= min_fade.max(1) {
        Plan::Mix(remaining)
    } else {
        Plan::Copy(usize::MAX) // too little left to fade: it joins gaplessly
    }
}

impl GaplessSource {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, track: PreparedTrack) {
        self.queue.push_back(track);
    }

    /// Drops tracks waiting behind the current one (a cancelled prefetch) without touching what is playing.
    pub fn clear_queued(&mut self) {
        self.queue.clear();
    }

    /// Gives the track `id`, wherever it is, what was measured of its song (for automix). `false` when there is no
    /// such track here.
    pub fn set_track_analysis(&mut self, id: u64, analysis: Arc<TrackAnalysis>) -> bool {
        let track = self
            .queue
            .iter_mut()
            .chain(self.current.iter_mut())
            .chain(self.mix.iter_mut().map(|m| &mut m.incoming))
            .find(|t| t.id == id);
        let Some(track) = track else { return false };
        track.set_analysis(analysis);
        // The pair it belongs to is planned again with it.
        if self
            .planned
            .as_ref()
            .is_some_and(|(a, b, _)| *a == id || *b == id)
        {
            self.planned = None;
        }
        true
    }

    /// Changes the level of the track `id`, wherever it is (playing, fading or queued). A queued track takes it at
    /// once; one that is heard glides there over `glide_ms`. `false` when there is no such track here.
    pub fn set_track_gain(&mut self, id: u64, gain: f32, glide_ms: u32) -> bool {
        if let Some(t) = self.queue.iter_mut().find(|t| t.id == id) {
            t.set_gain(gain);
            return true;
        }
        let heard = self
            .current
            .iter_mut()
            .chain(self.mix.iter_mut().map(|m| &mut m.incoming))
            .find(|t| t.id == id);
        heard.map(|t| t.glide_gain(gain, glide_ms)).is_some()
    }

    /// Seeks the track that is playing now (`id`) inside its open source, keeping whatever is queued behind it.
    /// The output timeline starts again at 0 and the track is announced as started there, which is what a track
    /// opened at the offset would do. Errors when `id` is not the track playing (it may be queued, or over) or the
    /// source cannot seek in place; the caller then re-opens the track.
    pub fn seek_current(&mut self, id: u64, ms: u64) -> Result<(), AudioError> {
        if let Some(mix) = self.mix.take_if(|m| m.incoming.id == id) {
            // The listener is in the song that is fading in and seeks in it: the one fading out is dropped.
            self.current = Some(mix.incoming);
            if mix.split_in.is_some() {
                self.split = mix.split_in;
            }
        } else if self.mix.is_some() {
            return Err(AudioError::Unsupported(
                "a crossfade is under way; the caller re-opens the track".into(),
            ));
        }
        let Some(track) = self.current.as_mut().filter(|t| t.id == id) else {
            return Err(AudioError::Unsupported(
                "that track is not the one playing".into(),
            ));
        };
        track.seek(ms)?;
        self.total_frames = 0;
        self.bend = None;
        self.planned = None;
        if let Some(split) = self.split.as_mut() {
            split.reset();
        }
        self.events.push(Event::Started { id, at_frame: 0 });
        Ok(())
    }

    /// Makes the queued track `id` the one that plays now: the track that is playing and any track queued before `id`
    /// are dropped, and `id` is announced as started at the start of a new timeline, as a track opened by itself would
    /// be. This is a skip to a song that was prefetched: nothing is opened or decoded again. `false`, with nothing
    /// changed, when `id` is not queued (it may be playing already, or never have been prepared).
    pub fn skip_to_queued(&mut self, id: u64) -> bool {
        let Some(at) = self.queue.iter().position(|t| t.id == id) else {
            return false;
        };
        self.queue.drain(..at);
        self.current = None;
        self.mix = None;
        self.bend = None;
        self.planned = None;
        self.flowing = false;
        self.total_frames = 0;
        true
    }

    /// The last `fill` handed out less than asked because a song it needed is still downloading: the caller fills
    /// again a little later (nothing wakes it when the download moves on).
    #[must_use]
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// The song queued next downloads in full only once the one heard is settled; the ones after it wait their turn.
    fn update_holds(&self) {
        let heard = self
            .mix
            .as_ref()
            .map(|m| &m.incoming)
            .or(self.current.as_ref());
        let free = heard.is_none_or(PreparedTrack::settled);
        for (i, t) in self.queue.iter().enumerate() {
            t.hold(!(free && i == 0));
        }
    }

    /// Whether the next `samples` of the song heard (and of the one fading in) can be made without waiting for a
    /// download. The next song is asked the same where a join or a fade is about to read it.
    fn flowing(&mut self, samples: usize) -> bool {
        // A bent song feeds its stretcher half a second ahead of what it hands out.
        let ahead = self
            .bend
            .as_ref()
            .zip(self.current.as_ref())
            .map_or(0, |(_, t)| t.out_rate as usize / 2 * CHANNELS);
        self.mix
            .as_mut()
            .is_none_or(|m| m.incoming.flowing(samples))
            && self
                .current
                .as_mut()
                .is_none_or(|t| t.flowing(samples + ahead))
    }

    /// The same for the song queued next (true when there is none).
    fn next_flowing(&mut self, samples: usize) -> bool {
        self.queue.front_mut().is_none_or(|t| {
            if let Some(probe) = &t.buffer {
                probe.play();
            }
            t.flowing(samples)
        })
    }

    #[must_use]
    pub fn queued(&self) -> usize {
        self.queue.len() + usize::from(self.current.is_some()) + usize::from(self.mix.is_some())
    }

    pub fn drain_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Fills `out` with interleaved stereo, crossing track boundaries without a gap.
    /// Returns the number of samples written; fewer than `out.len()` means nothing is queued.
    pub fn fill(&mut self, out: &mut [f32]) -> usize {
        self.fill_with(out, 0)
    }

    /// Like `fill`, with a crossfade of `fade_ms` milliseconds between songs (0 = none, a gapless join).
    pub fn fill_with(&mut self, out: &mut [f32], fade_ms: u32) -> usize {
        self.fill_auto(out, fade_ms, false)
    }

    /// Like `fill_with`, and with `automix` on, each pair of measured songs goes into the next the way
    /// `automix::plan` chooses. A pair that is not measured yet (or a mix point that a seek went past) is crossfaded by
    /// `fade_ms` as without automix.
    pub fn fill_auto(&mut self, out: &mut [f32], fade_ms: u32, automix: bool) -> usize {
        let mut n = 0;
        self.update_holds();
        self.waiting = false;
        while n < out.len() {
            if !self.flowing(out.len() - n) {
                self.waiting = true;
                break;
            }
            if self.mix.is_some() {
                let mixed = self.fill_mix(&mut out[n..]);
                n += mixed;
                if mixed == 0 && self.mix.is_some() {
                    break;
                }
                continue;
            }
            if self.current.is_none() {
                if !self.next_flowing(out.len() - n) {
                    self.waiting = true;
                    break;
                }
                let Some(t) = self.queue.pop_front() else {
                    self.flowing = false;
                    break;
                };
                if !self.flowing {
                    // The stream starts from silence: split it for automix, or not, from its first sample.
                    self.split = automix.then(|| Crossover::new(t.out_rate));
                }
                self.flowing = true;
                self.events.push(Event::Started {
                    id: t.id,
                    at_frame: self.total_frames,
                });
                self.current = Some(t);
            }
            let plan = match self.auto_step(automix) {
                Some(plan) => plan,
                None => self.plan_next(fade_ms),
            };
            if plan == Plan::Wait
                || matches!(plan, Plan::Mix(_) | Plan::Auto(_)) && !self.next_flowing(out.len() - n)
            {
                // The song to fade into is still downloading: the fade waits for it rather than read into the gap.
                self.waiting = true;
                break;
            }
            let limit = match plan {
                Plan::Mix(frames) => {
                    self.start_mix(frames);
                    continue;
                }
                Plan::Auto(p) => {
                    self.start_auto_mix(&p);
                    continue;
                }
                Plan::Copy(max) | Plan::Bend(max) => max.min(out.len() - n),
                Plan::Wait => unreachable!("handled above"),
            };
            let at_frame = self.total_frames;
            let Some(track) = self.current.as_mut() else {
                break;
            };
            let region = &mut out[n..n + limit];
            let result = match self.bend.as_mut() {
                Some(bend) => {
                    let rate = bend.ramp.rate(bend.pos());
                    self.events.push(Event::Timing {
                        id: track.id,
                        at_frame,
                        song_frame: bend.heard(),
                        rate,
                    });
                    bend.fill(track, region, rate)
                }
                None => track.copy(region),
            };
            match result {
                Ok(copied) => {
                    if let Some(split) = self.split.as_mut() {
                        for f in region[..copied].as_chunks_mut::<CHANNELS>().0 {
                            *f = split.pass(*f);
                        }
                    }
                    n += copied;
                    self.total_frames += (copied / CHANNELS) as u64;
                    if copied < limit {
                        let at_frame = self.total_frames;
                        self.events.push(if track.emitted == 0 {
                            Event::Failed {
                                id: track.id,
                                kind: FailKind::Empty,
                                message: "track produced no audio".into(),
                                frames_emitted: 0,
                                at_frame,
                            }
                        } else {
                            Event::Finished {
                                id: track.id,
                                frames_emitted: track.emitted,
                                at_frame,
                            }
                        });
                        self.current = None;
                        self.bend = None;
                    }
                }
                Err(e) => {
                    self.events.push(Event::Failed {
                        id: track.id,
                        kind: FailKind::from(&e),
                        message: e.to_string(),
                        frames_emitted: track.emitted,
                        at_frame: self.total_frames,
                    });
                    self.current = None;
                    self.bend = None;
                }
            }
        }
        n
    }

    /// Where the song that plays is heard now, in frames from the start of its song.
    fn song_pos(&self) -> Option<f64> {
        let track = self.current.as_ref()?;
        Some(
            self.bend
                .as_ref()
                .map_or((track.start_frames() + track.emitted) as f64, Bend::pos),
        )
    }

    /// The automix plan for the song that plays and the next, when both are measured.
    fn transition(&mut self) -> Option<Transition> {
        let (cur, next) = (self.current.as_ref()?, self.queue.front()?);
        let (a, b) = (cur.id, next.id);
        if !matches!(&self.planned, Some((x, y, _)) if *x == a && *y == b) {
            let t = automix::plan(cur.analysis.as_deref()?, next.analysis.as_deref()?);
            log::info!("automix: track {a} into track {b}: {t:?}");
            self.planned = Some((a, b, t));
        }
        self.planned.as_ref().map(|(_, _, t)| t.clone())
    }

    /// What automix does next with the song that plays; `None` leaves it to the crossfade setting (automix is off, or
    /// the pair is not measured, or its mix point is behind the listener).
    fn auto_step(&mut self, automix: bool) -> Option<Plan> {
        let pos = self.song_pos()?;
        let rate_hz = f64::from(self.current.as_ref()?.out_rate);
        let frames = |ms: f64| ms * rate_hz / 1000.0;
        let mix = match automix.then(|| self.transition()).flatten() {
            Some(Transition::Mix(p)) => Some(p),
            Some(Transition::Gapless) if self.bend.is_none() => {
                return Some(Plan::Copy(usize::MAX));
            }
            _ => None,
        };
        let Some(p) = mix else {
            // Nothing to bend towards (any more): a bent song goes back to its own speed and plays on.
            let bend = self.bend.as_mut()?;
            if (bend.ramp.to_rate - 1.0).abs() > 1e-12 {
                bend.retarget(pos, pos + rate_hz * UNBEND_SECS, 1.0);
            }
            return Some(Plan::Bend(BEND_BLOCK * CHANNELS));
        };
        let at = frames(p.out_at_ms);
        if let Some(bend) = self.bend.as_mut() {
            if pos + 0.5 >= at {
                return Some(Plan::Auto(p));
            }
            bend.retarget(pos, at, p.rate);
            let left = ((at - pos) / bend.ramp.rate(pos)).ceil().max(1.0) as usize;
            return Some(Plan::Bend(left.min(BEND_BLOCK) * CHANNELS));
        }
        if (p.rate - 1.0).abs() > 1e-9 {
            let ramp_from = frames(p.ramp_from_ms);
            if pos < ramp_from {
                let left = (ramp_from - pos).ceil().max(1.0) as usize;
                return Some(Plan::Copy(left * CHANNELS));
            }
            if pos >= at {
                return None;
            }
            let ramp = Ramp {
                from_pos: pos,
                to_pos: at,
                from_rate: 1.0,
                to_rate: p.rate,
            };
            self.bend = Some(Bend::new(self.current.as_ref()?, ramp));
            log::debug!("automix: bending towards {:.4}x", p.rate);
            return self.auto_step(automix);
        }
        if pos + 0.5 < at {
            let left = (at - pos).round().max(1.0) as usize;
            return Some(Plan::Copy(left * CHANNELS));
        }
        (pos <= at + rate_hz * LATE_SECS).then_some(Plan::Auto(p))
    }

    /// The queued song starts under the one that plays, where its sound begins, as `p` says. As with a crossfade, the
    /// song that plays is announced as over here and the next one as started.
    fn start_auto_mix(&mut self, p: &MixPlan) {
        let Some(mut next) = self.queue.pop_front() else {
            return;
        };
        let rate_hz = next.out_rate;
        let at_frame = self.total_frames;
        if let Some(out) = self.current.as_ref() {
            self.events.push(Event::Finished {
                id: out.id,
                frames_emitted: out.emitted,
                at_frame,
            });
        }
        self.events.push(Event::Started {
            id: next.id,
            at_frame,
        });
        let from = (p.in_from_ms * f64::from(rate_hz) / 1000.0) as u64;
        let skip = from.saturating_sub(next.start_frames() + next.emitted) as usize;
        let mut end = None;
        match next.skip(skip) {
            Ok(0) => {}
            Ok(_) => self.events.push(Event::Timing {
                id: next.id,
                at_frame,
                song_frame: next.emitted,
                rate: 1.0,
            }),
            Err(e) => end = Some(MixEnd::Failed(e)),
        }
        let total = ((p.length_ms * f64::from(rate_hz) / 1000.0).round() as usize).max(1);
        self.mix = Some(Mix {
            incoming: next,
            total,
            done: 0,
            end,
            split_in: Some(Crossover::new(rate_hz)),
            auto: Some(AutoMix {
                kind: p.kind,
                limiter: Limiter::new(rate_hz),
                ready: VecDeque::new(),
                after: 0,
                released: false,
            }),
        });
    }

    /// The next `buf.len()` samples of the song fading out, through its bend if it has one; fewer when it is over. If
    /// it breaks it is silent from there and the mix carries on.
    fn outgoing(&mut self, buf: &mut [f32]) -> usize {
        let Some(track) = self.current.as_mut() else {
            return 0;
        };
        let got = match self.bend.as_mut() {
            Some(bend) => {
                let rate = bend.ramp.rate(bend.pos());
                bend.fill(track, buf, rate)
            }
            None => track.copy(buf),
        };
        got.unwrap_or_else(|e| {
            log::warn!("the song fading out failed during the mix: {e}");
            self.current = None;
            self.bend = None;
            0
        })
    }

    /// Hands out the next block of an automix mix, working it out as far ahead as the limiter needs; returns the
    /// samples written.
    fn fill_auto_mix(&mut self, out: &mut [f32]) -> usize {
        let Some(mut mix) = self.mix.take() else {
            return 0;
        };
        let wanted = out.len() / CHANNELS;
        let mut written = 0;
        while let Some(auto) = mix.auto.as_mut() {
            while written < wanted {
                let Some(f) = auto.ready.pop_front() else {
                    break;
                };
                out[written * CHANNELS..(written + 1) * CHANNELS].copy_from_slice(&f);
                written += 1;
            }
            if written == wanted || auto.released {
                break;
            }
            self.work_mix(&mut mix);
        }
        self.total_frames += written as u64;
        if mix
            .auto
            .as_ref()
            .is_none_or(|a| a.released && a.ready.is_empty())
        {
            self.finish_mix(mix);
        } else {
            self.mix = Some(mix);
        }
        written * CHANNELS
    }

    /// Works out the next `MIX_BLOCK` frames of an automix mix into its limiter: the overlap, then the incoming song
    /// alone until the limiter has let go.
    fn work_mix(&mut self, mix: &mut Mix) {
        let in_overlap = mix.done < mix.total;
        let frames = if in_overlap {
            MIX_BLOCK.min(mix.total - mix.done)
        } else {
            MIX_BLOCK
        };
        let samples = frames * CHANNELS;
        let mut inc = std::mem::take(&mut self.mix_scratch);
        inc.clear();
        inc.resize(samples, 0.0);
        let got = if mix.end.is_some() {
            0
        } else {
            match mix.incoming.copy(&mut inc) {
                Ok(copied) => {
                    if copied < samples {
                        mix.end = Some(MixEnd::Finished);
                    }
                    copied
                }
                Err(e) => {
                    mix.end = Some(MixEnd::Failed(e));
                    0
                }
            }
        };
        inc[got..].fill(0.0);
        let mut outgoing = std::mem::take(&mut self.out_scratch);
        if in_overlap {
            outgoing.clear();
            outgoing.resize(samples, 0.0);
            let out_got = self.outgoing(&mut outgoing);
            outgoing[out_got..].fill(0.0);
        }
        let (Some(auto), Some(split_in)) = (mix.auto.as_mut(), mix.split_in.as_mut()) else {
            return;
        };
        if in_overlap {
            let pairs = outgoing
                .as_chunks::<CHANNELS>()
                .0
                .iter()
                .zip(inc.as_chunks::<CHANNELS>().0);
            for (i, (a, b)) in pairs.enumerate() {
                let t = ((mix.done + i) as f64 + 0.5) / mix.total as f64;
                let (ho, hi, lo, li) = automix::gains(t, auto.kind);
                let (al, ah) = match self.split.as_mut() {
                    Some(split) => split.split(*a),
                    // A stream that was not split (automix was turned on during the song): all of it fades as highs.
                    None => ([0.0; CHANNELS], *a),
                };
                let (bl, bh) = split_in.split(*b);
                let m = std::array::from_fn(|c| ah[c] * ho + bh[c] * hi + al[c] * lo + bl[c] * li);
                auto.ready.extend(auto.limiter.push(m));
            }
            mix.done += frames;
            if mix.done >= mix.total {
                // The song fading out is gone.
                self.current = None;
                self.bend = None;
            }
        } else {
            for b in inc[..got].as_chunks::<CHANNELS>().0 {
                let m = split_in.pass(*b);
                auto.ready.extend(auto.limiter.push(m));
            }
            auto.after += got / CHANNELS;
            let cap = mix.incoming.out_rate as usize * RELEASE_CAP_SECS;
            if mix.end.is_some() || auto.limiter.settled() || auto.after >= cap {
                auto.ready.extend(auto.limiter.drain());
                auto.released = true;
            }
        }
        self.mix_scratch = inc;
        self.out_scratch = outgoing;
    }

    /// Whether the song that plays should be copied on as it is or start fading into the queued one. Near the end of a
    /// song of known length this also reads the decoder ahead, so that its real end is known when the fade has to begin.
    fn plan_next(&mut self, fade_ms: u32) -> Plan {
        const NONE: Plan = Plan::Copy(usize::MAX);
        if fade_ms == 0 || self.queue.is_empty() {
            return NONE;
        }
        let Some(track) = self.current.as_mut() else {
            return NONE;
        };
        let rate = u64::from(track.out_rate);
        let fade = (u64::from(fade_ms) * rate / 1000) as usize;
        let Some(total) = track.expected_total_frames() else {
            return NONE;
        };
        let watch_from = total.saturating_sub(fade as u64 + WATCH_MARGIN_SECS * rate);
        if track.emitted < watch_from {
            return NONE;
        }
        // A read that fails here fails again when the song is copied, which reports it; nothing to do about it now.
        match track.decode_ahead(fade) {
            Ok(true) => {}
            Ok(false) => return Plan::Wait,
            Err(_) => return NONE,
        }
        if !track.src_done {
            // More than `fade` is left. Copy no further than the point where exactly `fade` is, and look again there:
            // that is where the fade begins if the decoder finds the end by then.
            return Plan::Copy((track.ready_frames() - fade) * CHANNELS);
        }
        plan(
            fade,
            (rate / MIN_FADE_DIVISOR) as usize,
            track.emitted as usize,
            track.ready_frames(),
        )
    }

    /// The queued song starts under the one that plays. The song that plays is announced as over here, and the next
    /// one as started: the window moves on to it as the fade begins, as it does in other players.
    fn start_mix(&mut self, frames: usize) {
        let Some(next) = self.queue.pop_front() else {
            return;
        };
        if let Some(out) = self.current.as_ref() {
            self.events.push(Event::Finished {
                id: out.id,
                frames_emitted: out.emitted,
                at_frame: self.total_frames,
            });
        }
        self.events.push(Event::Started {
            id: next.id,
            at_frame: self.total_frames,
        });
        let split_in = self.split.as_ref().map(|_| Crossover::new(next.out_rate));
        self.mix = Some(Mix {
            incoming: next,
            total: frames,
            done: 0,
            end: None,
            split_in,
            auto: None,
        });
    }

    /// Writes the next block of a crossfade into `out`; returns the samples written (0: no room for a frame).
    fn fill_mix(&mut self, out: &mut [f32]) -> usize {
        if self.mix.as_ref().is_some_and(|m| m.auto.is_some()) {
            return self.fill_auto_mix(out);
        }
        let Some(mut mix) = self.mix.take() else {
            return 0;
        };
        let frames = (out.len() / CHANNELS).min(mix.total - mix.done);
        if frames == 0 {
            self.mix = Some(mix);
            return 0;
        }
        let samples = frames * CHANNELS;
        let out = &mut out[..samples];
        // The song fading out. Its end was counted when the fade was planned, so it has what the fade needs; if it
        // fails anyway, it is silent from there and the fade carries on.
        let got = match self.current.as_mut().map(|a| a.copy(out)) {
            Some(Ok(copied)) => copied,
            Some(Err(e)) => {
                log::warn!("the song fading out failed during the crossfade: {e}");
                self.current = None;
                0
            }
            None => 0,
        };
        out[got..].fill(0.0);
        if let Some(split) = self.split.as_mut() {
            for f in out.as_chunks_mut::<CHANNELS>().0 {
                *f = split.pass(*f);
            }
        }
        // The song fading in.
        let mut incoming = std::mem::take(&mut self.mix_scratch);
        incoming.clear();
        incoming.resize(samples, 0.0);
        let got = if mix.end.is_some() {
            0
        } else {
            match mix.incoming.copy(&mut incoming) {
                Ok(copied) => {
                    if copied < samples {
                        mix.end = Some(MixEnd::Finished);
                    }
                    copied
                }
                Err(e) => {
                    mix.end = Some(MixEnd::Failed(e));
                    0
                }
            }
        };
        incoming[got..].fill(0.0);
        if let Some(split) = mix.split_in.as_mut() {
            for f in incoming.as_chunks_mut::<CHANNELS>().0 {
                *f = split.pass(*f);
            }
        }
        for (i, (o, b)) in out
            .as_chunks_mut::<CHANNELS>()
            .0
            .iter_mut()
            .zip(incoming.as_chunks::<CHANNELS>().0)
            .enumerate()
        {
            let t = ((mix.done + i) as f32 + 0.5) / mix.total as f32;
            let (fade_out, fade_in) = fade_gains(t);
            for (o, b) in o.iter_mut().zip(b) {
                *o = *o * fade_out + *b * fade_in;
            }
        }
        self.mix_scratch = incoming;
        self.total_frames += frames as u64;
        mix.done += frames;
        if mix.done >= mix.total {
            self.finish_mix(mix);
        } else {
            self.mix = Some(mix);
        }
        samples
    }

    /// The fade is over: the incoming song plays on alone (unless it ended during the fade, which is reported now).
    fn finish_mix(&mut self, mix: Mix) {
        self.current = None;
        self.bend = None;
        let Mix {
            incoming,
            end,
            split_in,
            ..
        } = mix;
        if split_in.is_some() {
            self.split = split_in;
        }
        let at_frame = self.total_frames;
        match end {
            None => self.current = Some(incoming),
            Some(MixEnd::Finished) if incoming.emitted > 0 => self.events.push(Event::Finished {
                id: incoming.id,
                frames_emitted: incoming.emitted,
                at_frame,
            }),
            Some(MixEnd::Finished) => self.events.push(Event::Failed {
                id: incoming.id,
                kind: FailKind::Empty,
                message: "track produced no audio".into(),
                frames_emitted: 0,
                at_frame,
            }),
            Some(MixEnd::Failed(e)) => self.events.push(Event::Failed {
                id: incoming.id,
                kind: FailKind::from(&e),
                message: e.to_string(),
                frames_emitted: incoming.emitted,
                at_frame,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_keeps_the_power_level_all_the_way() {
        for i in 0..=100 {
            let (out, inc) = fade_gains(i as f32 / 100.0);
            assert!((out * out + inc * inc - 1.0).abs() < 1e-5, "step {i}");
        }
        assert_eq!(fade_gains(0.0), (1.0, 0.0));
        let (out, inc) = fade_gains(1.0);
        assert!(out.abs() < 1e-6 && (inc - 1.0).abs() < 1e-6);
        assert_eq!(fade_gains(-3.0), fade_gains(0.0), "out of range is clamped");
        assert_eq!(fade_gains(9.0), fade_gains(1.0));
    }

    #[test]
    fn the_fade_begins_when_exactly_that_much_of_the_song_is_left() {
        // 10 s of 48 kHz: 4 s into it, 6 s are left; a 2 s fade is 96 000 frames.
        let (fade, min) = (96_000, 2_400);
        assert_eq!(
            plan(fade, min, 192_000, 288_000),
            Plan::Copy((288_000 - 96_000) * CHANNELS)
        );
        assert_eq!(plan(fade, min, 384_000, 96_000), Plan::Mix(96_000));
    }

    #[test]
    fn a_short_song_gets_a_fade_of_a_third_of_itself_at_most() {
        // 3 s long (144 000 frames), 12 s asked for: the fade is 1 s.
        assert_eq!(
            plan(576_000, 2_400, 0, 144_000),
            Plan::Copy((144_000 - 48_000) * CHANNELS)
        );
        assert_eq!(plan(576_000, 2_400, 96_000, 48_000), Plan::Mix(48_000));
    }

    #[test]
    fn a_fade_too_short_to_matter_is_a_gapless_join() {
        assert_eq!(plan(0, 2_400, 100, 100), Plan::Copy(usize::MAX));
        assert_eq!(
            plan(96_000, 2_400, 0, 3_000),
            Plan::Copy(usize::MAX),
            "a third of 3 000 frames is 1 000"
        );
        assert_eq!(
            plan(96_000, 2_400, 480_000, 0),
            Plan::Copy(usize::MAX),
            "nothing left"
        );
        // The decoder found the end late and little is left: no point in a fade of a few frames.
        assert_eq!(plan(96_000, 2_400, 480_000, 100), Plan::Copy(usize::MAX));
    }
}
