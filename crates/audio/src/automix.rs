//! Automix: how one song goes into the next, chosen for each pair from what was measured of both (see
//! `crate::analysis`), and the pieces that carry it out.
//!
//! For each pair [`plan`] chooses one of three:
//!
//! * **Gapless**: the first song ends at full level and the second starts at full level, each with almost no silence
//!   at that edge (an album that runs on, a live recording). They are joined sample to sample, as without automix.
//! * **Beat-matched mix**: both songs have a clear, steady beat and their tempos are within 8 % of each other (or of
//!   half or double). The end of the first song is played slightly faster or slower until its beat is the second
//!   song's, over 8 of its beats before the mix, so the second song itself always plays at its own speed and pitch.
//!   The second song starts where its sound begins and its first beat lands on a beat of the first. The overlap is
//!   32, 16 or 8 beats: the most that fits in the longer of the first song's outro and the second's intro, and in a
//!   third of either song. It ends on the first song's last beat.
//! * **Outro mix**: otherwise, an overlap of 3 to 12 seconds (the longer of the outro and the intro, within those
//!   limits and a third of either song), ending where the first song's sound ends.
//!
//! During a mix the high frequencies cross with equal power over the whole overlap. The low ones (below 180 Hz, split
//! by a 4th-order Linkwitz-Riley crossover) stay with the first song until 45 % of the way and are handed over by 55 %:
//! the "bass swap" DJs do, so two bass lines never play over each other. In a beat-matched mix the two kick drums are
//! in step, so the bass is handed over with gains that add up to one (in-phase material); in an outro mix with equal
//! power. A lookahead limiter keeps the sum under full scale without delaying anything (the mix is worked out a few
//! milliseconds ahead of what is played).
//!
//! Sources: D. P. W. Ellis, "Beat Tracking by Dynamic Programming", JNMR 36(1), 2007 (the beat tracker); S. Linkwitz,
//! "Active Crossover Networks for Noncoincident Drivers", JAES 24(1), 1976 (the crossover); R. Bristow-Johnson, "Audio
//! EQ Cookbook" (the biquads); G. Luff, "Designing a straightforward limiter", Signalsmith Audio, 2022 (the limiter:
//! a minimum hold over the lookahead followed by a moving average of the same length never lets a peak through).

use crate::CHANNELS;
use crate::analysis::{Beats, TrackAnalysis, line};
use std::collections::VecDeque;
use std::f64::consts::{FRAC_1_SQRT_2, PI};

/// How far the tempos of two songs may be apart to be beat-matched (8 %).
pub const MAX_TEMPO_CHANGE: f64 = 0.08;
/// A song's beat must be at least this clear (see `analysis::Beats::confidence`) to be matched.
pub const MIN_CONFIDENCE: f32 = 0.3;
/// The overlaps of a beat-matched mix, in beats, longest first.
pub const MIX_BEATS: [u32; 3] = [32, 16, 8];
/// The shortest and longest outro mix.
pub const OUTRO_MIN_MS: f64 = 3_000.0;
pub const OUTRO_MAX_MS: f64 = 12_000.0;
/// The bass is handed over between these points of the overlap.
pub const BASS_SWAP: (f64, f64) = (0.45, 0.55);
/// Where the low and the high frequencies are split.
pub const CROSSOVER_HZ: f64 = 180.0;
/// How many beats the first song takes to reach the second one's tempo.
pub const RAMP_BEATS: f64 = 8.0;
/// A mix takes no more than this share (1/3) of either song.
const MAX_SHARE: f64 = 1.0 / 3.0;
/// The beats a tempo is read from at each end of a song (a song's tempo can drift; its edges are what meet).
const FIT_BEATS: usize = 48;
/// Beats further than this from the straight line through them are too unsteady to be matched (ms, RMS).
const MAX_BEAT_SCATTER_MS: f64 = 25.0;
/// The second song may take this long from its first sound to its first beat and still be beat-matched.
const MAX_LEAD_MS: f64 = 16_000.0;
/// Silence at the meeting edges this short still counts as songs that run into each other.
const RUN_ON_MS: u64 = 300;
/// Songs shorter than this are joined without a mix.
const MIN_SONG_MS: u64 = 20_000;
/// The limiter keeps every sample at or under this (just under full scale).
pub const CEILING: f32 = 0.98;
/// The limiter's lookahead, and how fast it lets go again.
const LOOKAHEAD_MS: f64 = 5.0;
const RELEASE_MS: f64 = 100.0;

/// How one song goes into the next.
#[derive(Debug, Clone, PartialEq)]
pub enum Transition {
    Gapless,
    Mix(MixPlan),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixKind {
    /// Beat-matched over this many beats.
    Beats(u32),
    Outro,
}

/// A mix, in milliseconds of each song (from its start) and of output.
#[derive(Debug, Clone, PartialEq)]
pub struct MixPlan {
    pub kind: MixKind,
    /// The point of the first song where the second one starts.
    pub out_at_ms: f64,
    /// Where the second song starts: where its sound begins.
    pub in_from_ms: f64,
    /// How long the overlap lasts (ms of output).
    pub length_ms: f64,
    /// How fast the first song plays during the overlap, in song time per output time (1 for an outro mix).
    pub rate: f64,
    /// Where in the first song it starts moving to `rate` (equal to `out_at_ms` when there is nothing to change).
    pub ramp_from_ms: f64,
}

/// The tempo of a stretch of beats, as a straight line: beat `k` is at `first + k * step` (ms).
#[derive(Debug, Clone, Copy)]
struct Grid {
    first: f64,
    step: f64,
    /// How many beats it was read from, and the index of the last of them.
    count: usize,
}

impl Grid {
    fn at(&self, k: f64) -> f64 {
        self.first + k * self.step
    }
}

/// A straight line through `beats`, or `None` if they are too few or too unsteady.
fn grid(beats: &[u32]) -> Option<Grid> {
    if beats.len() < 8 {
        return None;
    }
    let (first, step) = line(beats);
    let scatter = (beats
        .iter()
        .enumerate()
        .map(|(k, b)| (f64::from(*b) - (first + k as f64 * step)).powi(2))
        .sum::<f64>()
        / beats.len() as f64)
        .sqrt();
    (step > 0.0 && scatter <= MAX_BEAT_SCATTER_MS).then_some(Grid {
        first,
        step,
        count: beats.len(),
    })
}

fn steady(a: &TrackAnalysis) -> Option<&Beats> {
    a.beats.as_ref().filter(|b| b.confidence >= MIN_CONFIDENCE)
}

/// Chooses how the song measured as `out` goes into the one measured as `inc` (see the module notes).
#[must_use]
pub fn plan(out: &TrackAnalysis, inc: &TrackAnalysis) -> Transition {
    let run_on = out.ends_abruptly
        && inc.starts_abruptly
        && out.duration_ms.saturating_sub(out.audible_end_ms) <= RUN_ON_MS
        && inc.audible_start_ms <= RUN_ON_MS;
    let too_short = out.audible_end_ms.saturating_sub(out.audible_start_ms) < MIN_SONG_MS
        || inc.audible_end_ms.saturating_sub(inc.audible_start_ms) < MIN_SONG_MS;
    if run_on || too_short {
        return Transition::Gapless;
    }
    let most = MAX_SHARE * out.duration_ms.min(inc.duration_ms) as f64;
    let room = out
        .audible_end_ms
        .saturating_sub(out.outro_start_ms)
        .max(inc.intro_end_ms.saturating_sub(inc.audible_start_ms)) as f64;
    if let Some(p) = beat_matched(out, inc, room, most) {
        return Transition::Mix(p);
    }
    let length = room.clamp(OUTRO_MIN_MS, OUTRO_MAX_MS).min(most);
    if length < OUTRO_MIN_MS / 3.0 {
        return Transition::Gapless;
    }
    Transition::Mix(MixPlan {
        kind: MixKind::Outro,
        out_at_ms: out.audible_end_ms as f64 - length,
        in_from_ms: inc.audible_start_ms as f64,
        length_ms: length,
        rate: 1.0,
        ramp_from_ms: out.audible_end_ms as f64 - length,
    })
}

fn beat_matched(out: &TrackAnalysis, inc: &TrackAnalysis, room: f64, most: f64) -> Option<MixPlan> {
    let (a, b) = (steady(out)?, steady(inc)?);
    // The first song's last beats (within its sound) and the second one's first.
    let a_beats: Vec<u32> = a
        .beats_ms
        .iter()
        .copied()
        .filter(|t| u64::from(*t) <= out.audible_end_ms)
        .collect();
    let a_beats = &a_beats[a_beats.len().saturating_sub(FIT_BEATS)..];
    let b_beats: Vec<u32> = b
        .beats_ms
        .iter()
        .copied()
        .filter(|t| u64::from(*t) >= inc.audible_start_ms)
        .take(FIT_BEATS)
        .collect();
    let (ga, gb) = (grid(a_beats)?, grid(&b_beats)?);
    // The second song's beat, or its half or double, closest to the first song's.
    let (rate, step) = [0.5, 1.0, 2.0]
        .iter()
        .map(|m| (ga.step / (m * gb.step), m * gb.step))
        .min_by(|x, y| (x.0 - 1.0).abs().total_cmp(&(y.0 - 1.0).abs()))?;
    if (rate - 1.0).abs() > MAX_TEMPO_CHANGE {
        return None;
    }
    let in_from = inc.audible_start_ms as f64;
    let lead = gb.first - in_from;
    if !(0.0..=MAX_LEAD_MS).contains(&lead) {
        return None;
    }
    // The last beat of the first song is where the mix ends; counting back gives where the second song's first
    // beat falls. Beats of the first song are `ga.step` apart in its own time, `step` apart once it plays at `rate`.
    let last = (ga.count - 1) as f64;
    let beats = MIX_BEATS.into_iter().find(|&n| {
        let length = lead + f64::from(n) * step;
        let fits_song = f64::from(n) <= last && length <= most;
        fits_song && (f64::from(n) * step <= room || n == MIX_BEATS[MIX_BEATS.len() - 1])
    })?;
    let first_beat_at = ga.at(last - f64::from(beats));
    let out_at = first_beat_at - lead * rate;
    let ramp_ms = if (rate - 1.0).abs() < 1e-4 {
        0.0
    } else {
        RAMP_BEATS * ga.step
    };
    let ramp_from = out_at - ramp_ms;
    if ramp_from < out.audible_start_ms as f64 {
        return None;
    }
    Some(MixPlan {
        kind: MixKind::Beats(beats),
        out_at_ms: out_at,
        in_from_ms: in_from,
        length_ms: lead + f64::from(beats) * step,
        rate,
        ramp_from_ms: ramp_from,
    })
}

/// The gains at `t` of the overlap (0: it begins, 1: it is over): `(high out, high in, low out, low in)`.
#[must_use]
pub fn gains(t: f64, kind: MixKind) -> (f32, f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let angle = t * PI / 2.0;
    let u = ((t - BASS_SWAP.0) / (BASS_SWAP.1 - BASS_SWAP.0)).clamp(0.0, 1.0);
    let (low_out, low_in) = match kind {
        // In step: amplitudes that add up to one, along a raised cosine.
        MixKind::Beats(_) => {
            let g = f64::midpoint(1.0, (u * PI).cos());
            (g, 1.0 - g)
        }
        MixKind::Outro => ((u * PI / 2.0).cos(), (u * PI / 2.0).sin()),
    };
    (
        angle.cos() as f32,
        angle.sin() as f32,
        low_out as f32,
        low_in as f32,
    )
}

/// One second-order section, transposed direct form II, in double precision (a 180 Hz filter at 48 kHz has its poles
/// close to the unit circle).
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// RBJ cookbook low or high pass with Q = 1/sqrt(2) (Butterworth).
    fn butterworth(rate: u32, hz: f64, high: bool) -> Self {
        let w = 2.0 * PI * hz / f64::from(rate);
        let alpha = w.sin() / (2.0 * FRAC_1_SQRT_2);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b = if high {
            let half = f64::midpoint(1.0, cos);
            [half, -(1.0 + cos), half]
        } else {
            [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0]
        };
        Self {
            b: [b[0] / a0, b[1] / a0, b[2] / a0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A 4th-order Linkwitz-Riley crossover for stereo: each band is two Butterworth sections in a row. The two bands
/// add up to an all-pass (flat level, a phase turn around the crossover), so with both at full gain nothing changes
/// but that phase, and the bands can be faded against each other without a hole or a bump at the crossover.
#[derive(Debug, Clone)]
pub struct Crossover {
    low: [[Biquad; 2]; CHANNELS],
    high: [[Biquad; 2]; CHANNELS],
}

impl Crossover {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        let lp = Biquad::butterworth(rate, CROSSOVER_HZ, false);
        let hp = Biquad::butterworth(rate, CROSSOVER_HZ, true);
        Self {
            low: [[lp; 2]; CHANNELS],
            high: [[hp; 2]; CHANNELS],
        }
    }

    /// Starts again from silence (a seek: what came before is not continued).
    pub fn reset(&mut self) {
        for ch in self.low.iter_mut().chain(self.high.iter_mut()) {
            for s in ch {
                s.z = [0.0; 2];
            }
        }
    }

    /// The low and the high band of one frame.
    pub fn split(&mut self, frame: [f32; CHANNELS]) -> ([f32; CHANNELS], [f32; CHANNELS]) {
        let mut low = [0.0; CHANNELS];
        let mut high = [0.0; CHANNELS];
        for c in 0..CHANNELS {
            let x = f64::from(frame[c]);
            let [l1, l2] = &mut self.low[c];
            low[c] = l2.run(l1.run(x)) as f32;
            let [h1, h2] = &mut self.high[c];
            // Fourth order: the two bands are in phase at every frequency, so they add up flat (no inversion needed).
            high[c] = h2.run(h1.run(x)) as f32;
        }
        (low, high)
    }

    /// Both bands at full gain, added up: the all-pass the crossover is when nothing is being faded.
    pub fn pass(&mut self, frame: [f32; CHANNELS]) -> [f32; CHANNELS] {
        let (l, h) = self.split(frame);
        [l[0] + h[0], l[1] + h[1]]
    }
}

/// A lookahead peak limiter for stereo that keeps every sample at or under [`CEILING`]. Each frame comes out
/// `lookahead` frames after it went in; the gain needed for a peak is reached gradually over the lookahead, so it
/// never clicks, and it comes back over about `RELEASE_MS`.
#[derive(Debug, Clone)]
pub struct Limiter {
    lookahead: usize,
    delay: VecDeque<[f32; CHANNELS]>,
    /// The gains each frame of the last `lookahead + 1` needs, as a queue of increasing values with the frame number
    /// they belong to (the front is the smallest: a sliding minimum).
    needs: VecDeque<(u64, f32)>,
    /// The sliding minimum for the last `lookahead + 1` frames, and their sum (the moving average).
    held: VecDeque<f32>,
    held_sum: f64,
    /// In double precision: near 1 a single-precision release step would be smaller than the gap between two values
    /// and the gain would stop short of 1.
    gain: f64,
    release: f64,
    count: u64,
}

impl Limiter {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        let lookahead = ((f64::from(rate) * LOOKAHEAD_MS / 1000.0).round() as usize).max(1);
        Self {
            lookahead,
            delay: VecDeque::with_capacity(lookahead + 1),
            needs: VecDeque::new(),
            held: std::iter::repeat_n(1.0, lookahead + 1).collect(),
            held_sum: (lookahead + 1) as f64,
            gain: 1.0,
            release: 1.0 - (-1.0 / (f64::from(rate) * RELEASE_MS / 1000.0)).exp(),
            count: 0,
        }
    }

    /// How many frames it holds back.
    #[must_use]
    pub fn lookahead(&self) -> usize {
        self.lookahead
    }

    /// Takes a frame in and gives back the frame from `lookahead` frames ago, limited (`None` until it is that full).
    pub fn push(&mut self, frame: [f32; CHANNELS]) -> Option<[f32; CHANNELS]> {
        let peak = frame
            .iter()
            .map(|v| if v.is_finite() { v.abs() } else { 0.0 })
            .fold(0.0f32, f32::max);
        let need = if peak > CEILING { CEILING / peak } else { 1.0 };
        while self.needs.back().is_some_and(|(_, g)| *g >= need) {
            self.needs.pop_back();
        }
        self.needs.push_back((self.count, need));
        let oldest = self.count.saturating_sub(self.lookahead as u64);
        while self.needs.front().is_some_and(|(n, _)| *n < oldest) {
            self.needs.pop_front();
        }
        let hold = self.needs.front().map_or(1.0, |(_, g)| *g);
        self.held_sum += f64::from(hold) - f64::from(self.held.pop_front().unwrap_or(1.0));
        self.held.push_back(hold);
        let average = (self.held_sum / self.held.len() as f64).min(1.0);
        self.gain = if average < self.gain {
            average
        } else {
            self.gain + (average - self.gain) * self.release
        };
        self.count += 1;
        self.delay
            .push_back(frame.map(|v| if v.is_finite() { v } else { 0.0 }));
        if self.delay.len() <= self.lookahead {
            return None;
        }
        let out = self.delay.pop_front()?;
        // The average is a little imprecise in floating point; the ceiling is a promise.
        let gain = self.gain as f32;
        Some(out.map(|v| (v * gain).clamp(-CEILING, CEILING)))
    }

    /// Nothing it holds needs limiting and it has let go: what it holds can be played as it is, and it can be left.
    #[must_use]
    pub fn settled(&self) -> bool {
        self.gain >= 0.9999 && self.needs.iter().all(|(_, g)| *g >= 1.0)
    }

    /// Hands out what it still holds, as it is (only after `settled`, or at the very end of the audio).
    pub fn drain(&mut self) -> impl Iterator<Item = [f32; CHANNELS]> + '_ {
        let gain = self.gain as f32;
        self.delay
            .drain(..)
            .map(move |f| f.map(|v| (v * gain).clamp(-CEILING, CEILING)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::VERSION;

    const RATE: u32 = 48_000;

    /// A song of `secs` seconds with a steady beat at `bpm` from `first_beat_ms`, sound from `start` to `end` (ms), an
    /// outro from `outro` and an intro to `intro`.
    fn song(secs: u64, bpm: f64, first_beat_ms: f64, confidence: f32) -> TrackAnalysis {
        let duration_ms = secs * 1000;
        let step = 60_000.0 / bpm;
        let beats_ms = (0..10_000)
            .map(|k| (first_beat_ms + f64::from(k) * step).round())
            .take_while(|t| *t < (duration_ms - 500) as f64)
            .map(|t| t as u32)
            .collect();
        TrackAnalysis {
            version: VERSION,
            duration_ms,
            loudness_lufs: Some(-14.0),
            true_peak_dbtp: Some(-1.0),
            audible_start_ms: 200,
            audible_end_ms: duration_ms - 400,
            intro_end_ms: 4_000,
            outro_start_ms: duration_ms - 8_000,
            starts_abruptly: false,
            ends_abruptly: false,
            shape: Vec::new(),
            beats: Some(Beats {
                bpm: bpm as f32,
                confidence,
                beats_ms,
            }),
        }
    }

    fn mix(t: Transition) -> MixPlan {
        match t {
            Transition::Mix(p) => p,
            Transition::Gapless => panic!("expected a mix"),
        }
    }

    #[test]
    fn close_tempos_are_beat_matched_on_the_beat() {
        let a = song(200, 124.0, 300.0, 0.6);
        let b = song(180, 128.0, 1_200.0, 0.6);
        let p = mix(plan(&a, &b));
        let MixKind::Beats(n) = p.kind else {
            panic!("{p:?}")
        };
        // The outro is 7.6 s: 16 beats of 128 BPM (7.5 s) fit, 32 do not.
        assert_eq!(n, 16);
        assert!((p.rate - 128.0 / 124.0).abs() < 1e-3, "{}", p.rate);
        assert_eq!(p.in_from_ms, 200.0);
        // The second song's first beat comes 1 s after it starts; meanwhile the first song plays 1 s * rate.
        let step_a = 60_000.0 / 124.0;
        let first_beat_out = p.out_at_ms + 1_000.0 * p.rate;
        let k = (first_beat_out - 300.0) / step_a;
        assert!((k - k.round()).abs() < 0.01, "lands {k} beats in");
        // The overlap: the lead and 16 beats at 128 BPM.
        assert!((p.length_ms - (1_000.0 + 16.0 * 60_000.0 / 128.0)).abs() < 1.0);
        // The tempo moves over the 8 beats before.
        assert!((p.out_at_ms - p.ramp_from_ms - 8.0 * step_a).abs() < 1.0);
        // It ends on the last beat inside the sound.
        let end_song = p.out_at_ms + p.length_ms * p.rate;
        assert!(end_song <= a.audible_end_ms as f64 + 1.0);
    }

    #[test]
    fn half_and_double_time_are_matched_too() {
        let a = song(200, 140.0, 300.0, 0.6);
        let b = song(200, 72.0, 500.0, 0.6);
        let p = mix(plan(&a, &b));
        assert!(matches!(p.kind, MixKind::Beats(_)));
        assert!((p.rate - 144.0 / 140.0).abs() < 1e-3, "{}", p.rate);
    }

    #[test]
    fn a_long_outro_gets_32_beats_and_a_short_one_8() {
        let mut a = song(240, 120.0, 0.0, 0.6);
        let b = song(240, 120.0, 200.0, 0.6);
        a.outro_start_ms = a.audible_end_ms - 30_000;
        assert_eq!(mix(plan(&a, &b)).kind, MixKind::Beats(32));
        let (mut a, mut b) = (a, b);
        a.outro_start_ms = a.audible_end_ms;
        b.intro_end_ms = b.audible_start_ms;
        let p = mix(plan(&a, &b));
        assert_eq!(p.kind, MixKind::Beats(8));
        assert_eq!(p.rate, 1.0);
        assert_eq!(p.ramp_from_ms, p.out_at_ms, "the same tempo needs no ramp");
    }

    #[test]
    fn far_apart_tempos_unclear_beats_and_no_beats_get_an_outro_mix() {
        let a = song(200, 100.0, 300.0, 0.6);
        for b in [
            song(200, 120.0, 300.0, 0.6),
            song(200, 101.0, 300.0, 0.1),
            TrackAnalysis {
                beats: None,
                ..song(200, 100.0, 300.0, 0.6)
            },
        ] {
            let p = mix(plan(&a, &b));
            assert_eq!(p.kind, MixKind::Outro);
            assert_eq!(p.rate, 1.0);
            // The outro is 7.6 s and the intro 3.8 s: 7.6 s, ending where the first song's sound ends.
            assert_eq!(p.length_ms, 7_600.0);
            assert_eq!(p.out_at_ms + p.length_ms, a.audible_end_ms as f64);
        }
    }

    #[test]
    fn outro_mixes_stay_within_3_and_12_seconds_and_a_third_of_a_song() {
        let mut a = song(200, 100.0, 300.0, 0.0);
        let mut b = song(200, 100.0, 300.0, 0.0);
        a.outro_start_ms = a.audible_end_ms - 40_000;
        assert_eq!(mix(plan(&a, &b)).length_ms, 12_000.0);
        a.outro_start_ms = a.audible_end_ms;
        b.intro_end_ms = b.audible_start_ms;
        assert_eq!(mix(plan(&a, &b)).length_ms, 3_000.0);
    }

    #[test]
    fn songs_that_run_on_and_short_songs_are_gapless() {
        let mut a = song(200, 120.0, 0.0, 0.9);
        let mut b = song(200, 120.0, 0.0, 0.9);
        a.ends_abruptly = true;
        b.starts_abruptly = true;
        a.audible_end_ms = a.duration_ms - 100;
        b.audible_start_ms = 50;
        assert_eq!(plan(&a, &b), Transition::Gapless);
        // Silence after the abrupt end: not an album that runs on.
        a.audible_end_ms = a.duration_ms - 2_000;
        assert_ne!(plan(&a, &b), Transition::Gapless);
        let short = song(15, 120.0, 0.0, 0.9);
        assert_eq!(plan(&short, &b), Transition::Gapless);
        assert_eq!(plan(&b, &short), Transition::Gapless);
    }

    #[test]
    fn unsteady_beats_are_not_matched() {
        let a = song(200, 120.0, 0.0, 0.9);
        let mut b = song(200, 122.0, 300.0, 0.9);
        if let Some(beats) = &mut b.beats {
            for (k, t) in beats.beats_ms.iter_mut().enumerate() {
                *t += if k % 2 == 0 { 0 } else { 70 };
            }
        }
        assert_eq!(mix(plan(&a, &b)).kind, MixKind::Outro);
    }

    #[test]
    fn the_gains_cross_with_equal_power_and_the_bass_swaps_in_the_middle() {
        for kind in [MixKind::Beats(16), MixKind::Outro] {
            for i in 0..=100 {
                let t = f64::from(i) / 100.0;
                let (ho, hi, lo, li) = gains(t, kind);
                assert!((ho * ho + hi * hi - 1.0).abs() < 1e-5);
                if t <= BASS_SWAP.0 {
                    assert_eq!((lo, li), (1.0, 0.0), "{t}");
                }
                if t >= BASS_SWAP.1 {
                    assert!(lo.abs() < 1e-6 && (li - 1.0).abs() < 1e-6, "{t}");
                }
                match kind {
                    MixKind::Beats(_) => assert!((lo + li - 1.0).abs() < 1e-5),
                    MixKind::Outro => assert!((lo * lo + li * li - 1.0).abs() < 1e-5),
                }
            }
        }
    }

    fn sine(hz: f64, frames: usize) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|i| {
                let v = (2.0 * PI * hz * i as f64 / f64::from(RATE)).sin() as f32 * 0.5;
                [v, -v]
            })
            .collect()
    }

    fn rms(frames: &[[f32; 2]]) -> f64 {
        (frames.iter().map(|f| f64::from(f[0]).powi(2)).sum::<f64>() / frames.len() as f64).sqrt()
    }

    #[test]
    fn the_crossover_splits_at_180_hz_and_adds_up_flat() {
        let frames = RATE as usize;
        for hz in [40.0, 180.0, 1_000.0, 5_000.0] {
            let mut x = Crossover::new(RATE);
            let input = sine(hz, frames);
            let (mut low, mut high, mut sum) = (Vec::new(), Vec::new(), Vec::new());
            for f in &input {
                let (l, h) = x.split(*f);
                low.push(l);
                high.push(h);
                sum.push([l[0] + h[0], l[1] + h[1]]);
            }
            let settled = frames / 2..;
            let db = |v: &[[f32; 2]]| 20.0 * (rms(v) / rms(&input[settled.clone()])).log10();
            let (l, h, s) = (
                db(&low[settled.clone()]),
                db(&high[settled.clone()]),
                db(&sum[settled.clone()]),
            );
            assert!(s.abs() < 0.01, "{hz} Hz: the bands add up to {s} dB");
            match hz {
                40.0 => assert!(l > -0.1 && h < -25.0, "{hz}: {l} {h}"),
                180.0 => assert!((l + 6.02).abs() < 0.1 && (h + 6.02).abs() < 0.1, "{l} {h}"),
                1_000.0 => assert!(h > -0.05 && l < -55.0, "{hz}: {l} {h}"),
                _ => assert!(h > -0.01 && l < -80.0, "{hz}: {l} {h}"),
            }
        }
    }

    #[test]
    fn the_limiter_holds_the_ceiling_without_clicks_or_delay_beyond_its_lookahead() {
        let mut lim = Limiter::new(RATE);
        // 0.5 s at 0.5, then 0.5 s at 1.6 (4 dB over), then 1.5 s at 0.5 again.
        let mut input = sine(500.0, RATE as usize / 2);
        input.extend(
            sine(500.0, RATE as usize / 2)
                .iter()
                .map(|f| f.map(|v| v * 3.2)),
        );
        input.extend(sine(500.0, RATE as usize * 3 / 2));
        let mut out: Vec<[f32; 2]> = input.iter().filter_map(|f| lim.push(*f)).collect();
        out.extend(lim.drain());
        assert_eq!(out.len(), input.len(), "nothing lost or added");
        let la = lim.lookahead();
        assert_eq!(la, 240);
        let peak = out.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= CEILING, "{peak}");
        // Quiet parts pass untouched before the loud part (beyond the lookahead) and after the release.
        let first = RATE as usize / 2 - la - 1;
        assert!(
            out[..first]
                .iter()
                .zip(&input)
                .all(|(o, i)| o.iter().zip(i).all(|(a, b)| a.to_bits() == b.to_bits())),
            "bit for bit"
        );
        // A second after the loud part, ten release time constants: back to unity.
        let late = 2 * RATE as usize;
        let ratio = rms(&out[late..]) / rms(&input[late..]);
        assert!((ratio - 1.0).abs() < 0.001, "released to {ratio}");
        // The gain changes smoothly: no step between two frames bigger than the signal's own.
        let worst = out
            .windows(2)
            .zip(input.windows(2))
            .map(|(o, i)| (o[1][0] - o[0][0]).abs() - 3.2 * (i[1][0] - i[0][0]).abs())
            .fold(f32::MIN, f32::max);
        assert!(worst < 0.01, "a jump of {worst}");
    }

    #[test]
    fn the_limiter_settles_once_nothing_needs_it_and_ignores_bad_samples() {
        let mut lim = Limiter::new(RATE);
        assert!(lim.settled());
        lim.push([2.0, 0.0]);
        assert!(!lim.settled());
        for _ in 0..RATE {
            lim.push([0.1, 0.1]);
        }
        assert!(lim.settled());
        let mut lim = Limiter::new(RATE);
        let out: Vec<_> = (0..300)
            .filter_map(|_| lim.push([f32::NAN, f32::INFINITY]))
            .collect();
        assert!(out.iter().flatten().all(|v| *v == 0.0));
    }
}
