//! Renders a test signal (a 440 Hz tone with a click every half second) through the tempo and pitch stage the way the
//! device callback does, writes each result as a WAV file to listen to, and measures what can be measured: the speed
//! the song went by at, the pitch that came out, the level, the longest silence inside the sound, and how far the
//! sound lags the song against what the player is told.
//!
//!   cargo run --release -p pyxee-audio --example `tune_render` -- [output folder]
//!
//! What this cannot say is whether it sounds good: the numbers are for a sine and clicks, not for music. Listen to the
//! files for that.

use pyxee_audio::tune::{TuneControl, Tuner};
use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::fs;
use std::io::Write;
use std::path::Path;

const RATE: u32 = 48_000;
const SECS: usize = 8;
const CALLBACK: usize = 480;
const TONE_HZ: f64 = 440.0;
const CLICK_EVERY: usize = RATE as usize / 2;

fn signal() -> Vec<f32> {
    (0..RATE as usize * SECS)
        .flat_map(|i| {
            let mut v = 0.4 * (TAU * TONE_HZ * i as f64 / f64::from(RATE)).sin() as f32;
            if i % CLICK_EVERY == 0 && i > 0 {
                v += 0.5;
            }
            [v, v]
        })
        .collect()
}

struct Render {
    out: Vec<f32>,
    /// (output samples, input samples taken) after each callback.
    marks: Vec<(usize, usize)>,
    lag: u64,
}

fn render(input: &[f32], tempo: u32, pitch: i32) -> Render {
    let control = TuneControl::default();
    control.set(tempo, pitch);
    let mut tuner = Tuner::new(RATE, control);
    let mut buf: VecDeque<f32> = input.iter().copied().collect();
    let (mut out, mut marks) = (Vec::new(), Vec::new());
    let (mut taken, mut quiet, mut lag) = (0, 0, 0);
    while quiet < 4 {
        let mut cb = vec![0.0f32; CALLBACK * 2];
        let f = tuner.fill(&mut buf, &mut cb);
        out.extend_from_slice(&cb[..f.written]);
        taken += f.taken;
        marks.push((out.len(), taken));
        if f.written > 0 && lag == 0 {
            lag = tuner.lag_frames();
        }
        quiet = if f.written == 0 { quiet + 1 } else { 0 };
    }
    Render { out, marks, lag }
}

fn rms(v: &[f32]) -> f64 {
    (v.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

/// The frequency with the most energy between 100 Hz and 4 kHz, by Goertzel at 0.25 Hz steps, over one second of the
/// middle of the sound.
fn peak_hz(stereo: &[f32]) -> f64 {
    let mid = stereo.len() / 4;
    let left: Vec<f64> = stereo[mid..mid + RATE as usize * 2]
        .iter()
        .step_by(2)
        .map(|s| f64::from(*s))
        .collect();
    let mut best = (0.0, 0.0);
    let mut hz = 100.0;
    while hz < 4000.0 {
        let w = TAU * hz / f64::from(RATE);
        let (mut s1, mut s2) = (0.0, 0.0);
        let k = 2.0 * w.cos();
        for x in &left {
            let s0 = x + k * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = s1 * s1 + s2 * s2 - k * s1 * s2;
        if power > best.1 {
            best = (hz, power);
        }
        hz += 0.25;
    }
    best.0
}

/// (The last 100 ms of a file fade out by design and are left out by the caller.)
fn longest_silence_ms(stereo: &[f32]) -> f64 {
    let (mut best, mut run) = (0usize, 0usize);
    for v in stereo.iter().step_by(2) {
        run = if v.abs() < 0.02 { run + 1 } else { 0 };
        best = best.max(run);
    }
    best as f64 * 1000.0 / f64::from(RATE)
}

fn write_wav(path: &Path, stereo: &[f32]) -> std::io::Result<()> {
    let mut f = fs::File::create(path)?;
    let data = stereo.len() * 2;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data as u32).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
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

fn main() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/tune-renders".into());
    fs::create_dir_all(&dir)?;
    let input = signal();
    println!(
        "{:>7} {:>7} | {:>9} {:>9} | {:>8} {:>8} | {:>9} | {:>9} | {:>10}",
        "tempo", "pitch", "speed", "wanted", "Hz", "wanted", "level dB", "gap ms", "lag frames"
    );
    for (tempo, pitch) in [
        (1000, 0),
        (1250, 0),
        (800, 0),
        (1500, 0),
        (500, 0),
        (2000, 0),
        (1000, 300),
        (1000, -700),
        (1250, 200),
    ] {
        let r = render(&input, tempo, pitch);
        let (a, b) = (r.marks[r.marks.len() / 4], r.marks[r.marks.len() / 2]);
        let speed = (b.1 - a.1) as f64 / (b.0 - a.0) as f64;
        let hz = peak_hz(&r.out);
        let level = 20.0
            * (rms(&r.out[r.out.len() / 4..r.out.len() / 2])
                / rms(&input[input.len() / 4..input.len() / 2]))
            .log10();
        println!(
            "{:>7.3} {:>+6.2}s | {:>9.4} {:>9.4} | {:>8.2} {:>8.2} | {:>9.2} | {:>9.1} | {:>10}",
            f64::from(tempo) / 1000.0,
            f64::from(pitch) / 100.0,
            speed,
            f64::from(tempo) / 1000.0,
            hz,
            TONE_HZ * 2f64.powf(f64::from(pitch) / 1200.0),
            level,
            longest_silence_ms(&r.out[..r.out.len() - RATE as usize / 5]),
            r.lag
        );
        let name = format!("tune-{}x-{:+}c.wav", f64::from(tempo) / 1000.0, pitch);
        write_wav(&Path::new(&dir).join(name), &r.out)?;
    }
    println!("WAV files in {dir}");
    Ok(())
}
