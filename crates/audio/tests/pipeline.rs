//! The pipeline end to end with real decoding: heard events follow consumption, flush is instant,
//! pause freezes the clock, and failures are reported without stopping the queue.

// Silence and unity gain are exact by construction in these tests.
#![allow(clippy::float_cmp)]

use pyxee_audio::AudioError;
use pyxee_audio::decode::{LibavSource, SampleSource};
use pyxee_audio::eq::{BANDS, EqControl, response_db};
use pyxee_audio::gap::find_gaps;
use pyxee_audio::gapless::{FailKind, PreparedTrack};
use pyxee_audio::pipeline::{Consumer, Crossfade, PipeEvent, Pipeline, Volume, gain_for_percent};
use pyxee_core::{EntryId, Heard};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const CHUNK: usize = 480; // frames per simulated device callback (10 ms)

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn track(id: u64, file: &str) -> PreparedTrack {
    let src = LibavSource::open_path(&fixture(file)).unwrap();
    PreparedTrack::new(id, Box::new(src), RATE).unwrap()
}

fn setup() -> (Pipeline, Consumer, Receiver<PipeEvent>) {
    let (tx, rx) = channel();
    let p = Pipeline::new(RATE, tx, Volume::default());
    let c = p.consumer();
    (p, c, rx)
}

fn heard(rx: &Receiver<PipeEvent>) -> Vec<Heard> {
    rx.try_iter()
        .filter_map(|e| {
            if let PipeEvent::Heard(h) = e {
                Some(h)
            } else {
                None
            }
        })
        .collect()
}

/// Pulls device-sized chunks until `done` says stop (or 15 s pass), returning only the real samples.
/// When the buffer is momentarily empty it waits for the producer instead of spinning.
fn drive(
    c: &Consumer,
    rx: &Receiver<PipeEvent>,
    log: &mut Vec<Heard>,
    done: impl Fn(&[Heard]) -> bool,
) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0f32; CHUNK * 2];
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        let n = c.pull(&mut buf, 0);
        out.extend_from_slice(&buf[..n]);
        log.extend(heard(rx));
        if done(log) {
            break;
        }
        if n == 0 {
            sleep(Duration::from_millis(1));
        }
    }
    out
}

const A: EntryId = EntryId(1);
const B: EntryId = EntryId(2);

#[test]
fn two_tracks_play_in_order_without_gaps_and_events_follow_consumption() {
    let (p, c, rx) = setup();
    p.push(track(1, "a_44k.wav"));
    p.push(track(2, "b_48k.wav"));
    sleep(Duration::from_millis(200)); // let the producer get ahead: everything is decoded, nothing consumed

    assert!(
        heard(&rx).is_empty(),
        "nothing is audible before the device consumes anything"
    );
    let mut buf = vec![0f32; CHUNK * 2];
    let first = c.pull(&mut buf, 0);
    assert_eq!(
        heard(&rx),
        vec![Heard::Audible(A)],
        "only the first chunk is heard so far"
    );

    let mut log = vec![Heard::Audible(A)];
    let mut samples = buf[..first].to_vec();
    samples.extend(drive(&c, &rx, &mut log, |l| l.contains(&Heard::Ended(B))));

    assert_eq!(
        log,
        vec![
            Heard::Audible(A),
            Heard::Ended(A),
            Heard::Audible(B),
            Heard::Ended(B)
        ]
    );
    // Only real samples were collected, so any silence here is a genuine gap.
    assert_eq!(
        samples.len(),
        2 * 192_000,
        "every frame of both tracks was consumed"
    );
    assert!(
        find_gaps(&samples, 2, 1e-3, 8).is_empty(),
        "silence found between or within tracks"
    );
}

#[test]
fn flush_silences_immediately_and_stale_events_never_arrive() {
    let (p, c, rx) = setup();
    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(150));
    let mut log = Vec::new();
    drive(&c, &rx, &mut log, |l| l.contains(&Heard::Ended(A))); // consume ~10 s worth of pulls: whole track 1 plays and ends
    log.clear();

    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    c.pull(&mut buf, 0);
    assert!(buf.iter().any(|s| s.abs() > 0.01), "audio is playing");

    p.flush();
    c.pull(&mut buf, 0);
    assert!(
        buf.iter().all(|s| *s == 0.0),
        "the very next callback after a flush is silent"
    );

    p.push(track(2, "b_48k.wav"));
    sleep(Duration::from_millis(150));
    let mut log2 = Vec::new();
    rx.try_iter().for_each(drop);
    drive(&c, &rx, &mut log2, |l| l.contains(&Heard::Ended(B)));
    assert_eq!(
        log2,
        vec![Heard::Audible(B), Heard::Ended(B)],
        "no events for the flushed track"
    );
}

#[test]
fn pause_freezes_output_and_the_heard_clock_then_resume_continues() {
    let (p, c, rx) = setup();
    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    for _ in 0..20 {
        c.pull(&mut buf, 0); // 200 ms
    }
    let (_, ms_before) = p.heard_position().unwrap();
    assert!((190..=210).contains(&ms_before), "heard {ms_before} ms");

    p.set_paused(true);
    for _ in 0..50 {
        assert_eq!(c.pull(&mut buf, 0), 0);
        assert!(buf.iter().all(|s| *s == 0.0));
    }
    assert_eq!(
        p.heard_position().unwrap().1,
        ms_before,
        "the clock does not run while paused"
    );

    p.set_paused(false);
    c.pull(&mut buf, 0);
    assert!(buf.iter().any(|s| s.abs() > 0.01));
    assert!(p.heard_position().unwrap().1 > ms_before);
    drop(rx);
}

#[test]
fn heard_position_counts_what_was_consumed_not_what_was_decoded() {
    let (p, c, _rx) = setup();
    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(300)); // ~2 s already decoded into the buffer
    assert_eq!(p.heard_position(), None);
    let mut buf = vec![0f32; CHUNK * 2];
    for _ in 0..50 {
        c.pull(&mut buf, 0); // 500 ms
    }
    let (id, ms) = p.heard_position().unwrap();
    assert_eq!(id, A);
    assert!((490..=510).contains(&ms), "{ms}");
}

#[test]
fn output_latency_delays_what_counts_as_heard() {
    let (p, c, rx) = setup();
    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    c.pull(&mut buf, 2_400); // 50 ms device latency: 10 ms handed over is not yet audible
    assert_eq!(heard(&rx), [] as [pyxee_core::Heard; 0]);
    for _ in 0..5 {
        c.pull(&mut buf, 2_400);
    }
    assert_eq!(heard(&rx), vec![Heard::Audible(A)]);
}

/// The last song of the queue has nothing behind it, so only the device's own silence can carry its last samples out
/// of the latency: without counting it, the song never ends on a real device (whose latency is never zero).
#[test]
fn the_last_song_ends_when_the_device_has_latency() {
    let (p, c, rx) = setup();
    p.push(track(1, "a_44k.wav"));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    let mut log = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    // Keep asking as a device does, well past the end of the song.
    while Instant::now() < deadline && !log.contains(&Heard::Ended(A)) {
        if c.pull(&mut buf, 2_400) == 0 {
            sleep(Duration::from_millis(1));
        }
        log.extend(heard(&rx));
    }
    assert_eq!(log, vec![Heard::Audible(A), Heard::Ended(A)]);
    assert_eq!(p.heard_position(), None);
}

/// The end is still reported only after the latency has played out, not the moment the buffer runs dry.
#[test]
fn the_last_song_does_not_end_before_the_latency_has_played_out() {
    let (p, c, rx) = setup();
    p.push(PreparedTrack::new(1, Box::new(Short { frames: 4_800 }), RATE).unwrap());
    sleep(Duration::from_millis(100));
    let mut buf = vec![0f32; CHUNK * 2];
    // 100 ms of audio, 50 ms of latency: ten callbacks hand it all over.
    for _ in 0..10 {
        assert_eq!(c.pull(&mut buf, 2_400), buf.len());
    }
    // Four callbacks of silence (40 ms) leave the last 10 ms still inside the device.
    for _ in 0..4 {
        assert_eq!(c.pull(&mut buf, 2_400), 0);
    }
    assert_eq!(heard(&rx), vec![Heard::Audible(A)]);
    c.pull(&mut buf, 2_400);
    assert_eq!(heard(&rx), vec![Heard::Ended(A)]);
}

/// A short constant signal of a known length.
struct Short {
    frames: usize,
}

impl SampleSource for Short {
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        if self.frames == 0 {
            return Ok(false);
        }
        let n = self.frames.min(512);
        self.frames -= n;
        out.extend(std::iter::repeat_n(0.2f32, n * 2));
        Ok(true)
    }
}

/// Yields a little audio, then fails like a rejected stream URL would.
struct DiesWithExpiredUrl {
    reads: u32,
}

impl SampleSource for DiesWithExpiredUrl {
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        self.reads += 1;
        if self.reads > 40 {
            return Err(AudioError::UrlExpired(403));
        }
        out.extend(std::iter::repeat_n(0.2f32, 1024));
        Ok(true)
    }
}

#[test]
fn a_failing_track_is_reported_with_its_kind_and_the_next_track_still_plays() {
    let (p, c, rx) = setup();
    p.push(PreparedTrack::new(1, Box::new(DiesWithExpiredUrl { reads: 0 }), RATE).unwrap());
    p.push(track(2, "b_48k.wav"));
    sleep(Duration::from_millis(300));
    let mut failed = None;
    let mut log = Vec::new();
    let mut buf = vec![0f32; CHUNK * 2];
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline && !log.contains(&Heard::Ended(B)) {
        if c.pull(&mut buf, 0) == 0 {
            sleep(Duration::from_millis(1));
        }
        for e in rx.try_iter() {
            match e {
                PipeEvent::Heard(h) => log.push(h),
                PipeEvent::Failed { id, kind, .. } => failed = Some((id, kind)),
                PipeEvent::ProducerFailed { message } => panic!("the producer panicked: {message}"),
            }
        }
    }
    assert_eq!(failed, Some((A, FailKind::Expired(403))));
    assert!(
        log.contains(&Heard::Audible(B)) && log.contains(&Heard::Ended(B)),
        "{log:?}"
    );
    drop(p);
}

// ---------------------------------------------------------------- volume

/// A constant-level signal, so any change in what the device receives is the volume's doing.
struct Level {
    left: usize,
    level: f32,
}

impl SampleSource for Level {
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        if self.left == 0 {
            return Ok(false);
        }
        let n = self.left.min(512);
        self.left -= n;
        out.extend(std::iter::repeat_n(self.level, n * 2));
        Ok(true)
    }
}

fn level_track(id: u64, secs: usize, level: f32) -> PreparedTrack {
    PreparedTrack::new(
        id,
        Box::new(Level {
            left: RATE as usize * secs,
            level,
        }),
        RATE,
    )
    .unwrap()
}

#[test]
fn the_volume_curve_is_perceptual_monotonic_and_clamped() {
    assert_eq!(gain_for_percent(0), 0.0);
    assert_eq!(gain_for_percent(100), 1.0);
    assert_eq!(gain_for_percent(50), 0.25, "half on the slider is -12 dB");
    assert_eq!(gain_for_percent(250), 1.0, "values above 100 are clamped");
    let gains: Vec<f32> = (0..=100).map(gain_for_percent).collect();
    assert!(
        gains
            .windows(2)
            .all(|w| w[0] < w[1] || w[0] == 0.0 && w[1] > 0.0),
        "strictly increasing"
    );
}

#[test]
fn volume_scales_exactly_what_the_device_receives() {
    let (tx, _rx) = channel();
    let vol = Volume::new(50);
    let p = Pipeline::new(RATE, tx, vol.clone());
    let c = p.consumer();
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    assert_eq!(c.pull(&mut buf, 0), buf.len());
    assert!(
        buf.iter().all(|s| (s - 0.1).abs() < 1e-5),
        "0.4 x 0.25 = 0.1, got {:?}",
        &buf[..4]
    );

    vol.set_percent(100);
    c.pull(&mut buf, 0); // the change ramps in during this buffer
    c.pull(&mut buf, 0);
    assert!(
        buf.iter().all(|s| (s - 0.4).abs() < 1e-5),
        "full volume is the untouched signal"
    );
}

#[test]
fn every_song_has_its_own_gain_down_or_up_and_garbage_is_ignored() {
    let (tx, _rx) = channel();
    let p = Pipeline::new(RATE, tx, Volume::new(100));
    let c = p.consumer();
    let mut loud = level_track(1, 1, 0.8);
    loud.set_gain(0.5);
    let mut quiet = level_track(2, 1, 0.1);
    quiet.set_gain(3.0);
    let mut odd = level_track(3, 1, 0.2);
    odd.set_gain(f32::NAN);
    for t in [loud, quiet, odd] {
        p.push(t);
    }
    let second = RATE as usize * 2;
    let mut buf = vec![0f32; second * 3];
    let mut got = 0;
    for _ in 0..500 {
        got += c.pull(&mut buf[got..], 0);
        if got == buf.len() {
            break;
        }
        sleep(Duration::from_millis(5));
    }
    assert_eq!(got, buf.len());
    for (part, want) in [(0, 0.4f32), (1, 0.3), (2, 0.2)] {
        let range = part * second + 16..(part + 1) * second - 16;
        assert!(
            buf[range].iter().all(|s| (s - want).abs() < 1e-5),
            "song {} should be at {want}",
            part + 1
        );
    }
}

#[test]
fn a_gain_that_arrives_while_a_song_is_heard_glides_instead_of_jumping() {
    let (tx, _rx) = channel();
    let p = Pipeline::new(RATE, tx, Volume::new(100));
    let c = p.consumer();
    p.push(level_track(1, 6, 0.4));
    sleep(Duration::from_millis(200));
    let mut before = vec![0f32; CHUNK * 2];
    c.pull(&mut before, 0);
    assert!(before.iter().all(|s| (s - 0.4).abs() < 1e-5));
    p.set_track_gain(EntryId(1), 0.5, 1000);
    // Whatever was already buffered plays as it was; then the level walks down to its new place.
    let mut out = Vec::new();
    let mut buf = vec![0f32; CHUNK * 2];
    while out.len() < RATE as usize * 2 * 4 {
        let n = c.pull(&mut buf, 0);
        out.extend_from_slice(&buf[..n]);
        sleep(Duration::from_millis(2));
    }
    assert!(
        out.windows(3).all(|w| (w[2] - w[0]).abs() < 0.001),
        "no jump anywhere"
    );
    assert!(
        (out[out.len() - 1] - 0.2).abs() < 1e-5,
        "{}",
        out[out.len() - 1]
    );
}

#[test]
fn the_fade_multiplier_scales_the_output_without_touching_the_volume_setting() {
    let (tx, _rx) = channel();
    let vol = Volume::new(100);
    let p = Pipeline::new(RATE, tx, vol.clone());
    let c = p.consumer();
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    vol.set_fade(0.5);
    c.pull(&mut buf, 0); // ramps in
    c.pull(&mut buf, 0);
    // The multiplier applies to the gain (percent squared), so 0.5 halves the signal.
    assert!(
        buf.iter().all(|s| (s - 0.2).abs() < 1e-4),
        "{:?}",
        &buf[..4]
    );
    assert_eq!(vol.percent(), 100, "the user's setting is untouched");
    vol.set_fade(1.0);
    c.pull(&mut buf, 0);
    c.pull(&mut buf, 0);
    assert!(buf.iter().all(|s| (s - 0.4).abs() < 1e-4));
}

#[test]
fn the_fade_multiplier_is_clamped_and_ignores_garbage() {
    let v = Volume::new(80);
    v.set_fade(7.0);
    assert_eq!(v.fade(), 1.0);
    v.set_fade(-3.0);
    assert_eq!(v.fade(), 0.0);
    v.set_fade(f32::NAN);
    assert_eq!(v.fade(), 1.0);
    assert_eq!(v.gain(), gain_for_percent(80));
}

#[test]
fn ducking_lowers_the_output_and_a_sleep_fade_and_a_duck_never_undo_each_other() {
    let (tx, _rx) = channel();
    let vol = Volume::new(100);
    let p = Pipeline::new(RATE, tx, vol.clone());
    let c = p.consumer();
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    vol.set_duck(0.25);
    c.pull(&mut buf, 0); // ramps down
    c.pull(&mut buf, 0);
    assert!(
        buf.iter().all(|s| (s - 0.1).abs() < 1e-4),
        "{:?}",
        &buf[..4]
    );
    // A sleep timer fading out while the music is ducked: both apply, and lifting the duck keeps the fade.
    vol.set_fade(0.5);
    vol.set_duck(1.0);
    c.pull(&mut buf, 0);
    c.pull(&mut buf, 0);
    assert!(
        buf.iter().all(|s| (s - 0.2).abs() < 1e-4),
        "{:?}",
        &buf[..4]
    );
    assert_eq!(vol.percent(), 100, "the user's setting is untouched");
}

#[test]
fn the_duck_multiplier_is_clamped_and_ignores_garbage() {
    let v = Volume::new(80);
    v.set_duck(2.0);
    assert_eq!(v.duck(), 1.0);
    v.set_duck(-1.0);
    assert_eq!(v.duck(), 0.0);
    assert_eq!(v.gain(), 0.0);
    v.set_duck(f32::INFINITY);
    assert_eq!(v.duck(), 1.0);
    assert_eq!(v.gain(), gain_for_percent(80));
}

#[test]
fn a_volume_change_ramps_within_one_buffer_instead_of_clicking() {
    let (tx, _rx) = channel();
    let vol = Volume::new(100);
    let p = Pipeline::new(RATE, tx, vol.clone());
    let c = p.consumer();
    p.push(level_track(1, 3, 0.2));
    sleep(Duration::from_millis(150));
    let mut buf = vec![0f32; CHUNK * 2];
    c.pull(&mut buf, 0);
    assert!(buf.iter().all(|s| (s - 0.2).abs() < 1e-6));

    vol.set_percent(0);
    c.pull(&mut buf, 0);
    let left: Vec<f32> = buf.chunks(2).map(|f| f[0]).collect();
    assert!(
        left[0] > 0.19,
        "starts where the last buffer ended: {}",
        left[0]
    );
    assert!(left.last().unwrap().abs() < 1e-6, "ends silent");
    assert!(
        left.windows(2).all(|w| w[1] <= w[0]),
        "falls steadily, never jumps back up"
    );
    let biggest_step = left.windows(2).map(|w| w[0] - w[1]).fold(0.0f32, f32::max);
    assert!(
        biggest_step < 0.2 / CHUNK as f32 * 1.5,
        "no click: biggest step {biggest_step}"
    );
    c.pull(&mut buf, 0);
    assert!(buf.iter().all(|s| *s == 0.0), "and it stays silent");
}

#[test]
fn muting_silences_the_sound_but_tracks_still_advance_and_are_announced() {
    let (tx, rx) = channel();
    let p = Pipeline::new(RATE, tx, Volume::new(0));
    let c = p.consumer();
    p.push(level_track(1, 1, 0.5));
    p.push(level_track(2, 1, 0.5));
    sleep(Duration::from_millis(150));
    let mut log = Vec::new();
    let samples = drive(&c, &rx, &mut log, |l| l.contains(&Heard::Ended(B)));
    assert_eq!(samples.len(), 2 * 2 * RATE as usize);
    assert!(samples.iter().all(|s| *s == 0.0));
    assert_eq!(
        log,
        vec![
            Heard::Audible(A),
            Heard::Ended(A),
            Heard::Audible(B),
            Heard::Ended(B)
        ]
    );
}

#[test]
fn a_volume_chosen_while_silent_applies_from_the_first_sample_of_the_next_track() {
    let (tx, _rx) = channel();
    let vol = Volume::new(100);
    let p = Pipeline::new(RATE, tx, vol.clone());
    let c = p.consumer();
    let mut buf = vec![0f32; CHUNK * 2];
    c.pull(&mut buf, 0); // nothing playing yet
    vol.set_percent(10); // the user turns it down before playing anything
    c.pull(&mut buf, 0);
    p.push(level_track(1, 2, 0.4));
    sleep(Duration::from_millis(150));
    c.pull(&mut buf, 0);
    let expected = 0.4 * gain_for_percent(10);
    assert!(
        buf.iter().all(|s| (s - expected).abs() < 1e-6),
        "no blip at the start: first samples {:?}, expected {expected}",
        &buf[..4]
    );
}

/// An idle producer sleeps until something changes instead of waking every few milliseconds (it used to run 100
/// times a second doing nothing).
#[test]
fn an_idle_producer_barely_wakes() {
    let (p, _c, _rx) = setup();
    sleep(Duration::from_millis(100));
    let before = p.producer_runs();
    sleep(Duration::from_secs(2));
    let runs = p.producer_runs() - before;
    assert!(runs <= 6, "the idle producer ran {runs} times in 2 s");
}

/// Sleeping must never delay a track that is queued: it is decoded and heard within a moment of the push, from idle
/// and again after the buffer was full.
#[test]
fn a_queued_track_is_picked_up_at_once() {
    let (p, c, _rx) = setup();
    sleep(Duration::from_millis(150)); // the producer is asleep now
    let t0 = Instant::now();
    p.push(track(1, "a_44k.wav"));
    let mut buf = vec![0f32; CHUNK * 2];
    while c.pull(&mut buf, 0) == 0 {
        assert!(
            t0.elapsed() < Duration::from_millis(250),
            "no audio {:?} after the push",
            t0.elapsed()
        );
        sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_panic_payload_becomes_text() {
    use pyxee_audio::pipeline::panic_message;
    let from_str = std::panic::catch_unwind(|| panic!("plain")).unwrap_err();
    assert_eq!(panic_message(from_str.as_ref()), "plain");
    let from_string =
        std::panic::catch_unwind(|| panic!("{}", String::from("formatted"))).unwrap_err();
    assert_eq!(panic_message(from_string.as_ref()), "formatted");
    let other = std::panic::catch_unwind(|| std::panic::panic_any(7u8)).unwrap_err();
    assert_eq!(panic_message(other.as_ref()), "unknown panic");
}

/// A pipeline whose equalizer is driven by the returned control.
fn with_eq() -> (Pipeline, Consumer, EqControl) {
    let (tx, _rx) = channel();
    let eq = EqControl::default();
    let p = Pipeline::with_controls(
        RATE,
        tx,
        Volume::default(),
        Crossfade::default(),
        eq.clone(),
    );
    let c = p.consumer();
    (p, c, eq)
}

/// Pulls device buffers for half a second (the low bands need that long to settle on a constant level) and returns
/// the last one.
fn settled(c: &Consumer) -> Vec<f32> {
    let mut buf = vec![0f32; CHUNK * 2];
    for _ in 0..50 {
        assert_eq!(c.pull(&mut buf, 0), buf.len());
    }
    buf
}

#[test]
fn the_equalizer_off_hands_the_device_the_untouched_signal_and_on_it_changes_it() {
    let (p, c, eq) = with_eq();
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    assert!(settled(&c).iter().all(|&s| s == 0.4), "off: bit for bit");

    eq.set(true, -60, &[0; BANDS]); // preamp -6 dB: the output follows within a few buffers
    let on = settled(&c);
    let want = 0.4 * 10f32.powf(-6.0 / 20.0);
    assert!(
        on.iter().all(|s| (s - want).abs() < 1e-4),
        "{:?} vs {want}",
        &on[..2]
    );

    eq.set(false, -60, &[0; BANDS]);
    assert!(
        settled(&c).iter().all(|&s| s == 0.4),
        "off again: untouched"
    );
}

#[test]
fn a_boost_is_met_by_headroom_so_a_signal_at_the_band_edges_cannot_clip() {
    let (p, c, eq) = with_eq();
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    let gains = [120; BANDS];
    eq.set(true, 0, &gains);
    // The bands peak somewhere above their own 12 dB; the output is taken down by that much (a constant level sits at
    // 0 Hz, where the bands have no say).
    let peak = (0..240) // 20 Hz up to 20 kHz, every 1/24 octave
        .map(|i| response_db(RATE, &gains, 20.0 * 2f64.powf(f64::from(i) / 24.0)))
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(peak > 12.0);
    let out = settled(&c);
    let want = 0.4 * 10f32.powf(-(peak as f32) / 20.0);
    assert!(
        out.iter().all(|s| (s - want).abs() < want * 0.1),
        "{:?} vs {want}",
        &out[..2]
    );
}

#[test]
fn a_flush_forgets_what_the_equalizer_saw() {
    let (p, c, eq) = with_eq();
    let mut gains = [0; BANDS];
    gains[0] = 120;
    eq.set(true, 0, &gains);
    p.push(level_track(1, 3, 0.4));
    sleep(Duration::from_millis(150));
    settled(&c);
    p.flush();
    let mut buf = vec![1f32; CHUNK * 2];
    assert_eq!(
        c.pull(&mut buf, 0),
        0,
        "nothing queued after a flush: silence"
    );
    assert!(buf.iter().all(|&s| s == 0.0));
}
