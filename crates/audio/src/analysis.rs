//! Measures a whole song once: how loud it is (integrated loudness and true peak, ITU-R BS.1770 / EBU R128, through the
//! `ebur128` crate, a Rust port of libebur128) and where its sound begins, settles, starts to fall away and ends.
//!
//! The levels are read from a mean-square envelope in 50 ms steps. A song's *body level* is the 75th percentile of its
//! one-second levels, so a quiet verse or a long fade does not pull it down. From that:
//!
//! * audible start and end: the first and last step above silence (-60 dBFS, or 45 dB under the body when that is higher),
//! * intro end: the first one-second stretch within 6 dB of the body,
//! * outro start: the end of the last such stretch (where the level falls away for good),
//! * abrupt start or end: the first or last 200 ms of sound are already (or still) near the body level.
//!
//! The same envelope, cut into [`SHAPE_BINS`] equal stretches, is the song's *shape*: what the seek line draws.
//!
//! The song's tempo and beats (for automix) come from a second reading of the same audio, in three steps:
//!
//! 1. *Onset strength*, 100 times a second: the log-filtered spectral flux (Böck, Krebs and Schedl, 2012), the sum of
//!    every rise in level over quarter-octave bands from 30 Hz to 16 kHz, of 46 ms Hann-windowed frames.
//! 2. *Tempo*: the autocorrelation of that onset strength, over the periods of 60 to 200 BPM, with each period's
//!    multiples added in (so the pulse that the whole bar agrees with wins), weighted by a log-Gaussian preference
//!    for 120 BPM, one octave wide (Ellis, 2007), and refined between lags by a parabola.
//! 3. *Beats*: dynamic programming (Ellis, 2007): the beat times that together have the most onset strength while
//!    each gap stays close to that period, with a penalty of 100 times the squared log of the ratio.
//!
//! How sure it is ([`Beats::confidence`]) is the normalised autocorrelation at the beat period ("pulse clarity",
//! Lartillot, Eerola, Toiviainen and Fornari, 2008): near 1 for a click track, near 0 for a song without a steady pulse.

use crate::AudioError;
use crate::decode::SampleSource;
use ebur128::{EbuR128, Mode};
use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Bumped when the measurements change, so results kept on disk by an older version are measured again.
pub const VERSION: u32 = 3;
/// Envelope steps per second.
const STEPS_PER_SEC: u32 = 20;
/// One second of steps: the window of the "settled" level.
const WINDOW: usize = STEPS_PER_SEC as usize;
/// The steps that decide whether a start or an end is abrupt (200 ms).
const EDGE: usize = 4;
/// Below this a step is silence whatever the song is like (dBFS, RMS).
const SILENCE_DB: f32 = -60.0;
/// A step this far under the body level is silence too (a noise floor under a loud song).
const SILENCE_UNDER_BODY_DB: f32 = 45.0;
/// A one-second stretch within this of the body level counts as the song being "in".
const BODY_MARGIN_DB: f32 = 6.0;
/// A start or end within this of the body level is abrupt.
const ABRUPT_MARGIN_DB: f32 = 9.0;
/// How many stretches a song's shape has (fewer only for a song shorter than that many steps).
pub const SHAPE_BINS: usize = 160;
/// The range of a shape: its loudest stretch is 255, and one this far below it (or further) is 0.
const SHAPE_RANGE_DB: f32 = 30.0;
/// The longest song measured (an hour-long mix is not a song, and is not buffered whole anyway).
const MAX_SECS: u64 = 45 * 60;
/// Onset-strength frames per second.
const ONSET_RATE: f64 = 100.0;
/// The length of a frame of the onset reading (rounded to a power of two in samples).
const ONSET_WINDOW_SECS: f64 = 0.046;
/// The bands of the onset reading: quarter octaves from here up.
const ONSET_LOW_HZ: f64 = 30.0;
const ONSET_HIGH_HZ: f64 = 16_000.0;
const ONSET_BANDS_PER_OCTAVE: f64 = 4.0;
/// Band levels are compressed as `ln(1 + ONSET_COMPRESSION * amplitude)`.
const ONSET_COMPRESSION: f32 = 1000.0;
/// Where in its frame an onset makes the flux peak, as a share of the frame: with a Hann window a sound that starts
/// adds the most level from one frame to the next when it is three quarters of the way in (checked with clicks in
/// the tests).
const ONSET_LAG_SHARE: f64 = 0.75;
/// The slowest and fastest tempo looked for.
pub const BPM_MIN: f64 = 60.0;
pub const BPM_MAX: f64 = 200.0;
/// The tempo preferred when two are as likely (half and double time), and how fast that preference falls off, in
/// octaves (Ellis, 2007, uses 120 BPM and 1.4 octaves; one octave decides half and double time more firmly).
const PRIOR_BPM: f64 = 120.0;
const PRIOR_OCTAVES: f64 = 1.0;
/// How many multiples of a period are added to its autocorrelation.
const HARMONICS: usize = 4;
/// How strongly the beat tracker keeps gaps at the period (Ellis's "tightness").
const TIGHTNESS: f64 = 100.0;
/// Below this standard deviation the onset strength does not move enough to have a pulse: a steady tone reads 0.005,
/// white noise 1 and a drum pattern about 7 (in the tests).
const MIN_ONSET_SPREAD: f64 = 0.1;
/// A song needs this much sound for a tempo to be read.
const MIN_BEAT_SECS: f64 = 8.0;

/// What one pass over a song found. Times are milliseconds from the start of the song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackAnalysis {
    pub version: u32,
    pub duration_ms: u64,
    /// Integrated loudness (LUFS). `None` for silence.
    pub loudness_lufs: Option<f32>,
    /// True peak (dBTP, 4x oversampled). `None` for silence.
    pub true_peak_dbtp: Option<f32>,
    pub audible_start_ms: u64,
    pub audible_end_ms: u64,
    pub intro_end_ms: u64,
    pub outro_start_ms: u64,
    pub starts_abruptly: bool,
    pub ends_abruptly: bool,
    /// The level of each equal stretch of the song, first to last: 255 the loudest, 0 for `SHAPE_RANGE_DB` or more
    /// below it. Empty only for an empty source.
    pub shape: Vec<u8>,
    /// Tempo and beats. `None` for a song too short or too quiet to have them.
    #[serde(default)]
    pub beats: Option<Beats>,
}

/// A song's tempo and where its beats fall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beats {
    /// Beats per minute, `BPM_MIN..=BPM_MAX`, from a straight line through all the beats.
    pub bpm: f32,
    /// 0 to 1: how clearly the song has a steady pulse (see the module notes).
    pub confidence: f32,
    /// Each beat, milliseconds from the start of the song, in order.
    pub beats_ms: Vec<u32>,
}

fn db(mean_square: f32) -> f32 {
    10.0 * mean_square.max(1e-12).log10()
}

fn meter_err(e: ebur128::Error) -> AudioError {
    AudioError::Decode(format!("loudness meter: {e}"))
}

/// Collects the envelope and feeds the loudness meter, block by block.
struct Collector {
    channels: usize,
    rate: u32,
    meter: EbuR128,
    step_frames: usize,
    in_step: usize,
    sum: f64,
    envelope: Vec<f32>,
    frames: u64,
    onsets: Onsets,
}

impl Collector {
    fn new(channels: usize, rate: u32) -> Result<Self, AudioError> {
        let meter =
            EbuR128::new(channels as u32, rate, Mode::I | Mode::TRUE_PEAK).map_err(meter_err)?;
        Ok(Self {
            channels,
            rate,
            meter,
            step_frames: (rate / STEPS_PER_SEC).max(1) as usize,
            in_step: 0,
            sum: 0.0,
            envelope: Vec::new(),
            frames: 0,
            onsets: Onsets::new(rate),
        })
    }

    fn push(&mut self, samples: &[f32]) -> Result<(), AudioError> {
        self.meter.add_frames_f32(samples).map_err(meter_err)?;
        for frame in samples.chunks_exact(self.channels) {
            self.onsets
                .push(frame.iter().sum::<f32>() / self.channels as f32);
            let power: f64 = frame
                .iter()
                .map(|s| f64::from(*s) * f64::from(*s))
                .sum::<f64>()
                / self.channels as f64;
            self.sum += if power.is_finite() { power } else { 0.0 };
            self.in_step += 1;
            self.frames += 1;
            if self.in_step == self.step_frames {
                self.close_step();
            }
        }
        Ok(())
    }

    fn close_step(&mut self) {
        if self.in_step > 0 {
            self.envelope.push((self.sum / self.in_step as f64) as f32);
        }
        self.sum = 0.0;
        self.in_step = 0;
    }

    fn finish(mut self) -> Result<TrackAnalysis, AudioError> {
        self.close_step();
        let loudness = self.meter.loudness_global().map_err(meter_err)?;
        let mut peak = 0.0f64;
        for c in 0..self.channels {
            peak = peak.max(self.meter.true_peak(c as u32).map_err(meter_err)?);
        }
        let duration_ms = self.frames * 1000 / u64::from(self.rate);
        let cues = Cues::read(&self.envelope);
        let ms = |step: usize| (step as u64 * 1000 / u64::from(STEPS_PER_SEC)).min(duration_ms);
        let beats = self.onsets.beats(ms(cues.start), ms(cues.end));
        Ok(TrackAnalysis {
            version: VERSION,
            duration_ms,
            loudness_lufs: (loudness.is_finite() && loudness > -69.0).then_some(loudness as f32),
            true_peak_dbtp: (peak > 0.0).then(|| (20.0 * peak.log10()) as f32),
            audible_start_ms: ms(cues.start),
            audible_end_ms: ms(cues.end),
            intro_end_ms: ms(cues.intro_end),
            outro_start_ms: ms(cues.outro_start),
            starts_abruptly: cues.starts_abruptly,
            ends_abruptly: cues.ends_abruptly,
            shape: shape(&self.envelope),
            beats,
        })
    }
}

/// The cue points of an envelope, in steps (`end` and `outro_start` are exclusive).
#[derive(Debug, Default, PartialEq)]
struct Cues {
    start: usize,
    end: usize,
    intro_end: usize,
    outro_start: usize,
    starts_abruptly: bool,
    ends_abruptly: bool,
}

fn mean(of: &[f32]) -> f32 {
    if of.is_empty() {
        return 0.0;
    }
    of.iter().sum::<f32>() / of.len() as f32
}

impl Cues {
    fn read(envelope: &[f32]) -> Self {
        let silent = Self {
            end: envelope.len(),
            outro_start: envelope.len(),
            ..Self::default()
        };
        if envelope.is_empty() {
            return silent;
        }
        let mut seconds: Vec<f32> = envelope
            .chunks(WINDOW)
            .map(|w| db(mean(w)))
            .filter(|l| *l > SILENCE_DB)
            .collect();
        if seconds.is_empty() {
            return silent;
        }
        seconds.sort_by(f32::total_cmp);
        let body = seconds[(seconds.len() - 1) * 3 / 4];
        let floor = SILENCE_DB.max(body - SILENCE_UNDER_BODY_DB);
        let heard = |m: &f32| db(*m) > floor;
        let Some(start) = envelope.iter().position(heard) else {
            return silent;
        };
        let end = envelope
            .iter()
            .rposition(heard)
            .map_or(envelope.len(), |i| i + 1);
        let in_body = |w: &[f32]| db(mean(w)) >= body - BODY_MARGIN_DB;
        let intro_end = (start..end)
            .find(|&i| in_body(&envelope[i..(i + WINDOW).min(end)]))
            .unwrap_or(start);
        let outro_start = (start..end)
            .rev()
            .find(|&i| in_body(&envelope[i.saturating_sub(WINDOW - 1).max(start)..=i]))
            .map_or(end, |i| i + 1);
        let near = body - ABRUPT_MARGIN_DB;
        Self {
            start,
            end,
            intro_end,
            outro_start,
            starts_abruptly: db(mean(&envelope[start..(start + EDGE).min(end)])) >= near,
            ends_abruptly: db(mean(&envelope[end.saturating_sub(EDGE).max(start)..end])) >= near,
        }
    }
}

/// Reads the onset strength of a song as it goes by (see the module notes), one mono sample at a time.
struct Onsets {
    rate: u32,
    size: usize,
    hop: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// Turns a bin's magnitude into the amplitude of a sine at that bin.
    scale: f32,
    /// Samples not yet used up by a frame.
    pending: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// The bins of each band, `start..end`.
    bands: Vec<(usize, usize)>,
    previous: Vec<f32>,
    current: Vec<f32>,
    /// One value per frame, the first frame's being 0.
    flux: Vec<f32>,
}

impl Onsets {
    fn new(rate: u32) -> Self {
        let size = 1usize
            << (f64::from(rate) * ONSET_WINDOW_SECS)
                .log2()
                .round()
                .max(6.0) as u32;
        let hop = ((f64::from(rate) / ONSET_RATE).round() as usize).max(1);
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        let window: Vec<f32> = (0..size)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / size as f64).cos()) as f32)
            .collect();
        let scale = 2.0 / window.iter().sum::<f32>();
        let bin_hz = f64::from(rate) / size as f64;
        let top = ONSET_HIGH_HZ.min(f64::from(rate) * 0.45);
        let mut bands = Vec::new();
        let mut low = ONSET_LOW_HZ;
        let mut last_end = 0;
        while low < top {
            let high = (low * 2f64.powf(1.0 / ONSET_BANDS_PER_OCTAVE)).min(top);
            let start = ((low / bin_hz).ceil() as usize).max(last_end).max(1);
            let end = ((high / bin_hz).ceil() as usize).min(size / 2);
            // Low bands narrower than a bin are joined to the next one.
            if end > start {
                bands.push((start, end));
                last_end = end;
            }
            low = high;
        }
        Self {
            rate,
            size,
            hop,
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            scale,
            pending: Vec::with_capacity(size + hop),
            previous: vec![0.0; bands.len()],
            current: vec![0.0; bands.len()],
            bands,
            flux: Vec::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.pending
            .push(if sample.is_finite() { sample } else { 0.0 });
        if self.pending.len() == self.size {
            self.frame();
            self.pending.drain(..self.hop);
        }
    }

    fn frame(&mut self) {
        for ((i, s), w) in self.input.iter_mut().zip(&self.pending).zip(&self.window) {
            *i = s * w;
        }
        if self
            .fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)
            .is_err()
        {
            self.flux.push(0.0);
            return;
        }
        for (level, &(start, end)) in self.current.iter_mut().zip(&self.bands) {
            let sum: f32 = self.spectrum[start..end].iter().map(|c| c.norm()).sum();
            let amplitude = sum / (end - start) as f32 * self.scale;
            *level = (ONSET_COMPRESSION * amplitude).ln_1p();
        }
        let rise = if self.flux.is_empty() {
            0.0
        } else {
            self.current
                .iter()
                .zip(&self.previous)
                .map(|(now, before)| (now - before).max(0.0))
                .sum()
        };
        self.flux.push(rise);
        std::mem::swap(&mut self.current, &mut self.previous);
    }

    /// Frames per second, exactly (the hop is a whole number of samples).
    fn fps(&self) -> f64 {
        f64::from(self.rate) / self.hop as f64
    }

    /// When (seconds from the start of the song) the onset that peaks in frame `t` began.
    fn secs_of(&self, t: f64) -> f64 {
        (t * self.hop as f64 + ONSET_LAG_SHARE * self.size as f64) / f64::from(self.rate)
    }

    /// The tempo and beats of the sound between `from_ms` and `to_ms`.
    fn beats(&self, from_ms: u64, to_ms: u64) -> Option<Beats> {
        let fps = self.fps();
        let frame_of = |ms: u64| {
            ((ms as f64 / 1000.0 * f64::from(self.rate) - ONSET_LAG_SHARE * self.size as f64)
                / self.hop as f64)
                .max(0.0) as usize
        };
        let from = frame_of(from_ms).min(self.flux.len());
        let to = (frame_of(to_ms) + 1).min(self.flux.len());
        if to < from || ((to - from) as f64) < MIN_BEAT_SECS * fps {
            return None;
        }
        let strength = normalise(&self.flux[from..to], fps.round() as usize)?;
        let (period, clarity) = tempo(&strength, fps)?;
        let frames = track(&strength, period);
        if frames.len() < 4 {
            return None;
        }
        let beats_ms: Vec<u32> = frames
            .iter()
            .map(|&t| (self.secs_of((t + from) as f64) * 1000.0).round() as u32)
            .collect();
        let (_, step_ms) = line(&beats_ms);
        let bpm = (60_000.0 / step_ms).clamp(BPM_MIN, BPM_MAX);
        Some(Beats {
            bpm: bpm as f32,
            confidence: clarity.clamp(0.0, 1.0) as f32,
            beats_ms,
        })
    }
}

/// The onset strength with its slow movements taken out (a moving average of `window` frames, as a high-pass of about
/// 1 Hz) and scaled to a standard deviation of 1. `None` when it hardly moves (a steady sound).
fn normalise(flux: &[f32], window: usize) -> Option<Vec<f64>> {
    let n = flux.len();
    let mut prefix = Vec::with_capacity(n + 1);
    prefix.push(0.0f64);
    for v in flux {
        prefix.push(prefix[prefix.len() - 1] + f64::from(*v));
    }
    let half = window / 2;
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            f64::from(flux[i]) - (prefix[b] - prefix[a]) / (b - a) as f64
        })
        .collect();
    let deviation = (out.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    if deviation < MIN_ONSET_SPREAD || !deviation.is_finite() {
        return None;
    }
    for v in &mut out {
        *v /= deviation;
    }
    Some(out)
}

/// The beat period (frames, between whole frames) and how clear the pulse is at it (see the module notes).
fn tempo(strength: &[f64], fps: f64) -> Option<(f64, f64)> {
    let shortest = (60.0 / BPM_MAX * fps).floor().max(1.0) as usize;
    let longest = (60.0 / BPM_MIN * fps).ceil() as usize;
    let n = strength.len();
    let max_lag = (longest * HARMONICS).min(n.saturating_sub(1));
    if max_lag <= longest + 1 {
        return None;
    }
    let energy = strength.iter().map(|v| v * v).sum::<f64>() / n as f64;
    let acf: Vec<f64> = (0..=max_lag)
        .map(|lag| {
            let sum: f64 = strength[..n - lag]
                .iter()
                .zip(&strength[lag..])
                .map(|(a, b)| a * b)
                .sum();
            sum / (n - lag) as f64 / energy
        })
        .collect();
    let prior_lag = 60.0 / PRIOR_BPM * fps;
    let score = |lag: usize| -> f64 {
        let harmonics: f64 = (1..=HARMONICS)
            .filter(|k| k * lag <= max_lag)
            .map(|k| acf[k * lag] / k as f64)
            .sum();
        let octaves = (lag as f64 / prior_lag).log2() / PRIOR_OCTAVES;
        harmonics * (-0.5 * octaves * octaves).exp()
    };
    let scores: Vec<f64> = (0..=longest + 1)
        .map(|lag| if lag < shortest { f64::MIN } else { score(lag) })
        .collect();
    let best = (shortest..=longest).max_by(|a, b| scores[*a].total_cmp(&scores[*b]))?;
    if scores[best] <= 0.0 {
        return None;
    }
    // A parabola through the best lag and its neighbours finds the peak between whole frames.
    let shift = if best > shortest && best < longest {
        let (a, b, c) = (scores[best - 1], scores[best], scores[best + 1]);
        let curve = a - 2.0 * b + c;
        if curve < 0.0 {
            (0.5 * (a - c) / curve).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    } else {
        0.0
    };
    Some((best as f64 + shift, acf[best]))
}

/// Ellis's dynamic-programming beat tracker: the frames of the beats, in order.
fn track(strength: &[f64], period: f64) -> Vec<usize> {
    let n = strength.len();
    let near = (period / 2.0).round().max(1.0) as usize;
    let far = (period * 2.0).round() as usize;
    let mut score = vec![0.0f64; n];
    let mut back: Vec<Option<usize>> = vec![None; n];
    for t in 0..n {
        let mut best: Option<(f64, usize)> = None;
        if t >= near {
            let from = t.saturating_sub(far);
            for (prev, before) in score[from..=t - near].iter().enumerate() {
                let prev = from + prev;
                let gap = ((t - prev) as f64 / period).ln();
                let s = before - TIGHTNESS * gap * gap;
                if best.is_none_or(|(b, _)| s > b) {
                    best = Some((s, prev));
                }
            }
        }
        // A beat may also be the first one: nothing before it is worth following.
        match best {
            Some((s, prev)) if s > 0.0 => {
                score[t] = strength[t] + s;
                back[t] = Some(prev);
            }
            _ => score[t] = strength[t],
        }
    }
    // The last beat: the best-scoring frame of the last period.
    let last_from = n.saturating_sub(period.ceil() as usize);
    let Some(mut t) = (last_from..n).max_by(|a, b| score[*a].total_cmp(&score[*b])) else {
        return Vec::new();
    };
    let mut beats = vec![t];
    while let Some(prev) = back[t] {
        beats.push(prev);
        t = prev;
    }
    beats.reverse();
    beats
}

/// The straight line `beat(k) = a + k * b` closest (least squares) to the beat times; `(a, b)` in ms.
#[must_use]
pub fn line(beats_ms: &[u32]) -> (f64, f64) {
    if beats_ms.len() < 2 {
        return (beats_ms.first().map_or(0.0, |b| f64::from(*b)), 0.0);
    }
    let n = beats_ms.len() as f64;
    let mean_k = (n - 1.0) / 2.0;
    let mean_t = beats_ms.iter().map(|b| f64::from(*b)).sum::<f64>() / n;
    let (mut num, mut den) = (0.0, 0.0);
    for (k, b) in beats_ms.iter().enumerate() {
        let dk = k as f64 - mean_k;
        num += dk * (f64::from(*b) - mean_t);
        den += dk * dk;
    }
    let step = num / den;
    (mean_t - step * mean_k, step)
}

/// The shape of an envelope (see [`TrackAnalysis::shape`]).
fn shape(envelope: &[f32]) -> Vec<u8> {
    let bins = SHAPE_BINS.min(envelope.len());
    let levels: Vec<f32> = (0..bins)
        .map(|i| {
            db(mean(
                &envelope[i * envelope.len() / bins..(i + 1) * envelope.len() / bins],
            ))
        })
        .collect();
    let top = levels.iter().copied().fold(f32::MIN, f32::max);
    levels
        .iter()
        .map(|level| {
            if top <= SILENCE_DB {
                return 0;
            }
            (((level - top) / SHAPE_RANGE_DB + 1.0).clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect()
}

/// Reads `source` to its end and measures it. `keep_going` is asked now and then; `false` gives up (`Ok(None)`).
pub fn analyze(
    source: &mut dyn SampleSource,
    keep_going: &dyn Fn() -> bool,
) -> Result<Option<TrackAnalysis>, AudioError> {
    let channels = source.channels().max(1);
    let rate = source.sample_rate();
    if rate < u32::from(STEPS_PER_SEC as u16) {
        return Err(AudioError::Unsupported("unknown sample rate".into()));
    }
    let mut collector = Collector::new(channels, rate)?;
    let mut block = Vec::new();
    loop {
        if !keep_going() {
            return Ok(None);
        }
        block.clear();
        if !source.read(&mut block)? {
            break;
        }
        collector.push(&block)?;
        if collector.frames > MAX_SECS * u64::from(rate) {
            return Ok(None);
        }
    }
    collector.finish().map(Some)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const RATE: u32 = 48_000;

    /// A stereo source from samples in memory.
    pub(crate) struct Memory {
        pub samples: Vec<f32>,
        pub at: usize,
    }

    impl SampleSource for Memory {
        fn sample_rate(&self) -> u32 {
            RATE
        }
        fn channels(&self) -> usize {
            2
        }
        fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
            let take = (self.samples.len() - self.at).min(4096);
            out.extend_from_slice(&self.samples[self.at..self.at + take]);
            self.at += take;
            Ok(take > 0)
        }
    }

    /// A 1 kHz tone of `secs` seconds whose amplitude goes linearly from `from` to `to`.
    pub(crate) fn tone(secs: f32, from: f32, to: f32) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        (0..n)
            .flat_map(|i| {
                let a = from + (to - from) * i as f32 / n as f32;
                let v = (i as f32 * 1000.0 / RATE as f32 * std::f32::consts::TAU).sin() * a;
                [v, v]
            })
            .collect()
    }

    fn measure(samples: Vec<f32>) -> TrackAnalysis {
        analyze(&mut Memory { samples, at: 0 }, &|| true)
            .unwrap()
            .unwrap()
    }

    fn close(got: u64, want: u64, within: u64) {
        assert!(
            got.abs_diff(want) <= within,
            "got {got}, wanted {want} +/- {within}"
        );
    }

    #[test]
    fn a_steady_tone_reads_its_loudness_and_peak() {
        // BS.1770: a stereo 1 kHz sine of amplitude A reads 20 log10(A) LUFS (within the K-filter's 0.1 dB).
        let a = measure(tone(5.0, 0.1, 0.1));
        let lufs = a.loudness_lufs.unwrap();
        assert!((lufs - -20.0).abs() < 0.2, "{lufs}");
        let peak = a.true_peak_dbtp.unwrap();
        assert!((peak - -20.0).abs() < 0.2, "{peak}");
        assert_eq!(a.duration_ms, 5000);
        assert!(a.starts_abruptly && a.ends_abruptly);
        close(a.audible_start_ms, 0, 0);
        close(a.audible_end_ms, 5000, 50);
        close(a.outro_start_ms, 5000, 50);
    }

    #[test]
    fn silence_at_the_edges_a_fade_in_and_a_fade_out_are_found() {
        let mut s = vec![0.0; RATE as usize * 2]; // 1 s of silence
        s.extend(tone(4.0, 0.0, 0.3)); // 1 s to 5 s: fading in
        s.extend(tone(20.0, 0.3, 0.3)); // 5 s to 25 s: the body
        s.extend(tone(6.0, 0.3, 0.0)); // 25 s to 31 s: fading out
        s.extend(vec![0.0; RATE as usize * 4]); // 2 s of silence
        let a = measure(s);
        assert_eq!(a.duration_ms, 33_000);
        close(a.audible_start_ms, 1000, 150);
        close(a.audible_end_ms, 31_000, 150);
        // -6 dB is half the amplitude: halfway through each fade, give or take the one-second window.
        close(a.intro_end_ms, 2900, 700);
        close(a.outro_start_ms, 28_500, 800);
        assert!(!a.starts_abruptly && !a.ends_abruptly);
    }

    #[test]
    fn the_shape_follows_the_level_from_the_first_stretch_to_the_last() {
        // 4 s quiet (20 dB under the loud part), 8 s loud, 8 s silent.
        let mut s = tone(4.0, 0.03, 0.03);
        s.extend(tone(8.0, 0.3, 0.3));
        s.extend(vec![0.0; RATE as usize * 16]);
        let a = measure(s);
        assert_eq!(a.shape.len(), SHAPE_BINS);
        // 20 s in all, so 125 ms a stretch: 32 quiet, 64 loud, 64 silent.
        assert!(
            a.shape[..31].iter().all(|&v| v.abs_diff(85) <= 3),
            "{:?}",
            &a.shape[..32]
        );
        assert!(
            a.shape[33..95].iter().all(|&v| v >= 253),
            "{:?}",
            &a.shape[32..96]
        );
        assert!(
            a.shape[97..].iter().all(|&v| v == 0),
            "{:?}",
            &a.shape[96..]
        );
    }

    #[test]
    fn a_short_song_has_one_stretch_per_step_and_silence_is_flat() {
        assert_eq!(measure(tone(1.0, 0.1, 0.1)).shape.len(), 20);
        assert_eq!(measure(vec![0.0; RATE as usize * 2]).shape, vec![0; 20]);
        assert_eq!(measure(Vec::new()).shape, Vec::<u8>::new());
    }

    #[test]
    fn digital_silence_has_no_loudness_and_no_panic() {
        let a = measure(vec![0.0; RATE as usize * 4]);
        assert_eq!(a.loudness_lufs, None);
        assert_eq!(a.true_peak_dbtp, None);
        assert_eq!(a.audible_start_ms, 0);
    }

    /// A drum pattern: a kick (a decaying 55 Hz sine with a click) on every beat from `first` seconds on, and a softer
    /// hi-hat (decaying noise) on every half beat, under a quiet steady pad. The true beat times come with it.
    pub(crate) fn drums(bpm: f64, secs: f64, first: f64) -> (Vec<f32>, Vec<f64>) {
        let n = (secs * f64::from(RATE)) as usize;
        let period = 60.0 / bpm;
        let mut s = vec![0.0f32; n];
        let mut seed = 0x2545_f491_u32;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let mut beats = Vec::new();
        let mut k = 0;
        loop {
            let at = first + f64::from(k) * period / 2.0;
            let start = (at * f64::from(RATE)) as usize;
            if start >= n {
                break;
            }
            let on_beat = k % 2 == 0;
            if on_beat {
                beats.push(at);
            }
            let len = (0.25 * f64::from(RATE)) as usize;
            for i in 0..len.min(n - start) {
                let t = i as f32 / RATE as f32;
                let v = if on_beat {
                    0.6 * (-t * 18.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin()
                        + if i < 48 { 0.3 } else { 0.0 }
                } else {
                    0.12 * (-t * 60.0).exp() * noise()
                };
                s[start + i] += v;
            }
            k += 1;
        }
        for (i, v) in s.iter_mut().enumerate() {
            *v += 0.02 * (i as f32 * 220.0 / RATE as f32 * std::f32::consts::TAU).sin();
        }
        (s.iter().flat_map(|v| [*v, *v]).collect(), beats)
    }

    /// How many of the true beats (away from the first and last two) have a found beat within `within` seconds.
    fn share_found(found_ms: &[u32], truth: &[f64], within: f64) -> f64 {
        let inner = &truth[2..truth.len() - 2];
        let hit = inner
            .iter()
            .filter(|t| {
                found_ms
                    .iter()
                    .any(|f| (f64::from(*f) / 1000.0 - **t).abs() <= within)
            })
            .count();
        hit as f64 / inner.len() as f64
    }

    #[test]
    fn the_tempo_and_beats_of_a_drum_pattern_are_found() {
        for bpm in [96.0, 120.0, 128.0, 140.0] {
            let (s, truth) = drums(bpm, 40.0, 0.7);
            let b = measure(s).beats.expect("a steady pattern has beats");
            assert!(
                (f64::from(b.bpm) - bpm).abs() < 0.3,
                "{bpm}: read {}",
                b.bpm
            );
            assert!(b.confidence > 0.4, "{bpm}: confidence {}", b.confidence);
            let share = share_found(&b.beats_ms, &truth, 0.015);
            assert!(
                share > 0.97,
                "{bpm}: only {share} of the beats within 15 ms"
            );
            // No beat is found between two real ones.
            assert!(
                b.beats_ms.len() <= truth.len() + 1,
                "{bpm}: {} beats",
                b.beats_ms.len()
            );
        }
    }

    #[test]
    fn a_fast_pulse_reads_as_itself_or_its_half() {
        let (s, _) = drums(174.0, 40.0, 0.3);
        let bpm = f64::from(measure(s).beats.unwrap().bpm);
        assert!(
            (bpm - 174.0).abs() < 0.5 || (bpm - 87.0).abs() < 0.3,
            "read {bpm}"
        );
    }

    #[test]
    fn noise_has_no_clear_pulse_and_a_short_or_silent_song_has_no_beats() {
        let mut seed = 7u32;
        let noise: Vec<f32> = (0..RATE as usize * 30)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let v = (seed >> 8) as f32 / (1u32 << 24) as f32 * 0.4 - 0.2;
                [v, v]
            })
            .collect();
        if let Some(b) = measure(noise).beats {
            assert!(b.confidence < 0.2, "noise: confidence {}", b.confidence);
        }
        assert_eq!(measure(drums(120.0, 5.0, 0.1).0).beats, None, "too short");
        assert_eq!(
            measure(vec![0.0; RATE as usize * 20]).beats,
            None,
            "silence"
        );
        assert_eq!(measure(tone(20.0, 0.1, 0.1)).beats, None, "a steady tone");
    }

    #[test]
    fn a_line_through_beats_finds_their_step_and_start() {
        let (a, b) = line(&[1000, 1500, 2000, 2500]);
        assert!((a - 1000.0).abs() < 1e-9 && (b - 500.0).abs() < 1e-9);
        // Rounded to whole ms, the line still finds 468.75 ms between beats.
        let beats: Vec<u32> = (0..64)
            .map(|k| (250.0 + f64::from(k) * 468.75).round() as u32)
            .collect();
        let (a, b) = line(&beats);
        assert!(
            (b - 468.75).abs() < 0.01 && (a - 250.0).abs() < 0.5,
            "{a} {b}"
        );
        assert_eq!(line(&[7]), (7.0, 0.0));
        assert_eq!(line(&[]), (0.0, 0.0));
    }

    #[test]
    fn an_empty_source_and_a_cancelled_one() {
        let a = measure(Vec::new());
        assert_eq!(a.duration_ms, 0);
        let mut m = Memory {
            samples: tone(1.0, 0.1, 0.1),
            at: 0,
        };
        assert_eq!(analyze(&mut m, &|| false).unwrap(), None);
    }
}
