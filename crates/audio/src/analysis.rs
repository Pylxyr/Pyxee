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

use crate::AudioError;
use crate::decode::SampleSource;
use ebur128::{EbuR128, Mode};
use serde::{Deserialize, Serialize};

/// Bumped when the measurements change, so results kept on disk by an older version are measured again.
pub const VERSION: u32 = 2;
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
        })
    }

    fn push(&mut self, samples: &[f32]) -> Result<(), AudioError> {
        self.meter.add_frames_f32(samples).map_err(meter_err)?;
        for frame in samples.chunks_exact(self.channels) {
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
