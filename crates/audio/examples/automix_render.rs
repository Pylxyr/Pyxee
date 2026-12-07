//! Renders automix transitions between made-up songs the way the player does (measured by `analysis::analyze`,
//! planned by `automix::plan`, played by `GaplessSource::fill_auto`), writes each as a WAV file to listen to, and
//! measures what can be measured:
//!
//! * the plan (gapless, beat-matched over how many beats and at what speed, or outro mix),
//! * where the beats of both songs land during the overlap, read from the sound. This uses a second render of the same
//!   transition (same measurements, so the same plan and the same bend) of the songs' drums alone: the first song's
//!   kick is then alone in the low band until the bass swap, and the second song's hats alone in the high band,
//! * where the bass is: the level of each song's bass note at 30, 50 and 70 % of the overlap (Hann-windowed Goertzel
//!   over 400 ms, so one note does not leak into the other's reading),
//! * the level through the overlap in 400 ms steps, against the second before it and the second after it, the highest
//!   peak in the overlap, the longest silence, and whether any audio was lost or repeated.
//!
//!   cargo run --release -p pyxee-audio --example `automix_render` -- [output folder]
//!
//! What this cannot say is whether a mix sounds good with real music: the songs here are a kick, hats, a bass note and a
//! pad. Listen to the files, and to real songs in the app, for that.

use pyxee_audio::AudioError;
use pyxee_audio::analysis::{self, TrackAnalysis};
use pyxee_audio::automix::{self, CEILING, Crossover, MixKind, Transition};
use pyxee_audio::decode::SampleSource;
use pyxee_audio::gapless::{Event, GaplessSource, PreparedTrack};
use std::f64::consts::TAU;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

const RATE: u32 = 48_000;
const FPS: f64 = RATE as f64;

struct Memory {
    samples: Arc<Vec<f32>>,
    at: usize,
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

/// What a made-up song has in it.
#[derive(Clone, Copy)]
struct Recipe {
    bpm: f64,
    secs: f64,
    first_beat: f64,
    /// A kick on every beat (55 Hz, nothing above the crossover).
    kick: bool,
    /// Hats on every beat (3 kHz, nothing below the crossover).
    hats: bool,
    /// A held bass note (Hz) and a held pad chord at 400/500/600 Hz.
    bass_hz: f64,
    pad: bool,
    /// Seconds over which it fades in and out (0: starts and ends at full level).
    fade_in: f64,
    fade_out: f64,
    level: f64,
}

struct Song {
    samples: Arc<Vec<f32>>,
    /// The same song's drums alone, for reading where the beats land.
    probe: Arc<Vec<f32>>,
    beats: Vec<f64>,
    analysis: Arc<TrackAnalysis>,
}

fn make(r: Recipe) -> Song {
    let (samples, beats) = synth(r);
    let (probe, _) = synth(Recipe {
        bass_hz: 0.0,
        pad: false,
        ..r
    });
    let mut src = Memory {
        samples: Arc::clone(&samples),
        at: 0,
    };
    let analysis = Arc::new(analysis::analyze(&mut src, &|| true).unwrap().unwrap());
    Song {
        samples,
        probe,
        beats,
        analysis,
    }
}

fn synth(r: Recipe) -> (Arc<Vec<f32>>, Vec<f64>) {
    let n = (r.secs * FPS) as usize;
    let mut mono = vec![0.0f64; n];
    let mut beats = Vec::new();
    let mut at = r.first_beat;
    while at < r.secs - 0.3 {
        beats.push(at);
        let start = (at * FPS).round() as usize;
        for (i, v) in mono[start..(start + RATE as usize / 3).min(n)]
            .iter_mut()
            .enumerate()
        {
            let t = i as f64 / FPS;
            if r.kick {
                *v += 0.5 * (t / 0.005).min(1.0) * (-t * 12.0).exp() * (TAU * 55.0 * t).sin();
            }
            if r.hats {
                *v += 0.3 * (t / 0.001).min(1.0) * (-t * 70.0).exp() * (TAU * 3_000.0 * t).sin();
            }
        }
        at += 60.0 / r.bpm;
    }
    for (i, v) in mono.iter_mut().enumerate() {
        let t = i as f64 / FPS;
        if r.bass_hz > 0.0 {
            *v += 0.15 * (TAU * r.bass_hz * t).sin();
        }
        if r.pad {
            *v += 0.04
                * [400.0, 500.0, 600.0]
                    .iter()
                    .map(|f| (TAU * f * t).sin())
                    .sum::<f64>();
        }
        let fade_in = if r.fade_in > 0.0 {
            (t / r.fade_in).min(1.0)
        } else {
            1.0
        };
        let fade_out = if r.fade_out > 0.0 {
            ((r.secs - t) / r.fade_out).min(1.0)
        } else {
            1.0
        };
        *v *= r.level * fade_in * fade_out;
    }
    (
        Arc::new(mono.iter().flat_map(|v| [*v as f32; 2]).collect::<Vec<_>>()),
        beats,
    )
}

fn prepared(id: u64, s: &Song, probe: bool) -> PreparedTrack {
    let src = Memory {
        samples: Arc::clone(if probe { &s.probe } else { &s.samples }),
        at: 0,
    };
    let mut t = PreparedTrack::new(id, Box::new(src), RATE).unwrap();
    t.set_analysis(Arc::clone(&s.analysis));
    t
}

fn render(a: &Song, b: &Song, probe: bool) -> (Vec<f32>, Vec<Event>) {
    let mut g = GaplessSource::new();
    g.push(prepared(1, a, probe));
    g.push(prepared(2, b, probe));
    let mut out = Vec::new();
    let mut buf = vec![0f32; 2 * 480];
    loop {
        let n = g.fill_auto(&mut buf, 0, true);
        out.extend_from_slice(&buf[..n]);
        if n < buf.len() {
            break;
        }
    }
    (out, g.drain_events())
}

/// The output frame where song frame `song` of track `id` (started at `started`) is heard, from the reported timing.
fn output_frame(events: &[Event], id: u64, started: f64, song: f64) -> f64 {
    let mut best = (started, 0.0, 1.0);
    for e in events {
        if let Event::Timing {
            id: i,
            at_frame,
            song_frame,
            rate,
        } = e
            && *i == id
            && (*song_frame as f64) <= song
        {
            best = (*at_frame as f64, *song_frame as f64, *rate);
        }
    }
    best.0 + (song - best.1) / best.2
}

fn envelopes(out: &[f32]) -> (Vec<f64>, Vec<f64>) {
    let mut x = Crossover::new(RATE);
    let k = 1.0 - (-1.0 / (0.001 * FPS)).exp();
    let (mut l, mut h) = (0.0, 0.0);
    out.as_chunks::<2>()
        .0
        .iter()
        .map(|f| {
            let (lo, hi) = x.split([f[0], f[1]]);
            l += (f64::from(lo[0]).abs() - l) * k;
            h += (f64::from(hi[0]).abs() - h) * k;
            (l, h)
        })
        .unzip()
}

fn onset(env: &[f64], expect: f64) -> f64 {
    let w = (0.04 * FPS) as usize;
    let c = expect.round() as usize;
    let (a, b) = (c.saturating_sub(w), (c + w).min(env.len()));
    let top = env[a..b].iter().copied().fold(0.0, f64::max);
    (a..b).find(|&i| env[i] >= top / 2.0).unwrap_or(c) as f64
}

/// The level of `hz` (dBFS of a sine) over 400 ms around `frame`, by Goertzel with a Hann window.
fn tone_db(out: &[f32], frame: usize, hz: f64) -> f64 {
    let n = RATE as usize * 2 / 5;
    let k = 2.0 * (TAU * hz / FPS).cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    for (i, f) in out[(frame - n / 2) * 2..(frame + n / 2) * 2]
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
    {
        let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
        let s0 = f64::from(f[0]) * w + k * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    // A Hann window sums to n/2, so a sine of amplitude A reads A * n / 4.
    let amplitude = 4.0 * (s1 * s1 + s2 * s2 - k * s1 * s2).max(1e-30).sqrt() / n as f64;
    20.0 * amplitude.log10()
}

fn rms_db(out: &[f32], from: usize, frames: usize) -> f64 {
    let w = &out[from * 2..(from + frames).min(out.len() / 2) * 2];
    10.0 * (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len().max(1) as f64)
        .max(1e-12)
        .log10()
}

fn longest_silence_ms(out: &[f32]) -> f64 {
    let (mut best, mut run) = (0usize, 0usize);
    for f in out.as_chunks::<2>().0 {
        run = if f[0].abs() < 0.001 { run + 1 } else { 0 };
        best = best.max(run);
    }
    best as f64 * 1000.0 / FPS
}

fn write_wav(path: &Path, stereo: &[f32]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(fs::File::create(path)?);
    let data = stereo.len() * 2;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data as u32).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&(data as u32).to_le_bytes())?;
    for s in stereo {
        f.write_all(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    Ok(())
}

fn report(
    name: &str,
    dir: &str,
    a: &Song,
    b: &Song,
    a_bass: f64,
    b_bass: f64,
) -> std::io::Result<()> {
    let (out, events) = render(a, b, false);
    write_wav(&Path::new(dir).join(format!("{name}.wav")), &out)?;
    let plan = automix::plan(&a.analysis, &b.analysis);
    let tempo = |s: &Song| {
        s.analysis.beats.as_ref().map_or("none".into(), |b| {
            format!("{:.2} BPM ({:.2})", b.bpm, b.confidence)
        })
    };
    println!("== {name}: {} into {}", tempo(a), tempo(b));
    let start = events
        .iter()
        .find_map(|e| match e {
            Event::Finished {
                id: 1, at_frame, ..
            } => Some(*at_frame as usize),
            _ => None,
        })
        .unwrap_or(0);
    let skipped = events
        .iter()
        .find_map(|e| match e {
            Event::Timing {
                id: 2,
                song_frame,
                rate,
                ..
            } if (*rate - 1.0).abs() < 1e-12 => Some(*song_frame as usize),
            _ => None,
        })
        .unwrap_or(0);
    let expected = start + b.samples.len() / 2 - skipped;
    println!(
        "   frames out {} | expected {} (first song to the mix point, then the second from where its sound begins): {}",
        out.len() / 2,
        expected,
        if out.len() / 2 == expected {
            "nothing lost or repeated"
        } else {
            "MISMATCH"
        }
    );
    println!(
        "   longest silence {:.1} ms",
        longest_silence_ms(&out[..out.len() - 2 * RATE as usize])
    );
    let Transition::Mix(p) = plan else {
        println!("   plan: gapless join at frame {start}");
        return Ok(());
    };
    println!(
        "   plan: {:?}, overlap {:.0} ms from {:.0} ms of the first song, second from {:.0} ms, speed {:.4}",
        p.kind, p.length_ms, p.out_at_ms, p.in_from_ms, p.rate
    );
    let len = (p.length_ms * FPS / 1000.0) as usize;
    let at = |share: f64| start + (len as f64 * share) as usize;
    let peak_of = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    println!(
        "   peak in the overlap {:.4} (ceiling {CEILING}); the songs' own peaks {:.4} and {:.4}",
        peak_of(&out[start * 2..(start + len) * 2]),
        peak_of(&a.samples),
        peak_of(&b.samples)
    );
    if let MixKind::Beats(_) = p.kind {
        let (probe, probe_events) = render(a, b, true);
        assert_eq!(probe_events, events, "the probe follows the same plan");
        let (low, high) = envelopes(&probe);
        let bias = |env: &[f64], at: &[f64]| {
            at.iter().map(|f| onset(env, *f) - f).sum::<f64>() / at.len() as f64
        };
        let b_out = |t: f64| start as f64 + t * FPS - skipped as f64;
        let a_solo: Vec<f64> = a.beats[10..20].iter().map(|t| t * FPS).collect();
        let b_solo: Vec<f64> = b.beats[b.beats.len() - 20..b.beats.len() - 10]
            .iter()
            .map(|t| b_out(*t))
            .collect();
        let (ba, bb) = (bias(&low, &a_solo), bias(&high, &b_solo));
        let mut errors = Vec::new();
        for t in &b.beats {
            let b_at = b_out(*t);
            let into = (b_at - start as f64) / len as f64;
            if !(0.05..0.43).contains(&into) {
                continue;
            }
            let a_at = a
                .beats
                .iter()
                .map(|s| output_frame(&events, 1, 0.0, s * FPS))
                .min_by(|x, y| (x - b_at).abs().total_cmp(&(y - b_at).abs()))
                .unwrap_or(0.0);
            errors.push(((onset(&low, a_at) - ba) - (onset(&high, b_at) - bb)) * 1000.0 / FPS);
        }
        let worst = errors.iter().fold(0.0f64, |m, e| m.max(e.abs()));
        let mean = errors.iter().sum::<f64>() / errors.len().max(1) as f64;
        println!(
            "   beats in the sound, first song against second, over {} beats: mean {:+.2} ms, worst {:.2} ms",
            errors.len(),
            mean,
            worst
        );
    }
    for share in [0.3, 0.5, 0.7] {
        println!(
            "   at {:>3.0} %: bass of the first song {:>6.1} dB, of the second {:>6.1} dB",
            share * 100.0,
            tone_db(&out, at(share), a_bass),
            tone_db(&out, at(share), b_bass)
        );
    }
    let before = rms_db(&out, start.saturating_sub(RATE as usize), RATE as usize);
    let after = rms_db(&out, start + len, RATE as usize);
    // About a beat per window, so the gaps between drum hits do not read as dips.
    let window = RATE as usize * 2 / 5;
    let windows: Vec<f64> = (0..len / window)
        .map(|i| rms_db(&out, start + i * window, window))
        .collect();
    let (lo, hi) = windows
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    println!(
        "   level (RMS, 400 ms steps) in the overlap {lo:.1} to {hi:.1} dB; the second before {before:.1} dB, after {after:.1} dB"
    );
    Ok(())
}

fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/automix-renders".into());
    fs::create_dir_all(&dir)?;
    let base = Recipe {
        bpm: 124.0,
        secs: 70.0,
        first_beat: 0.5,
        kick: true,
        hats: false,
        bass_hz: 49.0,
        pad: true,
        fade_in: 0.0,
        fade_out: 24.0,
        level: 1.0,
    };
    let a = make(base);
    let b = make(Recipe {
        bpm: 128.0,
        secs: 60.0,
        first_beat: 1.0,
        kick: false,
        hats: true,
        bass_hz: 73.4,
        fade_in: 6.0,
        fade_out: 0.0,
        ..base
    });
    report("beat-matched_124_to_128", &dir, &a, &b, 49.0, 73.4)?;
    let slow = make(Recipe {
        bpm: 85.0,
        hats: true,
        kick: false,
        bass_hz: 73.4,
        fade_in: 6.0,
        fade_out: 0.0,
        ..base
    });
    report("outro_mix_124_to_85", &dir, &a, &slow, 49.0, 73.4)?;
    let half = make(Recipe {
        bpm: 63.0,
        hats: true,
        kick: false,
        bass_hz: 73.4,
        fade_in: 6.0,
        fade_out: 0.0,
        ..base
    });
    report(
        "beat-matched_124_to_63_half_time",
        &dir,
        &a,
        &half,
        49.0,
        73.4,
    )?;
    let run_on = |bass: f64| {
        make(Recipe {
            fade_out: 0.0,
            secs: 40.0,
            first_beat: 0.0,
            bass_hz: bass,
            ..base
        })
    };
    report(
        "gapless_run_on",
        &dir,
        &run_on(49.0),
        &run_on(73.4),
        49.0,
        73.4,
    )?;
    // Both at the same tempo and loud: in the overlap their sum goes well over full scale without the limiter. (The
    // second has no kick, so its kick does not read as the first one's bass.)
    let loud = |bass: f64, hats: bool| {
        make(Recipe {
            level: 1.3,
            hats,
            kick: !hats,
            bass_hz: bass,
            fade_out: 0.0,
            // A short fade-in, so the pair is not taken for songs that run into each other.
            fade_in: if hats { 2.0 } else { 0.0 },
            ..base
        })
    };
    report(
        "loud_pair",
        &dir,
        &loud(49.0, false),
        &loud(73.4, true),
        49.0,
        73.4,
    )?;
    println!("\nWAV files are in {dir}");
    Ok(())
}
