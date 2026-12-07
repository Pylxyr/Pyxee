//! Tempo and pitch: playing a song faster or slower without changing its pitch, and changing its pitch without changing
//! its speed. The work is done by Signalsmith Stretch (MIT) through the `ssstretch` crate, a phase vocoder that keeps
//! transients and stereo images together better than a plain one.
//!
//! The stage sits at the very end of the pipeline, in the device callback, between the decoded buffer and the
//! equalizer. Two things follow from that:
//!
//! * A change is heard in the next callback, not after the 2 s that are already decoded.
//! * Everything else keeps counting in *song time*: [`Filled::taken`] is how much of the buffer the stage used, so the
//!   position, the lyrics, the heard-time events and the scrobbles never learn that the song runs faster.
//!
//! With tempo 1.0 and pitch 0 the stage is not in the way at all: the samples are copied as they are (a test checks
//! that they are bit for bit the same). The stage is switched on, at the start of a song or in the middle of one, without a gap (see
//! [`Tuner::start`]), and it is switched off again only when the song changes or is sought, because a phase vocoder
//! that is set to "no change" still has audio inside it and dropping that would cut a bit of the song.
//!
//! The settings live in a [`TuneControl`], atomics that the window's side writes and the callback reads without a lock,
//! the same way as the equalizer's.

use crate::CHANNELS;
use crate::eq::soft_limit;
use ssstretch::Stretch;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

/// Tempo is set in thousandths of normal speed: 1000 is as recorded.
pub const TEMPO_NORMAL: u32 = 1000;
pub const TEMPO_MIN: u32 = 500;
pub const TEMPO_MAX: u32 = 2000;
/// Pitch is set in cents (hundredths of a semitone), one octave either way at most.
pub const PITCH_LIMIT: i32 = 1200;

/// Frames the stretcher is given per call at most. Larger callbacks are cut into several calls.
const CHUNK_FRAMES: usize = 2048;
/// The longest the stage waits, with a little audio in the buffer, for the rest of what the stretcher has to take in
/// before it can speak, in milliseconds. It only waits if the decoder is slower than that.
const PATIENCE_MS: usize = 100;
/// The last milliseconds of the tail that is played after the audio ran out fade to nothing, so that it ends without a
/// click.
const TAIL_FADE_MS: usize = 8;
/// A stage that is switched on in the middle of a song fades from the untouched audio to its own over this many
/// milliseconds, because its first output is not at full level yet.
const BRIDGE_MS: usize = 5;

/// What the listener chose, always within the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TuneParams {
    /// Thousandths of normal speed, `TEMPO_MIN..=TEMPO_MAX`.
    pub tempo: u32,
    /// Cents, `-PITCH_LIMIT..=PITCH_LIMIT`.
    pub pitch: i32,
}

impl Default for TuneParams {
    fn default() -> Self {
        Self {
            tempo: TEMPO_NORMAL,
            pitch: 0,
        }
    }
}

impl TuneParams {
    /// Values outside the limits are moved to the nearest limit.
    #[must_use]
    pub fn new(tempo: u32, pitch: i32) -> Self {
        Self {
            tempo: tempo.clamp(TEMPO_MIN, TEMPO_MAX),
            pitch: pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT),
        }
    }

    /// No change to the song: the stage can be left out.
    #[must_use]
    pub fn is_identity(self) -> bool {
        self == Self::default()
    }

    /// How many frames of song go into one frame of output.
    fn ratio(self) -> f64 {
        f64::from(self.tempo) / f64::from(TEMPO_NORMAL)
    }

    fn semitones(self) -> f32 {
        self.pitch as f32 / 100.0
    }
}

struct ControlShared {
    tempo: AtomicU32,
    pitch: AtomicI32,
    /// Counts `set` calls. Written last, read first, so a reader that sees a version sees at least those values.
    version: AtomicU32,
}

/// Tempo and pitch, shared between the side that changes them and the audio callback. Cloning shares them.
#[derive(Clone)]
pub struct TuneControl {
    shared: Arc<ControlShared>,
}

impl Default for TuneControl {
    fn default() -> Self {
        Self {
            shared: Arc::new(ControlShared {
                tempo: AtomicU32::new(TEMPO_NORMAL),
                pitch: AtomicI32::new(0),
                version: AtomicU32::new(0),
            }),
        }
    }
}

impl TuneControl {
    /// Sets both at once; values outside the limits are moved to the nearest limit.
    pub fn set(&self, tempo: u32, pitch: i32) {
        let p = TuneParams::new(tempo, pitch);
        let s = &*self.shared;
        s.tempo.store(p.tempo, Ordering::Relaxed);
        s.pitch.store(p.pitch, Ordering::Relaxed);
        s.version.fetch_add(1, Ordering::Release);
    }

    /// The current settings.
    #[must_use]
    pub fn params(&self) -> TuneParams {
        self.read().1
    }

    fn version(&self) -> u32 {
        self.shared.version.load(Ordering::Acquire)
    }

    /// The version first, then the values: the values are at least as new as the version.
    fn read(&self) -> (u32, TuneParams) {
        let s = &*self.shared;
        let version = s.version.load(Ordering::Acquire);
        let params = TuneParams {
            tempo: s.tempo.load(Ordering::Relaxed),
            pitch: s.pitch.load(Ordering::Relaxed),
        };
        (version, params)
    }
}

/// What one call of [`Tuner::fill`] did, in interleaved samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Samples written to the output (the rest of it is the caller's to pad with silence).
    pub written: usize,
    /// Samples taken from the buffer: the song time that went by.
    pub taken: usize,
}

/// Owns the stretcher and the buffers it works in, all made once so that the callback never allocates.
pub struct Tuner {
    control: TuneControl,
    seen: Option<u32>,
    params: TuneParams,
    /// An exact speed that overrides the control's tempo (see `set_speed`).
    speed: Option<f64>,
    rate: u32,
    stretch: Stretch,
    /// Frames of the stretcher's window, and the two halves of its latency.
    window: usize,
    input_latency: usize,
    output_latency: usize,
    /// The stretcher holds audio and is being fed.
    running: bool,
    /// Output frames of silence given while the start of a song waited for enough audio.
    waited: usize,
    /// Input frames not yet given out because the ratio is not a whole number (kept between calls so that the average
    /// speed is exact).
    carry: f64,
    /// Whether the stretcher was given audio that has not come out yet.
    holds_audio: bool,
    inp: [Vec<f32>; 2],
    outp: [Vec<f32>; 2],
    /// What was left in the stretcher when the audio ran out, still to be played (interleaved), and where it is.
    tail: Vec<f32>,
    tail_pos: usize,
    /// The first frames of the audio as it was, to fade from when the stage starts in the middle of a song (see
    /// `start`), and how many of them have been used.
    bridge: Vec<f32>,
    bridge_pos: usize,
}

// SAFETY: `Stretch` owns a C++ object and has no thread affinity (no thread-local state, no shared statics); it is
// not `Sync`, and the only way in is `&mut Tuner`, held under the pipeline's `Inner` mutex.
unsafe impl Send for Tuner {}

impl Tuner {
    #[must_use]
    pub fn new(rate: u32, control: TuneControl) -> Self {
        let mut stretch = Stretch::new();
        stretch.preset_default(CHANNELS as i32, rate as f32);
        let window = usize::try_from(stretch.block_samples()).unwrap_or(0);
        let input_latency = usize::try_from(stretch.input_latency()).unwrap_or(0);
        let output_latency = usize::try_from(stretch.output_latency()).unwrap_or(0);
        let in_cap = CHUNK_FRAMES * 2 + 8;
        let out_cap = CHUNK_FRAMES.max(window);
        Self {
            control,
            seen: None,
            params: TuneParams::default(),
            speed: None,
            rate,
            stretch,
            window,
            input_latency,
            output_latency,
            running: false,
            waited: 0,
            carry: 0.0,
            holds_audio: false,
            inp: [vec![0.0; in_cap], vec![0.0; in_cap]],
            outp: [vec![0.0; out_cap], vec![0.0; out_cap]],
            tail: Vec::with_capacity(
                (2 * input_latency + output_latency + CHUNK_FRAMES) * CHANNELS,
            ),
            tail_pos: 0,
            bridge: Vec::with_capacity((rate as usize * BRIDGE_MS / 1000 + 1) * CHANNELS),
            bridge_pos: 0,
        }
    }

    /// Plays at exactly `speed` song frames per output frame (within the tempo limits), whatever the control says, from
    /// the next call of `fill` on: automix bends the end of a song to the next one's tempo with this, where a step of
    /// a thousandth would drift by a beat's worth over a long mix. `None` goes back to the control's tempo.
    pub fn set_speed(&mut self, speed: Option<f64>) {
        let (low, high) = (
            f64::from(TEMPO_MIN) / f64::from(TEMPO_NORMAL),
            f64::from(TEMPO_MAX) / f64::from(TEMPO_NORMAL),
        );
        self.speed = speed.filter(|s| s.is_finite()).map(|s| s.clamp(low, high));
    }

    /// How many frames of song go into one frame of output now.
    fn ratio(&self) -> f64 {
        self.speed.unwrap_or_else(|| self.params.ratio())
    }

    /// Forget everything: the audio before this point is not coming back (a skip, a seek, a stop). The next call
    /// starts the stage afresh, aligned with the first audio it is given.
    pub fn reset(&mut self) {
        self.running = false;
        self.waited = 0;
        self.carry = 0.0;
        self.holds_audio = false;
        self.tail.clear();
        self.tail_pos = 0;
        self.bridge.clear();
        self.bridge_pos = 0;
    }

    /// How far the sound lags behind the audio taken from the buffer, in frames of song (not of output), for the
    /// tracker of what has been heard. Zero while the stage is not in the way.
    #[must_use]
    pub fn lag_frames(&self) -> u64 {
        if self.running {
            return self.lag_for(self.ratio()) as u64;
        }
        // The last of the song is still being played from the tail: that much of the song is not heard yet.
        let left = (self.tail.len() - self.tail_pos) / CHANNELS;
        (left as f64 * self.ratio()).round() as u64
    }

    /// The song-time length of a device latency given in output frames.
    #[must_use]
    pub fn song_frames(&self, output_frames: u64) -> u64 {
        if self.running {
            (output_frames as f64 * self.ratio()).round() as u64
        } else {
            output_frames
        }
    }

    /// Fills `out` (interleaved stereo) from the front of `buf` and says how much of each was used.
    pub fn fill(&mut self, buf: &mut VecDeque<f32>, out: &mut [f32]) -> Filled {
        self.refresh();
        let mut done = Filled::default();
        if self.tail_pos < self.tail.len() {
            done.written = self.emit_tail(out);
            if self.tail_pos < self.tail.len() {
                return done;
            }
        }
        let rest = &mut out[done.written..];
        let more = if !self.running && self.params.is_identity() && self.speed.is_none() {
            pass(buf, rest)
        } else {
            self.tuned(buf, rest)
        };
        Filled {
            written: done.written + more.written,
            taken: more.taken,
        }
    }

    /// Takes new settings if there are any.
    fn refresh(&mut self) {
        let version = self.control.version();
        if self.seen == Some(version) {
            return;
        }
        let (version, params) = self.control.read();
        self.seen = Some(version);
        self.params = params;
        let limit = (params.pitch != 0).then(|| 8000.0 / self.rate as f32);
        self.stretch
            .set_transpose_semitones(params.semitones(), limit);
    }

    fn tuned(&mut self, buf: &mut VecDeque<f32>, out: &mut [f32]) -> Filled {
        let mut taken = 0;
        if !self.running {
            let Some(warmed) = self.start(buf) else {
                // Waiting for the audio to be decoded: a moment of silence, nothing used. Only time with some audio
                // there counts towards giving up; an empty buffer (a stalled stream) is waited for as long as it takes.
                if !buf.is_empty() {
                    self.waited += out.len() / CHANNELS;
                }
                return Filled::default();
            };
            taken = warmed;
        }
        let ratio = self.ratio();
        let frames_out = out.len() / CHANNELS;
        let mut produced = 0;
        while produced < frames_out {
            let chunk = (frames_out - produced).min(CHUNK_FRAMES);
            let wanted_f = chunk as f64 * ratio + self.carry;
            let wanted = (wanted_f.round() as usize).max(1);
            let available = buf.len() / CHANNELS;
            if available == 0 {
                if self.holds_audio {
                    self.begin_tail();
                    let at = produced * CHANNELS;
                    let n = self.emit_tail(&mut out[at..]);
                    produced += n / CHANNELS;
                }
                break;
            }
            let take = wanted.min(available);
            // Short of audio: as much output as the audio that is there makes at this speed.
            let make = if take == wanted {
                chunk
            } else {
                ((take as f64 / ratio).floor() as usize).min(chunk)
            };
            if make == 0 {
                break;
            }
            self.carry = if take == wanted {
                wanted_f - wanted as f64
            } else {
                0.0
            };
            let at = produced * CHANNELS;
            let region = &mut out[at..at + make * CHANNELS];
            self.run(buf, take, make, Some(&mut *region));
            self.finish(region);
            produced += make;
            taken += take;
            if take < wanted {
                break;
            }
        }
        Filled {
            written: produced * CHANNELS,
            taken: taken * CHANNELS,
        }
    }

    /// How much audio the stretcher has to take in before what it says is the song: its look-ahead plus the delay of
    /// its output at this speed, in frames of song. (Measured in the tests, with clicks, at several speeds.)
    fn lag_for(&self, ratio: f64) -> usize {
        self.input_latency + (self.output_latency as f64 * ratio).round() as usize
    }

    /// Brings the stretcher up and returns how many frames of the buffer it took in doing so. `None`: not enough is
    /// decoded yet (nothing at all, or less than it has to take in and not yet for `PATIENCE_MS`).
    ///
    /// A phase vocoder answers with a delay: what it says in the first moments is not the song yet. So it is fed the
    /// first `lag` frames of the audio that is about to be played, and what it says meanwhile is thrown away. From then
    /// on its output *is* the audio that comes next, with nothing missing, no silent start and no repeat, and the
    /// song runs `lag` frames ahead of the sound, which [`Tuner::lag_frames`] reports. It uses audio from the
    /// buffer's look-ahead, which is why this works at the start of a song, in the middle of one (the listener turned
    /// the stage on) and after the audio ran dry.
    ///
    /// Signalsmith's own `seek` pre-roll is not used: with it the first output of a start has a one-sample spike
    /// (found with a sine, in the tests of the first version of this module).
    fn start(&mut self, buf: &mut VecDeque<f32>) -> Option<usize> {
        let ratio = self.ratio();
        let need = self.lag_for(ratio);
        let available = buf.len() / CHANNELS;
        let patience = self.rate as usize * PATIENCE_MS / 1000;
        if available == 0 || (available < need && self.waited < patience) {
            return None;
        }
        self.waited = 0;
        self.stretch.reset();
        let bridge_frames = (self.rate as usize * BRIDGE_MS / 1000).min(available);
        self.bridge.clear();
        self.bridge
            .extend(buf.iter().take(bridge_frames * CHANNELS));
        self.bridge_pos = 0;
        let warmed = available.min(need);
        let mut left = warmed;
        while left > 0 {
            // At most as much as makes `CHUNK_FRAMES` of output at this speed (the output buffers' size).
            let take = left.min(((CHUNK_FRAMES as f64 * ratio) as usize).max(1));
            let make = ((take as f64 / ratio).ceil() as usize).clamp(1, CHUNK_FRAMES);
            self.run(buf, take, make, None);
            left -= take;
        }
        self.running = true;
        self.carry = 0.0;
        Some(warmed)
    }

    /// One call of the stretcher: `take` frames from the front of `buf` in, `make` frames out (into `out`, or thrown
    /// away).
    fn run(&mut self, buf: &mut VecDeque<f32>, take: usize, make: usize, out: Option<&mut [f32]>) {
        for (i, frame) in buf.drain(..take * CHANNELS).enumerate() {
            let (frame_no, ch) = (i / CHANNELS, i % CHANNELS);
            self.inp[ch][frame_no] = frame;
        }
        let in_ptrs = [self.inp[0].as_ptr(), self.inp[1].as_ptr()];
        let mut out_ptrs = [self.outp[0].as_mut_ptr(), self.outp[1].as_mut_ptr()];
        // SAFETY: two channel pointers each way; the input buffers hold at least `take` frames (`take` is at most
        // twice `CHUNK_FRAMES` plus rounding, their size) and the output ones at least `make` (at most `CHUNK_FRAMES`).
        unsafe {
            self.stretch
                .process(&in_ptrs, take as i32, &mut out_ptrs, make as i32);
        }
        self.holds_audio = true;
        if let Some(out) = out {
            for (i, frame) in out
                .as_chunks_mut::<CHANNELS>()
                .0
                .iter_mut()
                .take(make)
                .enumerate()
            {
                frame[0] = self.outp[0][i];
                frame[1] = self.outp[1][i];
            }
        }
    }

    /// The last touches on what the stretcher made: the fade from the untouched audio after a start in the middle of a
    /// song, and a soft limit (a phase vocoder can overshoot full scale a little, and nothing after this stage would
    /// catch it when the equalizer is off).
    fn finish(&mut self, frames: &mut [f32]) {
        let total = self.bridge.len() / CHANNELS;
        for frame in frames.as_chunks_mut::<CHANNELS>().0 {
            if self.bridge_pos < total {
                let w = (self.bridge_pos + 1) as f32 / (total + 1) as f32;
                for (c, v) in frame.iter_mut().enumerate() {
                    *v = self.bridge[self.bridge_pos * CHANNELS + c] * (1.0 - w) + *v * w;
                }
                self.bridge_pos += 1;
            }
            for v in frame {
                *v = soft_limit(*v);
            }
        }
    }

    /// The audio ran out while the stretcher still holds the last window of it: take that out, so that the end of a
    /// song (or the moment before a stall) is not cut off, and stop the stage. It starts again, mid-song, when more
    /// audio comes.
    ///
    /// Signalsmith's way to end: first let its processing point reach the end of the audio by giving it one input
    /// latency of silence (the output of that is the last of the song), then `flush` what is left in its window.
    fn begin_tail(&mut self) {
        self.tail.clear();
        self.tail_pos = 0;
        let ratio = self.ratio();
        let mut left = self.input_latency;
        while left > 0 {
            // At most as much as makes `CHUNK_FRAMES` of output at this speed (the output buffers' size).
            let take = left.min(((CHUNK_FRAMES as f64 * ratio) as usize).max(1));
            let make = ((take as f64 / ratio).ceil() as usize).clamp(1, CHUNK_FRAMES);
            for ch in &mut self.inp {
                ch[..take].fill(0.0);
            }
            let in_ptrs = [self.inp[0].as_ptr(), self.inp[1].as_ptr()];
            let mut out_ptrs = [self.outp[0].as_mut_ptr(), self.outp[1].as_mut_ptr()];
            // SAFETY: as in `run`.
            unsafe {
                self.stretch
                    .process(&in_ptrs, take as i32, &mut out_ptrs, make as i32);
            }
            for i in 0..make {
                self.tail.push(self.outp[0][i]);
                self.tail.push(self.outp[1][i]);
            }
            left -= take;
        }
        let n = self.window;
        for ch in &mut self.outp {
            ch[..n].fill(0.0);
        }
        let mut ptrs = [self.outp[0].as_mut_ptr(), self.outp[1].as_mut_ptr()];
        // SAFETY: two channel pointers to `n` samples each (the window; the output buffers are at least that long).
        unsafe { self.stretch.flush(&mut ptrs, n as i32) };
        for i in 0..self.output_latency.min(n) {
            self.tail.push(self.outp[0][i]);
            self.tail.push(self.outp[1][i]);
        }
        let frames = self.tail.len() / CHANNELS;
        let fade = (self.rate as usize * TAIL_FADE_MS / 1000).clamp(1, frames.max(1));
        for i in 0..frames {
            let g = if i + fade >= frames {
                (frames - i) as f32 / fade as f32
            } else {
                1.0
            };
            let at = i * CHANNELS;
            self.tail[at] = soft_limit(self.tail[at] * g);
            self.tail[at + 1] = soft_limit(self.tail[at + 1] * g);
        }
        self.running = false;
        self.holds_audio = false;
    }

    fn emit_tail(&mut self, out: &mut [f32]) -> usize {
        let n = (self.tail.len() - self.tail_pos).min(out.len() / CHANNELS * CHANNELS);
        out[..n].copy_from_slice(&self.tail[self.tail_pos..self.tail_pos + n]);
        self.tail_pos += n;
        n
    }
}

/// The stage is not in the way: the samples go through unchanged.
fn pass(buf: &mut VecDeque<f32>, out: &mut [f32]) -> Filled {
    let n = out.len().min(buf.len());
    for (o, v) in out.iter_mut().zip(buf.drain(..n)) {
        *o = v;
    }
    Filled {
        written: n,
        taken: n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: u32 = 48_000;
    const CALLBACK: usize = 480;

    fn sine(hz: f32, frames: usize, amp: f32) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = amp * (TAU * hz * i as f32 / RATE as f32).sin();
                [v, v]
            })
            .collect()
    }

    /// Adds a click (a step of 0.5 for one frame) every `every` frames from `first`; the frames where they are.
    fn with_clicks(mut v: Vec<f32>, every: usize, first: usize) -> (Vec<f32>, Vec<usize>) {
        let mut at = Vec::new();
        let mut m = first;
        while (m + 2) * CHANNELS < v.len() {
            v[m * CHANNELS] += 0.5;
            v[m * CHANNELS + 1] += 0.5;
            at.push(m);
            m += every;
        }
        (v, at)
    }

    /// Where the clicks are in a (stereo) output: the second difference of the left channel jumps. A stretched click
    /// rings for a few milliseconds: hits closer than 30 ms are one.
    fn clicks_in(out: &[f32]) -> Vec<usize> {
        let l: Vec<f32> = out.iter().step_by(CHANNELS).copied().collect();
        let mut hits: Vec<usize> = Vec::new();
        for i in 1..l.len().saturating_sub(1) {
            let d2 = (l[i + 1] - 2.0 * l[i] + l[i - 1]).abs();
            if d2 > 0.12 && hits.last().is_none_or(|&h| i - h > RATE as usize * 3 / 100) {
                hits.push(i);
            }
        }
        hits
    }

    /// Whether there is a click within `slack` frames of output frame `at`.
    fn click_near(out: &[f32], at: usize, slack: usize) -> bool {
        let l: Vec<f32> = out.iter().step_by(CHANNELS).copied().collect();
        (at.saturating_sub(slack).max(1)..(at + slack).min(l.len() - 1))
            .any(|i| (l[i + 1] - 2.0 * l[i] + l[i - 1]).abs() > 0.12)
    }

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|s| s * s).sum::<f32>() / v.len().max(1) as f32).sqrt()
    }

    /// The pitch of a clean tone, by its rising zero crossings (interpolated).
    fn tone_hz(stereo: &[f32]) -> f32 {
        let left: Vec<f32> = stereo.iter().step_by(CHANNELS).copied().collect();
        let (mut first, mut last, mut count) = (None, 0.0, 0);
        for (i, w) in left.windows(2).enumerate() {
            if w[0] < 0.0 && w[1] >= 0.0 {
                let t = i as f32 + -w[0] / (w[1] - w[0]);
                first.get_or_insert(t);
                last = t;
                count += 1;
            }
        }
        (count - 1) as f32 * RATE as f32 / (last - first.unwrap())
    }

    /// Frames in a row, of at least `min_run`, that are quieter than `floor` (a sine crosses zero for a moment: the run
    /// has to be longer than that).
    fn longest_quiet_run(out: &[f32], floor: f32, from: usize, to: usize) -> usize {
        let (mut best, mut run) = (0, 0);
        for v in out.iter().step_by(CHANNELS).skip(from).take(to - from) {
            run = if v.abs() < floor { run + 1 } else { 0 };
            best = best.max(run);
        }
        best
    }

    struct Played {
        out: Vec<f32>,
        /// After each callback: (output samples so far, input samples taken so far).
        marks: Vec<(usize, usize)>,
    }

    impl Played {
        /// The song position (input frames taken) at the moment output frame `h` was written, between callbacks
        /// interpolated in proportion.
        fn taken_at(&self, h: usize) -> f64 {
            let i = self.marks.iter().position(|m| m.0 / CHANNELS > h).unwrap();
            let (o1, t1) = self.marks[i];
            let (o0, t0) = if i == 0 { (0, 0) } else { self.marks[i - 1] };
            let share = (h * CHANNELS - o0) as f64 / (o1 - o0) as f64;
            (t0 as f64 + share * (t1 - t0) as f64) / CHANNELS as f64
        }
    }

    /// Plays `input` through `tuner` the way the device would: callbacks of `CALLBACK` frames, until the input is used up
    /// and nothing more comes out. `act` runs before each callback, with its number.
    fn play(tuner: &mut Tuner, input: &[f32], mut act: impl FnMut(usize, &mut Tuner)) -> Played {
        let mut buf: VecDeque<f32> = input.iter().copied().collect();
        let (mut out, mut marks) = (Vec::new(), Vec::new());
        let (mut taken, mut quiet) = (0, 0);
        for i in 0..100_000 {
            if quiet >= 4 {
                break;
            }
            act(i, tuner);
            let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
            let f = tuner.fill(&mut buf, &mut cb);
            out.extend_from_slice(&cb[..f.written]);
            taken += f.taken;
            marks.push((out.len(), taken));
            quiet = if f.written == 0 { quiet + 1 } else { 0 };
        }
        Played { out, marks }
    }

    fn tuner_with(tempo: u32, pitch: i32) -> Tuner {
        let control = TuneControl::default();
        control.set(tempo, pitch);
        Tuner::new(RATE, control)
    }

    #[test]
    fn settings_are_clamped_and_identity_is_found() {
        assert_eq!(TuneParams::default(), TuneParams::new(1000, 0));
        assert!(TuneParams::default().is_identity());
        assert!(!TuneParams::new(1001, 0).is_identity());
        assert!(!TuneParams::new(1000, 1).is_identity());
        let low = TuneParams::new(0, i32::MIN);
        assert_eq!((low.tempo, low.pitch), (TEMPO_MIN, -PITCH_LIMIT));
        let high = TuneParams::new(u32::MAX, i32::MAX);
        assert_eq!((high.tempo, high.pitch), (TEMPO_MAX, PITCH_LIMIT));
    }

    #[test]
    fn the_control_is_shared_and_clamps() {
        let a = TuneControl::default();
        let b = a.clone();
        assert_eq!(b.params(), TuneParams::default());
        a.set(1250, -300);
        assert_eq!(b.params(), TuneParams::new(1250, -300));
        let before = b.version();
        b.set(9_999, 9_999);
        assert_eq!(a.params(), TuneParams::new(TEMPO_MAX, PITCH_LIMIT));
        assert_ne!(a.version(), before);
    }

    #[test]
    fn at_normal_speed_the_samples_pass_bit_for_bit() {
        let input: Vec<f32> = (0..9_601u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32 - 0.5)
            .collect();
        let mut t = Tuner::new(RATE, TuneControl::default());
        let mut buf: VecDeque<f32> = input.iter().copied().collect();
        let mut out = vec![0.0f32; 4_800];
        let mut heard = Vec::new();
        while !buf.is_empty() {
            let f = t.fill(&mut buf, &mut out);
            assert_eq!(f.written, f.taken);
            heard.extend_from_slice(&out[..f.written]);
        }
        assert_eq!(heard.len(), input.len());
        assert!(
            heard
                .iter()
                .zip(&input)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "a sample was changed"
        );
        assert_eq!(t.lag_frames(), 0);
    }

    #[test]
    fn tempo_changes_the_speed_and_leaves_the_pitch() {
        for tempo in [500u32, 800, 1250, 2000] {
            let mut t = tuner_with(tempo, 0);
            let p = play(&mut t, &sine(440.0, RATE as usize * 6, 0.4), |_, _| {});
            // The middle two seconds, away from the start and the end.
            let (a, b) = (p.marks[100], p.marks[200]);
            let speed = (b.1 - a.1) as f64 / (b.0 - a.0) as f64;
            let want = f64::from(tempo) / 1000.0;
            assert!(
                (speed / want - 1.0).abs() < 0.002,
                "tempo {tempo}: the song went by at {speed}"
            );
            let mid = &p.out[a.0..b.0];
            let hz = tone_hz(mid);
            assert!(
                (hz - 440.0).abs() < 0.6,
                "tempo {tempo}: the tone is {hz} Hz"
            );
            assert!(
                (rms(mid) - 0.283).abs() < 0.01,
                "tempo {tempo}: the level moved"
            );
        }
    }

    #[test]
    fn pitch_changes_the_pitch_and_leaves_the_speed() {
        for (cents, want_hz) in [(1200, 880.0f32), (-700, 293.66), (100, 466.16)] {
            let mut t = tuner_with(1000, cents);
            let p = play(&mut t, &sine(440.0, RATE as usize * 6, 0.4), |_, _| {});
            let (a, b) = (p.marks[100], p.marks[200]);
            let speed = (b.1 - a.1) as f64 / (b.0 - a.0) as f64;
            assert!(
                (speed - 1.0).abs() < 0.002,
                "{cents} cents: the speed is {speed}"
            );
            let hz = tone_hz(&p.out[a.0..b.0]);
            assert!(
                (hz / want_hz - 1.0).abs() < 0.002,
                "{cents} cents: the tone is {hz} Hz, wanted {want_hz}"
            );
        }
    }

    #[test]
    fn the_song_runs_ahead_of_the_sound_by_the_reported_lag() {
        // Clicks tell where a moment of the song is heard: the lag is what the tracker of heard time subtracts, so
        // an error here is an error in the position, the lyrics and the scrobbles.
        for (tempo, pitch) in [(1250, 0), (800, 0), (1000, 100), (2000, 0), (500, 0)] {
            let mut t = tuner_with(tempo, pitch);
            let (input, at) = with_clicks(sine(440.0, RATE as usize * 6, 0.4), 12_000, 6_000);
            let p = play(&mut t, &input, |_, _| {});
            let found = clicks_in(&p.out);
            let lag = t.lag_for(f64::from(tempo) / 1000.0) as f64;
            // The clicks in the middle, away from the start and the end (and any hit that is not a click).
            let mut checked = 0;
            for m in at.iter().filter(|&&m| (60_000..220_000).contains(&m)) {
                let ratio = f64::from(tempo) / 1000.0;
                let near = found
                    .iter()
                    .find(|&&h| (*m as f64 / ratio - h as f64).abs() < f64::from(RATE) * 0.02)
                    .unwrap_or_else(|| {
                        panic!("tempo {tempo}: the click at {m} was not heard where expected")
                    });
                let measured = p.taken_at(*near) - *m as f64;
                assert!(
                    (measured - lag).abs() < f64::from(RATE) * 0.002,
                    "tempo {tempo}: lag {measured} measured, {lag} reported"
                );
                checked += 1;
            }
            assert!(checked >= 8, "too few clicks checked: {checked}");
        }
    }

    #[test]
    fn switching_on_in_the_middle_of_a_song_leaves_no_gap_and_repeats_nothing() {
        let (input, at) = with_clicks(sine(440.0, RATE as usize * 4, 0.4), 12_000, 6_000);
        let mut t = Tuner::new(RATE, TuneControl::default());
        let control = t.control.clone();
        let p = play(&mut t, &input, |i, _| {
            if i == 100 {
                control.set(1250, 0); // one second in
            }
        });
        // No silence around the switch (a sine is under 20 ms of silence even where it crosses zero).
        let quiet = longest_quiet_run(&p.out, 0.02, 40_000, 70_000);
        assert!(
            quiet < RATE as usize / 200,
            "{quiet} frames of near silence at the switch"
        );
        // Every click once: none lost to a pre-roll, none played twice.
        assert_eq!(clicks_in(&p.out).len(), at.len(), "clicks heard");
        // The level stays where it was, window by window across the switch.
        for k in (36_000..90_000).step_by(480) {
            let level = rms(&p.out[k * CHANNELS..(k + 480) * CHANNELS]);
            assert!(
                (0.2..0.4).contains(&level),
                "level {level} at output frame {k}"
            );
        }
    }

    #[test]
    fn a_song_that_starts_with_the_stage_on_is_whole() {
        // A click at the very first frames of the song must come out.
        let mut input = sine(440.0, RATE as usize * 2, 0.4);
        input[200 * CHANNELS] += 0.5;
        input[200 * CHANNELS + 1] += 0.5;
        let mut t = tuner_with(1250, 0);
        let p = play(&mut t, &input, |_, _| {});
        let expected = (200.0 / 1.25) as usize;
        assert!(
            click_near(&p.out, expected, RATE as usize / 100),
            "the click in the first 5 ms of the song was not heard near output frame {expected}"
        );
    }

    #[test]
    fn a_start_at_any_speed_has_no_quiet_start() {
        // Found by the render harness: at 0.5x the warm-up was fed in pieces too big for its output buffer, so it ran
        // at the wrong speed and the song began with 20 ms of near silence.
        for tempo in [500u32, 640, 800, 1250, 2000] {
            let mut t = tuner_with(tempo, 0);
            let p = play(&mut t, &sine(440.0, RATE as usize * 2, 0.4), |_, _| {});
            let quiet = longest_quiet_run(&p.out, 0.02, 0, 9_600);
            assert!(
                quiet < RATE as usize / 200,
                "tempo {tempo}: {quiet} quiet frames at the start"
            );
        }
    }

    #[test]
    fn the_end_of_the_audio_is_played_out() {
        // A click 20 ms before the last frame: it is still inside the stretcher when the buffer runs dry.
        let mut input = sine(440.0, RATE as usize * 3, 0.4);
        let last = input.len() / CHANNELS - 960;
        input[last * CHANNELS] += 0.5;
        input[last * CHANNELS + 1] += 0.5;
        for (tempo, pitch) in [(1250, 0), (800, 0), (1000, 300)] {
            let mut t = tuner_with(tempo, pitch);
            let p = play(&mut t, &input, |_, _| {});
            assert_eq!(
                clicks_in(&p.out).len(),
                1,
                "tempo {tempo}: the click at the end"
            );
            // And it ends quietly: the last frames are faded, not cut at full level.
            let tail = &p.out[p.out.len() - 2 * CHANNELS..];
            assert!(
                tail.iter().all(|v| v.abs() < 0.05),
                "tempo {tempo}: ends at {tail:?}"
            );
        }
    }

    #[test]
    fn audio_that_runs_dry_and_comes_back_loses_nothing() {
        let (input, at) = with_clicks(sine(440.0, RATE as usize * 3, 0.4), 6_000, 3_000);
        let half = input.len() / 2 / CHANNELS * CHANNELS;
        let mut t = tuner_with(1250, 0);
        let mut buf: VecDeque<f32> = input[..half].iter().copied().collect();
        let mut out = Vec::new();
        for i in 0..2_000 {
            if i == 150 {
                // After the first half has been played, 300 ms of nothing (a stalled stream), then the rest.
                assert!(buf.is_empty());
            }
            if i == 150 + 30 {
                buf.extend(input[half..].iter().copied());
            }
            let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
            let f = t.fill(&mut buf, &mut cb);
            out.extend_from_slice(&cb[..f.written]);
            if f.written == 0 && i > 400 {
                break;
            }
        }
        assert_eq!(
            clicks_in(&out).len(),
            at.len(),
            "clicks heard across the stall"
        );
    }

    #[test]
    fn the_start_of_a_song_waits_a_moment_for_the_decoder_and_no_longer() {
        let mut t = tuner_with(1250, 0);
        let mut buf: VecDeque<f32> = sine(440.0, 100, 0.4).into_iter().collect();
        let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
        // 100 frames are less than the stretcher needs to line up with: silence, nothing used.
        assert_eq!(t.fill(&mut buf, &mut cb), Filled::default());
        assert_eq!(buf.len(), 100 * CHANNELS);
        // But not for ever: after 100 ms the song goes on with what there is.
        let mut used = 0;
        for _ in 0..20 {
            used += t.fill(&mut buf, &mut cb).taken;
        }
        assert_eq!(used, 100 * CHANNELS, "the song never started");
    }

    #[test]
    fn a_short_buffer_gives_a_proportionally_short_callback() {
        let mut t = tuner_with(1250, 0);
        let mut buf: VecDeque<f32> = sine(440.0, RATE as usize, 0.4).into_iter().collect();
        let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
        for _ in 0..20 {
            t.fill(&mut buf, &mut cb);
        }
        buf.clear();
        buf.extend(sine(440.0, 300, 0.4));
        let f = t.fill(&mut buf, &mut cb);
        assert_eq!(f.taken, 300 * CHANNELS);
        assert_eq!(
            f.written,
            240 * CHANNELS,
            "300 frames at 1.25 are 240 frames"
        );
        assert!(buf.is_empty());
    }

    #[test]
    fn settings_are_followed_from_the_next_callback() {
        let mut t = Tuner::new(RATE, TuneControl::default());
        let control = t.control.clone();
        let mut buf: VecDeque<f32> = sine(440.0, RATE as usize * 4, 0.4).into_iter().collect();
        let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
        let normal = t.fill(&mut buf, &mut cb);
        assert_eq!(normal.taken, normal.written);
        control.set(2000, 0);
        t.fill(&mut buf, &mut cb); // the start of the stage (it consumes its first window)
        for _ in 0..20 {
            t.fill(&mut buf, &mut cb);
        }
        let fast = t.fill(&mut buf, &mut cb);
        assert_eq!(
            fast.taken,
            2 * fast.written,
            "twice the song goes by per callback"
        );
        assert_eq!(t.lag_frames(), t.lag_for(2.0) as u64);
        assert_eq!(t.song_frames(1_000), 2_000);
        control.set(500, 0);
        for _ in 0..3 {
            t.fill(&mut buf, &mut cb);
        }
        let slow = t.fill(&mut buf, &mut cb);
        assert_eq!(2 * slow.taken, slow.written);
    }

    #[test]
    fn going_back_to_normal_keeps_the_sound_whole_until_the_song_changes() {
        let (input, at) = with_clicks(sine(440.0, RATE as usize * 4, 0.4), 12_000, 6_000);
        let mut t = tuner_with(1250, 0);
        let control = t.control.clone();
        let p = play(&mut t, &input, |i, _| {
            if i == 100 {
                control.set(1000, 0);
            }
        });
        assert_eq!(clicks_in(&p.out).len(), at.len());
        assert!(longest_quiet_run(&p.out, 0.02, 20_000, 150_000) < RATE as usize / 200);
        // A new song: the stage steps aside and the samples are the samples again.
        t.reset();
        let mut buf: VecDeque<f32> = sine(300.0, 4_800, 0.3).into_iter().collect();
        let want: Vec<f32> = buf.iter().copied().collect();
        let mut out = vec![0.0f32; 4_800 * CHANNELS];
        let f = t.fill(&mut buf, &mut out);
        assert_eq!((f.written, f.taken), (want.len(), want.len()));
        assert!(
            out.iter()
                .zip(&want)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }

    #[test]
    fn extremes_and_odd_sizes_do_not_break_it() {
        for (tempo, pitch) in [(500, -1200), (2000, 1200), (1000, 1200), (777, -1)] {
            let mut t = tuner_with(tempo, pitch);
            let mut buf: VecDeque<f32> = sine(1000.0, RATE as usize * 3, 0.9).into_iter().collect();
            let mut peak = 0.0f32;
            // Callback sizes from one frame to far more than the stretcher takes at a time, and an odd number of samples.
            for frames in [1, 2, 3, 7, 97, 480, 4_097, 100_000, 1] {
                let mut cb = vec![0.0f32; frames * CHANNELS + usize::from(frames == 97)];
                let f = t.fill(&mut buf, &mut cb);
                assert!(f.written <= cb.len() && f.written.is_multiple_of(CHANNELS));
                assert!(cb[..f.written].iter().all(|v| v.is_finite()));
                peak = cb[..f.written].iter().fold(peak, |p, v| p.max(v.abs()));
            }
            // A full-scale-ish input stays near full scale: the equalizer's limiter after this stage takes the rest.
            assert!(peak < 1.3, "tempo {tempo} pitch {pitch}: peak {peak}");
            // Nothing at all to play, and a zero-length callback.
            buf.clear();
            let mut none = [0.0f32; 0];
            assert_eq!(t.fill(&mut buf, &mut none), Filled::default());
        }
    }

    #[test]
    fn a_reset_in_the_middle_starts_again_at_the_new_place() {
        let (input, _) = with_clicks(sine(440.0, RATE as usize * 3, 0.4), 12_000, 6_000);
        let mut t = tuner_with(1250, 0);
        let mut buf: VecDeque<f32> = input.iter().copied().collect();
        let mut cb = vec![0.0f32; CALLBACK * CHANNELS];
        for _ in 0..50 {
            t.fill(&mut buf, &mut cb);
        }
        // A seek: what was decoded is dropped, the new place is a click at its third frame.
        t.reset();
        buf.clear();
        let mut next = sine(440.0, RATE as usize, 0.4);
        next[3 * CHANNELS] += 0.5;
        next[3 * CHANNELS + 1] += 0.5;
        let p = play(&mut t, &next, |_, _| {});
        let expected = (3.0 / 1.25) as usize;
        assert!(
            click_near(&p.out, expected, RATE as usize / 100),
            "the click right after the seek was not heard near output frame {expected}"
        );
    }
}
