//! Tempo and pitch in the whole pipeline: the song time that the rest of the player lives in (position, heard events)
//! must not notice that the sound runs faster, slower or higher.

use pyxee_audio::AudioError;
use pyxee_audio::decode::SampleSource;
use pyxee_audio::eq::EqControl;
use pyxee_audio::gapless::PreparedTrack;
use pyxee_audio::pipeline::{Crossfade, PipeEvent, Pipeline, Volume};
use pyxee_audio::tune::TuneControl;
use pyxee_core::{EntryId, Heard};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::Duration;

const RATE: u32 = 48_000;
const CALLBACK: usize = 480;

/// `secs` seconds of a quiet 440 Hz tone.
struct Tone {
    frame: usize,
    total: usize,
}

impl SampleSource for Tone {
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        if self.frame >= self.total {
            return Ok(false);
        }
        let n = (self.total - self.frame).min(1024);
        for f in self.frame..self.frame + n {
            let v = 0.3 * (std::f32::consts::TAU * 440.0 * f as f32 / RATE as f32).sin();
            out.extend([v, v]);
        }
        self.frame += n;
        Ok(true)
    }
    fn seek_ms(&mut self, ms: u64) -> Result<(), AudioError> {
        self.frame = (ms as usize * RATE as usize / 1000).min(self.total);
        Ok(())
    }
}

fn setup(tempo: u32, pitch: i32) -> (Pipeline, Receiver<PipeEvent>, TuneControl) {
    let (tx, rx) = channel();
    let tune = TuneControl::default();
    tune.set(tempo, pitch);
    let p = Pipeline::with_tuning(
        RATE,
        tx,
        Volume::default(),
        Crossfade::default(),
        EqControl::default(),
        tune.clone(),
    );
    (p, rx, tune)
}

fn track(id: u64, secs: usize) -> PreparedTrack {
    let tone = Tone {
        frame: 0,
        total: secs * RATE as usize,
    };
    PreparedTrack::new(id, Box::new(tone), RATE).unwrap()
}

/// Pulls callbacks until `stop` is true; returns the output frames and the heard events (each with the output frame
/// it arrived at).
fn pull_until(
    p: &Pipeline,
    rx: &Receiver<PipeEvent>,
    mut stop: impl FnMut(usize, &[Heard]) -> bool,
) -> (usize, Vec<(usize, Heard)>) {
    let c = p.consumer();
    let mut buf = vec![0f32; CALLBACK * 2];
    let (mut frames, mut log) = (0usize, Vec::new());
    for _ in 0..200_000 {
        let n = c.pull(&mut buf, 0);
        frames += n / 2;
        while let Ok(e) = rx.try_recv() {
            if let PipeEvent::Heard(h) = e {
                log.push((frames, h));
            }
        }
        let seen: Vec<Heard> = log.iter().map(|(_, h)| *h).collect();
        if stop(frames, &seen) {
            break;
        }
        if n == 0 {
            sleep(Duration::from_millis(1)); // the producer is still decoding
        }
    }
    (frames, log)
}

#[test]
fn the_position_stays_in_song_time_while_the_sound_runs_fast() {
    let (p, rx, _) = setup(1250, 0);
    p.push(track(1, 8));
    sleep(Duration::from_millis(200));
    // Two seconds of sound (96000 frames) at 1.25x is 2.5 s of the song.
    pull_until(&p, &rx, |frames, _| frames >= 96_000);
    let (id, ms) = p.heard_position().expect("a track is playing");
    assert_eq!(id, EntryId(1));
    assert!(
        (2_380..=2_620).contains(&ms),
        "after 2 s of sound at 1.25x the song is at {ms} ms, not near 2500"
    );
}

#[test]
fn a_track_is_heard_to_its_end_when_the_sound_ends_not_before() {
    let (p, rx, _) = setup(1250, 0);
    p.push(track(1, 4));
    p.push(track(2, 2));
    sleep(Duration::from_millis(200));
    let (_, log) = pull_until(&p, &rx, |_, seen| seen.contains(&Heard::Ended(EntryId(2))));
    let at = |h: Heard| log.iter().find(|(_, x)| *x == h).map(|(f, _)| *f).unwrap();
    assert_eq!(
        log.iter().map(|(_, h)| *h).collect::<Vec<_>>(),
        vec![
            Heard::Audible(EntryId(1)),
            Heard::Ended(EntryId(1)),
            Heard::Audible(EntryId(2)),
            Heard::Ended(EntryId(2))
        ]
    );
    // 4 s of song at 1.25x is 3.2 s of sound: the end of the first track is heard at about 153600 frames, give or take
    // the stretcher's own delay at its start (it speaks a moment after the song starts) and its tail.
    let ended = at(Heard::Ended(EntryId(1)));
    assert!(
        (150_000..=160_000).contains(&ended),
        "the first track was heard to its end after {ended} frames, not near 153600"
    );
    let all = at(Heard::Ended(EntryId(2)));
    assert!(
        (230_400 - 4_000..=230_400 + 8_000).contains(&all),
        "both tracks were heard to the end after {all} frames, not near 230400"
    );
}

#[test]
fn a_skip_starts_the_next_song_at_its_start_with_the_tempo_on() {
    let (p, rx, _) = setup(800, 0);
    p.push(track(1, 8));
    sleep(Duration::from_millis(200));
    pull_until(&p, &rx, |frames, _| frames >= 48_000);
    p.flush();
    p.push(track(2, 8));
    sleep(Duration::from_millis(200));
    pull_until(&p, &rx, |frames, _| frames >= 48_000);
    let (id, ms) = p.heard_position().unwrap();
    assert_eq!(id, EntryId(2));
    // 1 s of sound at 0.8x is 0.8 s of the new song, counted from its start and not from where the old one was.
    assert!((700..=900).contains(&ms), "the new song is at {ms} ms");
}

#[test]
fn switching_tempo_on_during_a_song_keeps_the_position_continuous() {
    let (p, rx, tune) = setup(1000, 0);
    p.push(track(1, 8));
    sleep(Duration::from_millis(200));
    pull_until(&p, &rx, |frames, _| frames >= 48_000);
    let (_, before) = p.heard_position().unwrap();
    tune.set(1500, 0);
    pull_until(&p, &rx, |frames, _| frames >= 480);
    let (_, after) = p.heard_position().unwrap();
    // 10 ms of sound later the position has moved on by 10 to 20 ms of song, not jumped by the stretcher's window.
    assert!(
        after >= before && after - before < 200,
        "the position went from {before} ms to {after} ms across the switch"
    );
}
