//! Automix end to end: songs are measured by `analysis::analyze`, planned by `automix::plan` and played by
//! `GaplessSource::fill_auto`. What is checked is the sound that comes out: where the beats of both songs land, where
//! the bass of each is, the level, the peaks, that nothing is lost or repeated, and that positions stay in song time.

use pyxee_audio::AudioError;
use pyxee_audio::analysis::{self, TrackAnalysis};
use pyxee_audio::automix::{self, CEILING, Crossover, MixKind, Transition};
use pyxee_audio::decode::SampleSource;
use pyxee_audio::gapless::{Event, GaplessSource, PreparedTrack};
use pyxee_core::{EntryId, HeardTracker};
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 48_000;
const FRAMES_PER_MS: f64 = RATE as f64 / 1000.0;

/// Stereo samples in memory, at the output rate.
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

/// A song of `secs` seconds with a sound on every beat at `bpm` from `first` seconds: `sound(t)` for each beat,
/// `t` seconds after it. Returns the stereo samples and the beat times (seconds).
fn song(bpm: f64, secs: f64, first: f64, sound: impl Fn(f64) -> f64) -> (Arc<Vec<f32>>, Vec<f64>) {
    let n = (secs * f64::from(RATE)) as usize;
    let mut mono = vec![0.0f64; n];
    let mut beats = Vec::new();
    let mut at = first;
    while at < secs - 0.5 {
        beats.push(at);
        let start = (at * f64::from(RATE)).round() as usize;
        for (i, v) in mono[start..(start + RATE as usize / 3).min(n)]
            .iter_mut()
            .enumerate()
        {
            *v += sound(i as f64 / f64::from(RATE));
        }
        at += 60.0 / bpm;
    }
    (
        Arc::new(mono.iter().flat_map(|v| [*v as f32; 2]).collect()),
        beats,
    )
}

/// A kick: 55 Hz with a 5 ms rise and a 250 ms fall (nothing above the crossover).
fn kick(t: f64) -> f64 {
    let rise = (t / 0.005).min(1.0);
    0.5 * rise * (-t * 12.0).exp() * (TAU * 55.0 * t).sin()
}

/// A click: 3 kHz with a 1 ms rise and a 15 ms fall (nothing below the crossover).
fn click(t: f64) -> f64 {
    let rise = (t / 0.001).min(1.0);
    0.4 * rise * (-t * 70.0).exp() * (TAU * 3_000.0 * t).sin()
}

fn measure(samples: &Arc<Vec<f32>>) -> Arc<TrackAnalysis> {
    let mut src = Memory {
        samples: Arc::clone(samples),
        at: 0,
    };
    Arc::new(analysis::analyze(&mut src, &|| true).unwrap().unwrap())
}

fn prepared(
    id: u64,
    samples: &Arc<Vec<f32>>,
    analysis: Option<Arc<TrackAnalysis>>,
) -> PreparedTrack {
    let src = Memory {
        samples: Arc::clone(samples),
        at: 0,
    };
    let mut t = PreparedTrack::new(id, Box::new(src), RATE).unwrap();
    t.set_duration_hint(Some((samples.len() / 2) as u64 * 1000 / u64::from(RATE)), 0);
    if let Some(a) = analysis {
        t.set_analysis(a);
    }
    t
}

/// Everything `fill_auto` makes, in blocks of an odd size, and the events.
fn render(g: &mut GaplessSource, fade_ms: u32, automix: bool) -> (Vec<f32>, Vec<Event>) {
    let mut all = Vec::new();
    let mut buf = vec![0f32; 2 * 1531];
    loop {
        let n = g.fill_auto(&mut buf, fade_ms, automix);
        all.extend_from_slice(&buf[..n]);
        if n < buf.len() {
            break;
        }
    }
    (all, g.drain_events())
}

fn finished_at(events: &[Event], id: u64) -> u64 {
    events
        .iter()
        .find_map(|e| match e {
            Event::Finished {
                id: i, at_frame, ..
            } if *i == id => Some(*at_frame),
            _ => None,
        })
        .expect("finished")
}

/// The output frame where frame `song` (from its start) of track `id` is heard, from the timing the source reported
/// (a track without timing plays one frame per frame from `started`).
fn output_frame(events: &[Event], id: u64, started: u64, song: f64) -> f64 {
    let mut best = (started as f64, 0.0, 1.0);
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

/// The low and high band of the left channel, as envelopes (rectified, 1 ms smoothing).
fn bands(out: &[f32]) -> (Vec<f64>, Vec<f64>) {
    let mut x = Crossover::new(RATE);
    let k = 1.0 - (-1.0 / (0.001 * f64::from(RATE))).exp();
    let (mut l, mut h) = (0.0, 0.0);
    let (mut low, mut high) = (Vec::new(), Vec::new());
    for f in out.as_chunks::<2>().0 {
        let (lo, hi) = x.split([f[0], f[1]]);
        l += (f64::from(lo[0]).abs() - l) * k;
        h += (f64::from(hi[0]).abs() - h) * k;
        low.push(l);
        high.push(h);
    }
    (low, high)
}

/// Where in `env` the sound near `expect` (frames) begins: the first frame within 40 ms before it that reaches half of
/// the highest point within 40 ms either side.
fn onset(env: &[f64], expect: f64) -> f64 {
    let w = (0.04 * f64::from(RATE)) as usize;
    let c = expect.round() as usize;
    let (a, b) = (c.saturating_sub(w), (c + w).min(env.len()));
    let top = env[a..b].iter().copied().fold(0.0, f64::max);
    (a..b).find(|&i| env[i] >= top / 2.0).unwrap_or(c) as f64
}

struct BeatMix {
    out: Vec<f32>,
    events: Vec<Event>,
    plan: automix::MixPlan,
    a_beats: Vec<f64>,
    b_beats: Vec<f64>,
    a_len: usize,
    b_len: usize,
}

fn beat_mix() -> BeatMix {
    let (mut a, a_beats) = song(124.0, 60.0, 0.5, kick);
    // The first song falls away over its last 24 seconds: an outro long enough for a 16-beat mix.
    let frames = a.len() / 2;
    for (i, f) in Arc::make_mut(&mut a)
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .enumerate()
    {
        let left = (frames - i) as f32 / RATE as f32;
        let g = (left / 24.0).min(1.0);
        f[0] *= g;
        f[1] *= g;
    }
    let (b, b_beats) = song(128.0, 40.0, 0.3, click);
    let (am, bm) = (measure(&a), measure(&b));
    let plan = match automix::plan(&am, &bm) {
        Transition::Mix(p) => p,
        other @ Transition::Gapless => panic!("{other:?}"),
    };
    let mut g = GaplessSource::new();
    g.push(prepared(1, &a, Some(am)));
    g.push(prepared(2, &b, Some(bm)));
    let (out, events) = render(&mut g, 0, true);
    BeatMix {
        out,
        events,
        plan,
        a_beats,
        b_beats,
        a_len: a.len() / 2,
        b_len: b.len() / 2,
    }
}

#[test]
fn a_beat_matched_mix_lands_the_beats_together_and_loses_nothing() {
    let m = beat_mix();
    let MixKind::Beats(beats) = m.plan.kind else {
        panic!("{:?}", m.plan)
    };
    assert!((m.plan.rate - 128.0 / 124.0).abs() < 0.002, "{:?}", m.plan);
    let start = finished_at(&m.events, 1);
    assert!(m.events.contains(&Event::Started {
        id: 2,
        at_frame: start
    }));
    // Nothing lost or repeated: the first song up to the mix point (in its own time), then all of the second from
    // where it starts. The bent part of the first song is shorter in output by the speed it was played at.
    let bent = m
        .events
        .iter()
        .any(|e| matches!(e, Event::Timing { id: 1, rate, .. } if (*rate - 1.0).abs() > 0.01));
    assert!(bent, "the first song was bent");
    let skipped = (m.plan.in_from_ms * FRAMES_PER_MS) as usize;
    assert_eq!(
        m.out.len() / 2,
        start as usize + m.b_len - skipped,
        "the output is the first song to the mix and the rest of the second"
    );
    let a_out_at = output_frame(&m.events, 1, 0, m.plan.out_at_ms * FRAMES_PER_MS);
    assert!(
        (a_out_at - start as f64).abs() < 2.0,
        "the mix starts where the first song reaches its mix point ({a_out_at} vs {start})"
    );

    let (low, high) = bands(&m.out);
    // How far each detector lands from a true beat, read where each song plays alone at its own speed.
    let bias = |env: &[f64], at: &[f64]| -> f64 {
        let d: Vec<f64> = at.iter().map(|f| onset(env, *f) - f).collect();
        d.iter().sum::<f64>() / d.len() as f64
    };
    let a_solo: Vec<f64> = m.a_beats[10..20]
        .iter()
        .map(|t| t * f64::from(RATE))
        .collect();
    let b_out = |t: f64| start as f64 + t * f64::from(RATE) - skipped as f64;
    let b_solo: Vec<f64> = m.b_beats[m.b_beats.len() - 20..m.b_beats.len() - 10]
        .iter()
        .map(|t| b_out(*t))
        .collect();
    let (bias_a, bias_b) = (bias(&low, &a_solo), bias(&high, &b_solo));
    // In the first part of the overlap the low band is only the first song (the second one's bass is held back) and
    // the high band only the second's.
    let overlap = m.plan.length_ms * FRAMES_PER_MS;
    let mut worst_timing: f64 = 0.0;
    let mut worst_sound: f64 = 0.0;
    let mut checked = 0;
    for t in &m.b_beats {
        let b_at = b_out(*t);
        let into = (b_at - start as f64) / overlap;
        if !(0.08..0.42).contains(&into) {
            continue;
        }
        // The first song's beat nearest to it, where the source says it is heard...
        let a_at = m
            .a_beats
            .iter()
            .map(|s| output_frame(&m.events, 1, 0, s * f64::from(RATE)))
            .min_by(|x, y| (x - b_at).abs().total_cmp(&(y - b_at).abs()))
            .unwrap();
        worst_timing = worst_timing.max((a_at - b_at).abs());
        // ...and where both are heard in the sound.
        let heard_a = onset(&low, a_at) - bias_a;
        let heard_b = onset(&high, b_at) - bias_b;
        worst_sound = worst_sound.max((heard_a - heard_b).abs());
        checked += 1;
    }
    let ms = |frames: f64| frames / FRAMES_PER_MS;
    println!(
        "beat-matched over {beats} beats at {:.4}x: {checked} beats checked, timing within {:.3} ms, sound within {:.3} ms",
        m.plan.rate,
        ms(worst_timing),
        ms(worst_sound)
    );
    assert!(
        checked >= (f64::from(beats) * 0.3) as usize,
        "{checked} beats checked"
    );
    // The tempo comes from beats read at 100 frames a second, so over 16 beats the grids drift by a millisecond or
    // so; two hits are heard as one up to about 10 ms apart.
    assert!(
        ms(worst_timing) < 3.0,
        "beats meet within {} ms by the timing",
        ms(worst_timing)
    );
    assert!(
        ms(worst_sound) < 6.0,
        "beats meet within {} ms in the sound",
        ms(worst_sound)
    );
    assert!(m.a_len > 0);
}

#[test]
fn positions_stay_in_song_time_through_the_bend() {
    let m = beat_mix();
    let mut tracker = HeardTracker::new(0);
    for e in &m.events {
        match e {
            Event::Started { id, at_frame } => tracker.track_started(EntryId(*id), *at_frame),
            Event::Finished { id, at_frame, .. } => tracker.track_ended(EntryId(*id), *at_frame),
            Event::Timing {
                id,
                at_frame,
                song_frame,
                rate,
            } => tracker.track_timing(EntryId(*id), *at_frame, *song_frame, *rate),
            Event::Failed { .. } => {}
        }
    }
    let start = finished_at(&m.events, 1);
    // Just before the mix the first song is at its mix point, in its own time, though fewer frames of output went by.
    tracker.advance(start - 1);
    let (id, song) = tracker.position().unwrap();
    assert_eq!(id, EntryId(1));
    let want = m.plan.out_at_ms * FRAMES_PER_MS;
    assert!((song as f64 - want).abs() < 3.0, "{song} vs {want}");
    assert!(song > start, "the bent song ran ahead of the output");
    // A second into the mix the second song is a second past where its sound begins.
    tracker.advance(start + u64::from(RATE));
    let (id, song) = tracker.position().unwrap();
    assert_eq!(id, EntryId(2));
    let want = m.plan.in_from_ms * FRAMES_PER_MS + f64::from(RATE);
    assert!((song as f64 - want).abs() < 2.0, "{song} vs {want}");
}

/// A song with a steady bass tone at `bass_hz` and a 1 kHz tone, fading in over 4 s and out over the last 8 s.
fn tones(secs: f64, bass_hz: f64, level: f64) -> Arc<Vec<f32>> {
    let n = (secs * f64::from(RATE)) as usize;
    Arc::new(
        (0..n)
            .flat_map(|i| {
                let t = i as f64 / f64::from(RATE);
                let fade = (t / 4.0).min(1.0).min((secs - t) / 8.0).max(0.0);
                let v = level
                    * fade
                    * (0.6 * (TAU * bass_hz * t).sin() + 0.4 * (TAU * 1000.0 * t).sin());
                [v as f32; 2]
            })
            .collect(),
    )
}

/// The level (dB) of `hz` in `out` around `frame` (100 ms, Goertzel on the left channel).
fn level_at(out: &[f32], frame: usize, hz: f64) -> f64 {
    let n = RATE as usize / 10;
    let k = 2.0 * (TAU * hz / f64::from(RATE)).cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    for f in out[(frame - n / 2) * 2..(frame + n / 2) * 2]
        .as_chunks::<2>()
        .0
    {
        let s0 = f64::from(f[0]) + k * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = (s1 * s1 + s2 * s2 - k * s1 * s2).max(1e-30);
    10.0 * (power * 4.0 / (n * n) as f64).log10() / 2.0 * 2.0
}

#[test]
fn an_outro_mix_hands_the_bass_over_in_the_middle_and_keeps_the_level() {
    let (a, b) = (tones(60.0, 60.0, 0.5), tones(50.0, 90.0, 0.5));
    let (am, bm) = (measure(&a), measure(&b));
    let p = match automix::plan(&am, &bm) {
        Transition::Mix(p) => p,
        other @ Transition::Gapless => panic!("{other:?}"),
    };
    assert_eq!(p.kind, MixKind::Outro, "steady tones have no beat");
    let mut g = GaplessSource::new();
    g.push(prepared(1, &a, Some(am)));
    g.push(prepared(2, &b, Some(bm)));
    let (out, events) = render(&mut g, 0, true);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Timing { rate, .. } if (*rate - 1.0).abs() > 1e-9)),
        "nothing is bent in an outro mix"
    );
    let start = finished_at(&events, 1) as usize;
    let len = (p.length_ms * FRAMES_PER_MS) as usize;
    let at = |share: f64| start + (len as f64 * share) as usize;
    let (a_bass_before, b_bass_before) = (
        level_at(&out, at(0.35), 60.0),
        level_at(&out, at(0.35), 90.0),
    );
    let (a_bass_after, b_bass_after) = (
        level_at(&out, at(0.65), 60.0),
        level_at(&out, at(0.65), 90.0),
    );
    // The other song's bass is at least 20 dB under: an octave below the crossover a 4th-order filter takes 24 dB.
    assert!(
        a_bass_before - b_bass_before > 20.0,
        "before: {a_bass_before} {b_bass_before}"
    );
    assert!(
        b_bass_after - a_bass_after > 20.0,
        "after: {a_bass_after} {b_bass_after}"
    );
    // Peaks stay under the ceiling and nothing is cut: one song's end, then the other.
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak <= CEILING, "{peak}");
    let skipped = events
        .iter()
        .find_map(|e| match e {
            Event::Timing {
                id: 2, song_frame, ..
            } => Some(*song_frame as usize),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(out.len() / 2, start + b.len() / 2 - skipped);
    // The level never drops into a hole during the overlap (both fade, one in and one out).
    let rms = |from: usize| -> f64 {
        let w = &out[from * 2..(from + RATE as usize / 20) * 2];
        10.0 * (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len() as f64).log10()
    };
    let lowest = (0..20)
        .map(|i| rms(at(f64::from(i) / 20.0)))
        .fold(f64::MAX, f64::min);
    let edges = rms(start - RATE as usize).min(rms(start + len + RATE as usize));
    assert!(
        lowest > edges - 9.0,
        "a dip to {lowest} dB against {edges} dB around it"
    );
}

#[test]
fn songs_that_run_into_each_other_are_joined_without_a_gap() {
    // Loud right to the last sample and from the first: an album that runs on.
    let steady = |secs: f64, hz: f64| -> Arc<Vec<f32>> {
        Arc::new(
            (0..(secs * f64::from(RATE)) as usize)
                .flat_map(|i| [(0.3 * (TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32; 2])
                .collect(),
        )
    };
    let (a, b) = (steady(30.0, 220.0), steady(25.0, 330.0));
    let (am, bm) = (measure(&a), measure(&b));
    assert_eq!(automix::plan(&am, &bm), Transition::Gapless);
    let mut g = GaplessSource::new();
    g.push(prepared(1, &a, Some(am)));
    g.push(prepared(2, &b, Some(bm)));
    let (out, events) = render(&mut g, 6_000, true);
    assert_eq!(
        finished_at(&events, 1) as usize,
        a.len() / 2,
        "no overlap, even with a crossfade set"
    );
    assert_eq!(out.len(), a.len() + b.len());
}

#[test]
fn songs_not_measured_yet_get_the_crossfade_setting() {
    let (a, b) = (tones(30.0, 60.0, 0.3), tones(30.0, 90.0, 0.3));
    let run = |automix: bool| {
        let mut g = GaplessSource::new();
        g.push(prepared(1, &a, None));
        g.push(prepared(2, &b, None));
        render(&mut g, 4_000, automix)
    };
    let (with, events_with) = run(true);
    let (without, events_without) = run(false);
    assert_eq!(with.len(), without.len());
    assert_eq!(
        finished_at(&events_with, 1),
        finished_at(&events_without, 1)
    );
    assert_eq!(
        finished_at(&events_with, 1) as usize,
        a.len() / 2 - 4 * RATE as usize
    );
}

#[test]
fn a_measurement_that_arrives_late_is_used_for_the_next_mix() {
    let (a, b) = (tones(40.0, 60.0, 0.4), tones(40.0, 90.0, 0.4));
    let (am, bm) = (measure(&a), measure(&b));
    let mut g = GaplessSource::new();
    g.push(prepared(1, &a, None));
    g.push(prepared(2, &b, None));
    let mut buf = vec![0f32; 2 * 4800];
    g.fill_auto(&mut buf, 0, true);
    assert!(g.set_track_analysis(1, am));
    assert!(g.set_track_analysis(2, bm));
    assert!(!g.set_track_analysis(9, measure(&a)), "no such track");
    let (_, events) = render(&mut g, 0, true);
    // Without the measurements this would have been gapless (no crossfade set); with them it is an outro mix.
    let start = finished_at(&events, 1) as usize;
    assert!(start < a.len() / 2 - 2 * RATE as usize, "mixed at {start}");
}

#[test]
fn loud_songs_mixed_together_never_go_over_full_scale() {
    // The same loud material in both (peaks of 0.94 on its own), so in the mix their sum is in phase and would go
    // well over full scale without the limiter.
    let (a, beats) = song(120.0, 40.0, 0.5, |t| kick(t) + 1.1 * click(t));
    assert!(a.iter().fold(0.0f32, |m, v| m.max(v.abs())) < CEILING);
    let b = Arc::clone(&a);
    let (am, bm) = (measure(&a), measure(&b));
    let mut g = GaplessSource::new();
    g.push(prepared(1, &a, Some(am)));
    g.push(prepared(2, &b, Some(bm)));
    let (out, events) = render(&mut g, 0, true);
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak <= CEILING, "{peak}");
    let start = finished_at(&events, 1) as usize;
    assert!(start > 0 && beats.len() > 8);
}

#[test]
fn the_pipeline_takes_measurements_after_the_push_and_reports_the_mix_when_it_is_heard() {
    use pyxee_audio::pipeline::{Crossfade, PipeEvent, Pipeline, Volume};
    use pyxee_core::Heard;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    let (a, b) = (tones(40.0, 60.0, 0.4), tones(30.0, 90.0, 0.4));
    let (am, bm) = (measure(&a), measure(&b));
    let length = match automix::plan(&am, &bm) {
        Transition::Mix(p) => p.length_ms,
        other @ Transition::Gapless => panic!("{other:?}"),
    };
    let crossfade = Crossfade::new(0);
    crossfade.set_automix(true);
    assert!(crossfade.automix());
    let (tx, rx) = channel();
    let pipeline = Pipeline::with_crossfade(RATE, tx, Volume::default(), crossfade);
    pipeline.push(prepared(1, &a, None));
    pipeline.push(prepared(2, &b, None));
    // The measurements arrive after the songs were queued, as they do when a song is measured while it loads.
    pipeline.set_track_analysis(EntryId(1), am);
    pipeline.set_track_analysis(EntryId(2), bm);
    let consumer = pipeline.consumer();
    let mut buf = vec![0f32; 2 * 480];
    let (mut pulled, mut ended_at) = (0u64, None);
    let deadline = Instant::now() + Duration::from_secs(60);
    while ended_at.is_none() && Instant::now() < deadline {
        let n = consumer.pull(&mut buf, 0);
        if n == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        pulled += (n / 2) as u64;
        for e in rx.try_iter() {
            if e == PipeEvent::Heard(Heard::Ended(EntryId(1))) {
                ended_at = Some(pulled);
            }
        }
    }
    let ended_at = ended_at.expect("the first song ended");
    // The first song is heard to end where the mix begins: its sound's end, less the overlap (give or take a callback).
    let want = (am_end(&a) - length) * FRAMES_PER_MS;
    assert!(
        (ended_at as f64 - want).abs() < 2.0 * 480.0,
        "ended at {ended_at}, the mix was to start at {want}"
    );
}

/// Where the sound of a `tones` song ends, as `analyze` reads it (ms).
fn am_end(samples: &Arc<Vec<f32>>) -> f64 {
    measure(samples).audible_end_ms as f64
}
