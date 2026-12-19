//! The real engine, pipeline and player wired together, with local fixtures standing in for the network
//! and a test "device" that pulls audio. Proves what the user would hear: order, gaplessness, skipping,
//! seeking, failures, radio, and recovery from an expired stream URL.

use crate::analyzer::Analyzer;
use crate::audio_cache::AudioCache;
use crate::engine::{Engine, Host};
use crate::leveling::Leveling;
use pyxee_audio::eq::EqControl;
use pyxee_audio::gap::find_gaps;
use pyxee_audio::pipeline::{Consumer, Crossfade, Volume};
use pyxee_audio::tune::TuneControl;
use pyxee_core::{Command, Effect, EngineEvent, Origin, Player, Repeat, Track, Transport};
use pyxee_sources::local::LocalSource;
use pyxee_sources::{MusicSource, SearchFilter, SearchItem, SourceError, StreamInfo, TrackInfo};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn fixture(name: &str) -> PathBuf {
    pyxee_audio::test_fixtures().join(name)
}

fn file_track(name: &str) -> Track {
    let mut t = Track::new(
        &format!("file:{}", fixture(name).display()),
        name,
        "fixture",
    );
    t.duration_ms = Some(2000);
    t
}

struct Shared {
    notices: Mutex<Vec<String>>,
    player: Mutex<Player>,
    queue: Mutex<VecDeque<Effect>>,
    /// Every position report the engine made, in ms.
    positions: Mutex<Vec<u64>>,
    /// Prefetch outcomes the engine reported, in order ("ok" or the failure), for tests that must wait
    /// for a prefetch to finish rather than guess how long it takes.
    prefetches: Mutex<Vec<String>>,
    /// What the engine said each opened stream carries, as (queue entry id, label).
    qualities: Mutex<Vec<(u64, String)>>,
    shapes: Mutex<Vec<(u64, Vec<u8>)>>,
}

struct TestHost(Arc<Shared>);

impl Host for TestHost {
    fn engine_event(&self, e: EngineEvent) {
        if let EngineEvent::Position { ms, .. } = &e {
            self.0.positions.lock().unwrap().push(*ms);
        }
        match &e {
            EngineEvent::Prefetched { .. } => self.0.prefetches.lock().unwrap().push("ok".into()),
            EngineEvent::PrefetchFailed { failure, .. } => self
                .0
                .prefetches
                .lock()
                .unwrap()
                .push(format!("{failure:?}")),
            _ => {}
        }
        let fx = self.0.player.lock().unwrap().engine(e);
        self.0.queue.lock().unwrap().extend(fx);
    }
    fn command(&self, c: Command) {
        let fx = self.0.player.lock().unwrap().command(c);
        self.0.queue.lock().unwrap().extend(fx);
    }
    fn notice(&self, message: String) {
        self.0.notices.lock().unwrap().push(message);
    }
    fn quality(&self, id: u64, label: String) {
        self.0.qualities.lock().unwrap().push((id, label));
    }
    fn shape(&self, id: u64, bins: Vec<u8>) {
        self.0.shapes.lock().unwrap().push((id, bins));
    }
}

type Resolver = Box<dyn Fn(&str) -> Result<StreamInfo, SourceError> + Send + Sync>;

/// Local files for playback, a fixed "related" list for radio, and an overridable resolver.
struct TestSource {
    related: Vec<TrackInfo>,
    resolve: Resolver,
}

impl TestSource {
    fn local() -> Self {
        Self {
            related: Vec::new(),
            resolve: Box::new(|k| LocalSource.resolve_stream(k)),
        }
    }
}

impl MusicSource for TestSource {
    fn search(&self, _q: &str, _f: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
        Ok(Vec::new())
    }
    fn resolve_stream(&self, key: &str) -> Result<StreamInfo, SourceError> {
        (self.resolve)(key)
    }
    fn related(&self, _key: &str, count: usize) -> Result<Vec<TrackInfo>, SourceError> {
        Ok(self.related.iter().take(count).cloned().collect())
    }
    fn suggest(&self, _p: &str) -> Result<Vec<String>, SourceError> {
        Ok(Vec::new())
    }
    fn supported_filters(&self) -> Vec<SearchFilter> {
        Vec::new()
    }
}

/// The test device consumes audio this many times faster than real time. Pacing it (instead of
/// draining as fast as possible) keeps wall-clock behaviour, like position updates, meaningful.
const DEVICE_SPEED: f64 = 6.0;

struct Rig {
    volume: Volume,
    /// How many times faster than real time the device consumes audio (see `DEVICE_SPEED`).
    speed: f64,
    budget_frames: f64,
    last_step: Instant,
    shared: Arc<Shared>,
    engine: Engine,
    consumer: Consumer,
    samples: Vec<f32>,
    audible_log: Vec<Option<u64>>,
    /// How many samples the device had taken when each `audible_log` entry appeared.
    audible_at_samples: Vec<usize>,
    /// How many samples the device had taken each time it asked for sound mid-song and got less (an underrun: the
    /// pipeline fades out and back in there, see `CUT_FADE_MS`).
    short_at_samples: Vec<usize>,
    effects: Vec<Effect>,
}

impl Rig {
    fn new(source: impl MusicSource + 'static) -> Self {
        let volume = Volume::default();
        let shared = Arc::new(Shared {
            notices: Mutex::new(Vec::new()),
            player: Mutex::new(Player::new(3)),
            queue: Mutex::new(VecDeque::new()),
            positions: Mutex::new(Vec::new()),
            prefetches: Mutex::new(Vec::new()),
            qualities: Mutex::new(Vec::new()),
            shapes: Mutex::new(Vec::new()),
        });
        let engine = Engine::new(
            Arc::new(TestHost(shared.clone())),
            Arc::new(source),
            48_000,
            volume.clone(),
            Crossfade::default(),
            EqControl::default(),
            TuneControl::default(),
        );
        let consumer = engine.consumer();
        Self {
            volume,
            speed: DEVICE_SPEED,
            budget_frames: 0.0,
            last_step: Instant::now(),
            shared,
            engine,
            consumer,
            samples: Vec::new(),
            audible_log: Vec::new(),
            audible_at_samples: Vec::new(),
            short_at_samples: Vec::new(),
            effects: Vec::new(),
        }
    }

    fn cmd(&mut self, c: Command) {
        let fx = self.shared.player.lock().unwrap().command(c);
        self.shared.queue.lock().unwrap().extend(fx);
    }

    fn snapshot(&self) -> pyxee_core::Snapshot {
        self.shared.player.lock().unwrap().snapshot()
    }

    fn entry_ids(&self) -> Vec<u64> {
        self.shared
            .player
            .lock()
            .unwrap()
            .queue()
            .entries()
            .iter()
            .map(|e| e.id.0)
            .collect()
    }

    /// One tick of the world: deliver effects, let the engine work, and let the "device" take a buffer.
    fn step(&mut self) {
        loop {
            let next = self.shared.queue.lock().unwrap().pop_front();
            let Some(e) = next else { break };
            self.effects.push(e.clone());
            self.engine.handle(e);
        }
        self.engine.poll();
        let now = Instant::now();
        self.budget_frames +=
            now.duration_since(self.last_step).as_secs_f64() * 48_000.0 * self.speed;
        self.last_step = now;
        let frames = (self.budget_frames as usize).min(480);
        let mut buf = [0f32; 960];
        let n = if frames > 0 {
            self.consumer.pull(&mut buf[..frames * 2], 0)
        } else {
            0
        };
        self.budget_frames -= (n / 2) as f64;
        self.budget_frames = self.budget_frames.min(4_800.0); // no catching up after a stall
        if n < frames * 2
            && !self.samples.is_empty()
            && self.short_at_samples.last() != Some(&self.samples.len())
        {
            self.short_at_samples.push(self.samples.len());
        }
        self.samples.extend_from_slice(&buf[..n]);
        if n == 0 {
            sleep(Duration::from_millis(1));
        }
        let a = self.snapshot().audible.map(|i| i.0);
        if self.audible_log.last() != Some(&a) {
            self.audible_log.push(a);
            self.audible_at_samples.push(self.samples.len());
        }
    }

    fn run_until(&mut self, secs: u64, cond: impl Fn(&Rig) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline {
            self.step();
            if cond(self) {
                return true;
            }
        }
        false
    }

    /// Lets real time pass (the engine throttles position updates by wall clock).
    fn run_for(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.step();
        }
    }

    fn start_tracks(&self) -> usize {
        self.effects
            .iter()
            .filter(|e| matches!(e, Effect::StartTrack { .. }))
            .count()
    }
}

#[test]
fn two_tracks_play_in_order_gaplessly_and_playback_ends() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    assert_eq!(
        r.snapshot().audible,
        None,
        "nothing is audible before audio reaches the device"
    );
    assert!(
        r.run_until(15, |r| r.snapshot().transport == Transport::Idle
            && r.audible_log.len() >= 3)
    );

    let ids = r.entry_ids();
    assert_eq!(r.audible_log, vec![None, Some(ids[0]), Some(ids[1]), None]);
    assert_eq!(
        r.start_tracks(),
        1,
        "the second track continued gaplessly from its prefetch"
    );
    assert_eq!(
        r.samples.len(),
        2 * 2 * 96_000,
        "every frame of both tracks was played"
    );
    assert!(
        find_gaps(&r.samples, 2, 1e-3, 8).is_empty(),
        "silence between or inside tracks"
    );
}

#[test]
fn skipping_stops_the_old_audio_and_the_old_track_never_returns() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![
            file_track("a_44k.wav"),
            file_track("b_48k.wav"),
            file_track("a_44k.flac"),
        ],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    for _ in 0..30 {
        r.step();
    }
    let before = r.samples.len();
    r.cmd(Command::Next);
    let ids = r.entry_ids();
    let second = Some(ids[1]);
    assert!(r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == second));
    // The first track was cut off for good: it never becomes audible again.
    assert_eq!(r.audible_log, vec![None, Some(ids[0]), None, Some(ids[1])]);
    assert!(r.samples.len() > before);
}

#[test]
fn on_a_metered_connection_the_next_song_waits_until_ahead_is_allowed() {
    let first_url = serve(
        make_wav(30),
        0,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    );
    let asked_next = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&asked_next);
    let mut r = Rig::new(TestSource {
        related: Vec::new(),
        resolve: Box::new(move |k| match k {
            "yt:meteredfirst" => Ok(StreamInfo {
                url: first_url.clone(),
                ext: "wav".into(),
                ..Default::default()
            }),
            other => {
                asked.fetch_add(1, Ordering::SeqCst);
                LocalSource.resolve_stream(other)
            }
        }),
    });
    let fetch_ahead = pyxee_shell::fetch_ahead::FetchAhead::new();
    fetch_ahead.set_metered(true);
    r.engine.set_fetch_ahead(fetch_ahead.clone());
    r.speed = 1.0;
    r.cmd(Command::SetAutoplay(false));
    let mut first = Track::new("yt:meteredfirst", "Long first", "x");
    first.duration_ms = Some(30_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![first, file_track("a_44k.flac")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    // Long enough for a prefetch to have been asked for and finished, had it run.
    r.run_until(2, |_| false);
    assert_eq!(
        asked_next.load(Ordering::SeqCst),
        0,
        "nothing was opened ahead"
    );
    assert!(r.shared.prefetches.lock().unwrap().is_empty());
    r.engine.change_rate(44_100);
    r.cmd(Command::Seek(1_000));
    r.run_until(1, |_| false);
    assert_eq!(
        asked_next.load(Ordering::SeqCst),
        0,
        "rate and seek still respect metering"
    );
    // Back on Wi-Fi: the waiting prefetch runs by itself.
    fetch_ahead.set_metered(false);
    assert!(
        r.run_until(10, |r| !r.shared.prefetches.lock().unwrap().is_empty()),
        "the prefetch did not start once allowed"
    );
    assert_eq!(*r.shared.prefetches.lock().unwrap(), vec!["ok".to_string()]);
    assert_eq!(asked_next.load(Ordering::SeqCst), 1);
}

#[test]
fn the_next_song_the_player_is_waiting_for_is_resolved_in_the_foreground() {
    let priorities = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&priorities);
    let mut r = Rig::new(TestSource {
        related: Vec::new(),
        resolve: Box::new(move |k| {
            seen.lock()
                .unwrap()
                .push(pyxee_sources::gate::in_background());
            LocalSource.resolve_stream(k)
        }),
    });
    // Metered: nothing is opened ahead, so the second song is asked for when the first ends and the player waits.
    let fetch_ahead = pyxee_shell::fetch_ahead::FetchAhead::new();
    fetch_ahead.set_metered(true);
    r.engine.set_fetch_ahead(fetch_ahead);
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    let ids = r.entry_ids();
    assert!(r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[1])));
    let priorities = priorities.lock().unwrap();
    assert!(priorities.len() >= 2, "{priorities:?}");
    assert!(
        priorities.iter().all(|background| !background),
        "a song the player waits for went to the back of the line: {priorities:?}"
    );
}

#[test]
fn metered_playback_advances_without_a_manual_skip() {
    let mut r = Rig::new(LocalSource);
    r.engine
        .set_fetch_ahead(pyxee_shell::fetch_ahead::FetchAhead::for_platform(true));
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.flac"), file_track("a_44k.flac")],
        start: 0,
    });
    let ids = r.entry_ids();
    assert!(r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[1])));
}

#[test]
fn on_a_metered_connection_the_next_song_is_opened_when_it_is_reached() {
    let mut r = Rig::new(LocalSource);
    let fetch_ahead = pyxee_shell::fetch_ahead::FetchAhead::new();
    fetch_ahead.set_metered(true);
    r.engine.set_fetch_ahead(fetch_ahead);
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.flac"), file_track("a_44k.flac")],
        start: 0,
    });
    let ids = r.entry_ids();
    assert!(r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[0])));
    r.cmd(Command::Next);
    assert!(
        r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[1])),
        "the next song still plays, opened when it is reached: {:?}",
        r.snapshot()
    );
    assert!(r.shared.prefetches.lock().unwrap().is_empty());
}

#[test]
fn skipping_to_the_prefetched_song_starts_it_at_once_without_opening_it_again() {
    // Three requests are what opening and playing this song takes once (the probe and one chunk, with one to spare).
    // After that the server refuses everything, as an expired address does: a skip that opened the song again would
    // be refused at its chunk request and the song would fail instead of becoming audible.
    let url = serve(
        make_wav(2),
        3,
        Arc::new(AtomicBool::new(false)),
        Duration::ZERO,
    );
    // The song that plays first must be long: the pipeline decodes only a couple of seconds ahead, and once a
    // short song is fully decoded it moves on to the queued one, which is then no longer "waiting" to be skipped
    // to. A long song keeps the prefetched one queued, as in real listening.
    let first_url = serve(
        make_wav(30),
        0,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    );
    let mut r = Rig::new(TestSource {
        related: Vec::new(),
        resolve: Box::new(move |k| match k {
            "yt:prefetchedskip" => Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                ..Default::default()
            }),
            "yt:longfirst" => Ok(StreamInfo {
                url: first_url.clone(),
                ext: "wav".into(),
                ..Default::default()
            }),
            _ => LocalSource.resolve_stream(k),
        }),
    });
    // Real time, so the first song is still playing when the skip comes.
    r.speed = 1.0;
    r.cmd(Command::SetAutoplay(false));
    let mut first = Track::new("yt:longfirst", "Long first", "x");
    first.duration_ms = Some(30_000);
    let mut streamed = Track::new("yt:prefetchedskip", "Streamed", "x");
    streamed.duration_ms = Some(2_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![first, streamed, file_track("a_44k.flac")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    // Wait for the engine to report the next song as prefetched (how long that takes depends on the
    // machine), so that skipping really is the "already open" case this test is about.
    assert!(
        r.run_until(10, |r| !r.shared.prefetches.lock().unwrap().is_empty()),
        "no prefetch outcome: {:?}",
        r.snapshot()
    );
    assert_eq!(
        *r.shared.prefetches.lock().unwrap(),
        vec!["ok".to_string()],
        "the next song must prefetch cleanly"
    );
    r.cmd(Command::Next);
    let ids = r.entry_ids();
    let second = Some(ids[1]);
    assert!(
        r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == second),
        "{:?}\naudible_log: {:?}\nprefetches: {:?}\nnotices: {:?}\neffects: {:?}",
        r.snapshot(),
        r.audible_log,
        r.shared.prefetches.lock().unwrap(),
        r.shared.notices.lock().unwrap(),
        r.effects
    );
    assert_eq!(r.audible_log, vec![None, Some(ids[0]), None, Some(ids[1])]);
    // The song after it is prefetched in turn and follows, so nothing broke the queue.
    assert!(r.run_until(20, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[2])));
}

#[test]
fn skipping_to_a_prefetched_song_the_decoder_already_reached_does_not_open_it_again_either() {
    // A short first song: the pipeline decodes a couple of seconds ahead, so by the time of the skip the prefetched
    // song may be the one being decoded rather than one waiting in the queue. It is open all the same, and the
    // skip takes it back to its start in place. The server allows what opening and playing it once takes; any
    // second open is refused, and the song would fail instead of becoming audible.
    let url = serve(
        make_wav(2),
        3,
        Arc::new(AtomicBool::new(false)),
        Duration::ZERO,
    );
    let mut r = Rig::new(TestSource {
        related: Vec::new(),
        resolve: Box::new(move |k| {
            if k == "yt:decoderahead" {
                Ok(StreamInfo {
                    url: url.clone(),
                    ext: "wav".into(),
                    ..Default::default()
                })
            } else {
                LocalSource.resolve_stream(k)
            }
        }),
    });
    r.speed = 1.0;
    r.cmd(Command::SetAutoplay(false));
    let mut streamed = Track::new("yt:decoderahead", "Streamed", "x");
    streamed.duration_ms = Some(2_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), streamed, file_track("a_44k.flac")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    assert!(
        r.run_until(10, |r| !r.shared.prefetches.lock().unwrap().is_empty()),
        "no prefetch outcome: {:?}",
        r.snapshot()
    );
    r.cmd(Command::Next);
    let ids = r.entry_ids();
    let second = Some(ids[1]);
    assert!(
        r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == second),
        "{:?}\naudible_log: {:?}\nprefetches: {:?}\nnotices: {:?}",
        r.snapshot(),
        r.audible_log,
        r.shared.prefetches.lock().unwrap(),
        r.shared.notices.lock().unwrap()
    );
    assert_eq!(r.audible_log, vec![None, Some(ids[0]), None, Some(ids[1])]);
}

#[test]
fn a_song_kept_from_an_earlier_play_starts_without_resolving_or_any_network() {
    let dir = std::env::temp_dir().join(format!("pyxee-keptsong-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let kept = Arc::new(AudioCache::open(Some(dir), None));
    // The cache is off until a limit is chosen.
    kept.set_limit_mb(256).unwrap();
    let bytes = std::fs::read(fixture("a_48k.webm")).unwrap();
    kept.store("yt:aaaaaaaaaaa", "webm", &[Arc::new(bytes)]);
    assert!(
        kept.lookup("yt:aaaaaaaaaaa").is_some(),
        "the fixture was kept"
    );

    let resolves = Arc::new(AtomicUsize::new(0));
    let counted = resolves.clone();
    let mut r = Rig::new(TestSource {
        related: Vec::new(),
        // Offline: if the engine asked for the address, the song could not play.
        resolve: Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Err(SourceError::Offline)
        }),
    });
    r.engine.set_audio_cache(kept);
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![Track::new("yt:aaaaaaaaaaa", "Kept", "x")],
        start: 0,
    });
    assert!(
        r.run_until(10, |r| r.snapshot().audible.is_some()),
        "{:?}\nnotices: {:?}",
        r.snapshot(),
        r.shared.notices.lock().unwrap()
    );
    assert_eq!(
        resolves.load(Ordering::SeqCst),
        0,
        "the address was never asked for"
    );
}

#[test]
fn pause_freezes_the_position_and_resume_continues() {
    let mut r = Rig::new(TestSource::local());
    // Real-time device: at DEVICE_SPEED the 2 s fixture would be over before the test is done with it.
    r.speed = 1.0;
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    // Positions are reported once per whole second of the song, so pause early: the next report is a second away.
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    r.run_for(150);
    r.cmd(Command::Pause);
    r.step();
    // The pause itself reports exactly where it stopped; after that nothing moves.
    r.run_for(100);
    let (at, played) = (r.snapshot().position_ms, r.samples.len());
    assert!(
        at >= 100,
        "the pause reports the heard position, not the last second's ({at} ms)"
    );
    r.run_for(1_200);
    assert_eq!(
        r.snapshot().position_ms,
        at,
        "the position does not move while paused"
    );
    assert_eq!(
        r.samples.len(),
        played,
        "no audio reaches the device while paused"
    );
    r.cmd(Command::Resume);
    assert!(
        r.run_until(10, |r| r.snapshot().position_ms >= 1_000),
        "the position advances again after Resume (was {at} ms)"
    );
}

#[test]
fn the_position_is_reported_once_per_whole_second_and_not_while_paused() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")], // 2 s
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    let reports = r.shared.positions.lock().unwrap().clone();
    let seconds: Vec<u64> = reports.iter().map(|ms| ms / 1000).collect();
    let mut distinct = seconds.clone();
    distinct.dedup();
    assert_eq!(seconds, distinct, "never twice in one second: {reports:?}");
    assert!(
        reports.len() <= 3 && reports.windows(2).all(|w| w[0] < w[1]),
        "about one report per second of a 2 s song, in order: {reports:?}"
    );
}

#[test]
fn a_seek_after_pausing_and_starting_another_song_is_not_silent() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    r.cmd(Command::Pause);
    r.step();
    // Another song is started while the first one is paused, and it plays.
    r.cmd(Command::Next);
    let second = Some(r.entry_ids()[1]);
    assert!(r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == second));
    // Seeking it must not leave the pipeline paused.
    let before = r.samples.len();
    r.cmd(Command::Seek(500));
    assert!(
        r.run_until(5, |r| r.samples.len() > before + 9_600),
        "no audio reached the device after the seek: the pipeline stayed paused"
    );
}

#[test]
fn seeking_restarts_at_the_offset_and_the_position_follows() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    // Playing (the first position report, at 0 s, comes with it).
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    r.run_for(100);
    let id = r.entry_ids()[0];
    r.cmd(Command::Seek(1500));
    let before = r.samples.len();
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    let after_seek = (r.samples.len() - before) / 2;
    assert!(
        (0.45..0.6).contains(&(after_seek as f64 / 48_000.0)),
        "about 0.5 s of audio should remain after seeking to 1.5 s, got {after_seek} frames"
    );
    assert_eq!(
        r.audible_log.iter().filter(|a| **a == Some(id)).count(),
        1,
        "a seek is not a new track"
    );
}

#[test]
fn a_seek_reuses_the_open_stream_instead_of_asking_the_server_again() {
    let resolves = Arc::new(AtomicUsize::new(0));
    // Three requests cover the download (the probe and two ranges). After that the server
    // refuses everything, as an expired address does: a seek that opened the stream again would be refused at its
    // first request and the song would be resolved a second time.
    let url = serve(
        make_wav(10),
        3,
        Arc::new(AtomicBool::new(false)),
        Duration::ZERO,
    );
    let mut r = Rig::new(resolving_in_turn(vec![url], resolves.clone()));
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:seekinplace", "Long song", "x");
    t.duration_ms = Some(10_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    let id = r.entry_ids()[0];
    assert!(
        r.run_until(30, |r| r.snapshot().position_ms >= 1_500),
        "{:?}",
        r.snapshot()
    );
    r.cmd(Command::Seek(6_000));
    let before = r.samples.len();
    assert!(
        r.run_until(30, |r| r.snapshot().transport == Transport::Idle),
        "{:?}",
        r.snapshot()
    );
    let after_seek = (r.samples.len() - before) / 2;
    assert!(
        (3.9..4.4).contains(&(after_seek as f64 / 48_000.0)),
        "about 4 s of the song remain after seeking to 6 s, got {after_seek} frames"
    );
    assert_eq!(
        resolves.load(Ordering::SeqCst),
        1,
        "the seek went on in the open stream: nothing was resolved or requested again"
    );
    assert_eq!(
        r.audible_log.iter().filter(|a| **a == Some(id)).count(),
        1,
        "a seek is not a new track"
    );
}

#[test]
fn an_unplayable_track_is_skipped_and_the_next_one_plays() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    let missing = Track::new(
        &format!(
            "file:{}",
            std::env::temp_dir()
                .join("definitely_missing.mp3")
                .display()
        ),
        "Missing",
        "x",
    );
    r.cmd(Command::PlayTracks {
        tracks: vec![missing, file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    let ids = r.entry_ids();
    assert_eq!(r.snapshot().audible.map(|i| i.0), Some(ids[1]));
}

#[test]
fn a_song_whose_loading_panics_is_skipped_instead_of_loading_for_ever() {
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(|k| {
            assert!(!k.contains("a_44k"), "a bug in a parser");
            LocalSource.resolve_stream(k)
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    let ids = r.entry_ids();
    assert_eq!(r.snapshot().audible.map(|i| i.0), Some(ids[1]));
}

#[test]
fn a_service_that_is_offline_stops_on_the_track_with_a_retry() {
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(|_| Err(SourceError::Offline)),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(5, |r| matches!(
        r.snapshot().transport,
        Transport::Failed { .. }
    )));
    let ids = r.entry_ids();
    assert!(
        matches!(r.snapshot().transport, Transport::Failed { id, .. } if id.0 == ids[0]),
        "does not burn through the queue"
    );
}

#[test]
fn autoplay_radio_keeps_music_going_after_the_queue_runs_out() {
    let related = vec![
        TrackInfo {
            key: format!("file:{}", fixture("b_48k.wav").display()),
            title: "R1".into(),
            artist: "radio".into(),
            duration_ms: Some(2000),
            thumbnail: None,
            album: None,
        },
        TrackInfo {
            key: format!("file:{}", fixture("b_48k.mp3").display()),
            title: "R2".into(),
            artist: "radio".into(),
            duration_ms: Some(2000),
            thumbnail: None,
            album: None,
        },
    ];
    let mut r = Rig::new(TestSource {
        related,
        ..TestSource::local()
    });
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    assert!(r.run_until(20, |r| r.audible_log.iter().flatten().count() >= 3));
    let radio: Vec<_> = {
        let p = r.shared.player.lock().unwrap();
        p.queue()
            .entries()
            .iter()
            .filter(|e| e.origin == Origin::Radio)
            .map(|e| e.id.0)
            .collect()
    };
    assert_eq!(radio.len(), 2);
    let played: Vec<u64> = r.audible_log.iter().flatten().copied().collect();
    assert!(
        played.contains(&radio[0]),
        "the first radio track played: {played:?}"
    );
    assert_eq!(
        find_gaps(&r.samples, 2, 1e-3, 8),
        [] as [pyxee_audio::gap::Gap; 0]
    );
}

#[test]
fn repeat_one_loops_a_track_gaplessly() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    r.cmd(Command::SetRepeat(Repeat::One));
    assert!(r.run_until(20, |r| r.samples.len() >= 2 * 2 * 96_000 * 2 + 4800));
    assert_eq!(r.start_tracks(), 1);
    assert!(
        find_gaps(&r.samples, 2, 1e-3, 8).is_empty(),
        "the loop point is seamless"
    );
}

// ---- expired stream URL, mid-play -------------------------------------------------------------

fn make_wav(secs: usize) -> Vec<u8> {
    let frames = 48_000 * secs;
    let data_len = (frames * 4) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&192_000u32.to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let v =
            ((i as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.5 * 32767.0) as i16;
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

/// Serves `body` with range requests, each answer taking `delay`. Until `healthy` is set, only the first `allow` requests succeed;
/// the rest get 403, like a stream URL that expired part-way through a song.
fn serve(body: Vec<u8>, allow: usize, healthy: Arc<AtomicBool>, delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            sleep(delay); // a slow network
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            if !healthy.load(Ordering::SeqCst) && n > allow {
                let _ = s.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            let text = String::from_utf8_lossy(&req).to_string();
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, e) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            let to: usize = e
                .trim()
                .parse::<usize>()
                .unwrap_or(body.len() - 1)
                .min(body.len() - 1);
            let part = &body[from..=to];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(part);
        }
    });
    format!("http://{addr}/track.wav")
}

#[test]
fn an_expired_stream_url_mid_song_is_re_resolved_and_playback_continues_without_a_restart() {
    let healthy = Arc::new(AtomicBool::new(false));
    let url = serve(make_wav(20), 3, healthy.clone(), Duration::ZERO);
    let resolves = Arc::new(AtomicUsize::new(0));
    let (r2, h2) = (resolves.clone(), healthy.clone());
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            if r2.fetch_add(1, Ordering::SeqCst) >= 1 {
                h2.store(true, Ordering::SeqCst); // the second resolve returns a fresh, working URL
            }
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                acodec: None,
                abr_kbps: None,
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:expiring", "Long song", "x");
    t.duration_ms = Some(20_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });

    assert!(
        r.run_until(30, |r| r.snapshot().transport == Transport::Idle
            && r.audible_log.len() >= 3),
        "{:?}",
        r.snapshot()
    );

    assert_eq!(
        resolves.load(Ordering::SeqCst),
        2,
        "resolved again after the URL was rejected"
    );
    let starts: Vec<u64> = r
        .effects
        .iter()
        .filter_map(|e| {
            if let Effect::StartTrack { start_ms, .. } = e {
                Some(*start_ms)
            } else {
                None
            }
        })
        .collect();
    // The download swaps in the fresh address while the song plays on from what had arrived: no second start.
    assert_eq!(starts, [0], "one start, no restart");
    let secs = r.samples.len() as f64 / 2.0 / 48_000.0;
    assert!(
        (19.5..20.6).contains(&secs),
        "the whole song was heard once, {secs:.2} s"
    );
    assert_eq!(
        find_gaps(&r.samples, 2, 1e-3, 8),
        [] as [pyxee_audio::gap::Gap; 0]
    );
}

/// A source whose n-th resolve returns `urls[min(n, last)]`; counts the resolves.
fn resolving_in_turn(urls: Vec<String>, resolves: Arc<AtomicUsize>) -> TestSource {
    TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            let n = resolves.fetch_add(1, Ordering::SeqCst);
            Ok(StreamInfo {
                url: urls[n.min(urls.len() - 1)].clone(),
                ext: "wav".into(),
                ..Default::default()
            })
        }),
    }
}

fn refusing_server() -> String {
    serve(
        make_wav(2),
        0,
        Arc::new(AtomicBool::new(false)),
        Duration::ZERO,
    )
}

fn working_server() -> String {
    serve(
        make_wav(2),
        usize::MAX,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    )
}

fn play_one(r: &mut Rig, key: &str) {
    let mut t = Track::new(key, "Song", "x");
    t.duration_ms = Some(2_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
}

#[test]
fn a_url_refused_at_once_is_re_resolved_and_only_the_working_url_is_remembered() {
    let resolves = Arc::new(AtomicUsize::new(0));
    let src = resolving_in_turn(vec![refusing_server(), working_server()], resolves.clone());
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    play_one(&mut r, "yt:picky");
    assert!(
        r.run_until(20, |r| r.snapshot().transport == Transport::Idle
            && r.samples.len() >= 180_000),
        "{:?}",
        r.snapshot()
    );
    assert_eq!(
        resolves.load(Ordering::SeqCst),
        2,
        "the refused URL was replaced by one fresh resolve"
    );

    // Playing it again must use the remembered (working) URL: no third resolve.
    let heard = r.samples.len();
    play_one(&mut r, "yt:picky");
    assert!(
        r.run_until(20, |r| r.snapshot().transport == Transport::Idle
            && r.samples.len() >= heard + 180_000),
        "{:?}",
        r.snapshot()
    );
    assert_eq!(resolves.load(Ordering::SeqCst), 2, "served from the cache");
}

#[test]
fn when_every_url_is_refused_the_song_fails_with_the_status_and_a_retry_resolves_afresh() {
    let resolves = Arc::new(AtomicUsize::new(0));
    // Resolves 1 and 2 are refused (the first attempt and its single re-resolve); the third works.
    let src = resolving_in_turn(
        vec![refusing_server(), refusing_server(), working_server()],
        resolves.clone(),
    );
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    play_one(&mut r, "yt:picky");
    assert!(
        r.run_until(20, |r| matches!(
            r.snapshot().transport,
            Transport::Failed { .. }
        )),
        "{:?}",
        r.snapshot()
    );
    assert_eq!(
        resolves.load(Ordering::SeqCst),
        2,
        "one re-resolve, no loop"
    );
    assert!(
        matches!(
            r.snapshot().transport,
            Transport::Failed {
                failure: pyxee_core::Failure::Expired(Some(403)),
                ..
            }
        ),
        "{:?}",
        r.snapshot().transport
    );
    assert!(
        r.notices()
            .iter()
            .any(|n| n.contains("YouTube refused to send it (HTTP 403)")),
        "{:?}",
        r.notices()
    );

    // Retry must not be handed the refused URL from the cache.
    r.cmd(Command::Retry);
    assert!(
        r.run_until(20, |r| r.snapshot().transport == Transport::Idle
            && r.samples.len() >= 180_000),
        "{:?}",
        r.snapshot()
    );
    assert_eq!(resolves.load(Ordering::SeqCst), 3);
}

#[test]
fn the_streams_own_metadata_fills_in_artist_length_and_cover_in_the_queue() {
    let url = working_server();
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                meta: pyxee_sources::StreamMeta {
                    title: None,
                    artist: Some("Lowtide".into()),
                    duration_secs: Some(2.0),
                    thumbnail: Some("https://big/cover.jpg".into()),
                    loudness_db: None,
                },
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    // What a songs-only search gives: no artist, no length, a small cover.
    let mut t = Track::new("yt:bare", "Neon Harbor", pyxee_core::UNKNOWN_ARTIST);
    t.thumbnail = Some("https://i.ytimg.com/vi/bare/hqdefault.jpg".into());
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(
        r.run_until(20, |r| r.snapshot().transport == Transport::Idle
            && r.samples.len() >= 180_000)
    );
    let player = r.shared.player.lock().unwrap();
    let entry = &player.queue().entries()[0].track;
    assert_eq!(entry.artist, "Lowtide");
    assert_eq!(entry.duration_ms, Some(2_000));
    assert_eq!(entry.thumbnail.as_deref(), Some("https://big/cover.jpg"));
}

/// A source that knows one entry's song version, and counts how often it is asked.
struct VersionSource {
    inner: TestSource,
    version: Option<TrackInfo>,
    asked: Arc<AtomicUsize>,
}

impl MusicSource for VersionSource {
    fn search(&self, q: &str, f: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
        self.inner.search(q, f)
    }
    fn resolve_stream(&self, key: &str) -> Result<StreamInfo, SourceError> {
        self.inner.resolve_stream(key)
    }
    fn related(&self, key: &str, count: usize) -> Result<Vec<TrackInfo>, SourceError> {
        self.inner.related(key, count)
    }
    fn suggest(&self, p: &str) -> Result<Vec<String>, SourceError> {
        self.inner.suggest(p)
    }
    fn supported_filters(&self) -> Vec<SearchFilter> {
        Vec::new()
    }
    fn song_version(
        &self,
        _key: &str,
        _title: &str,
        _artist: &str,
    ) -> Result<Option<TrackInfo>, SourceError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(self.version.clone())
    }
}

const ALBUM_ART: &str = "https://lh3.googleusercontent.com/benotnobody=w544-h544";
const UPLOAD_STILL: &str = "https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg";

fn song_version(key: &str) -> TrackInfo {
    TrackInfo {
        key: key.into(),
        title: "A Thousand Miles".into(),
        artist: "Vanessa Carlton".into(),
        duration_ms: Some(237_000),
        thumbnail: Some(ALBUM_ART.into()),
        album: None,
    }
}

struct Played {
    rig: Rig,
    asked: Arc<AtomicUsize>,
    /// The keys whose streams were opened, in order.
    opened: Arc<Mutex<Vec<String>>>,
}

/// Plays one entry `title` (key `yt:abcdefghijk`, cover `own`) to its end with a source whose song version for it is
/// `version`; the stream itself repeats the video's thumbnail.
fn play_entry(title: &str, own: Option<&str>, version: Option<TrackInfo>) -> Played {
    let url = working_server();
    let asked = Arc::new(AtomicUsize::new(0));
    let opened = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&opened);
    let inner = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |key| {
            log.lock().unwrap().push(key.to_string());
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                meta: pyxee_sources::StreamMeta {
                    thumbnail: Some(UPLOAD_STILL.into()),
                    ..Default::default()
                },
                ..Default::default()
            })
        }),
    };
    let mut rig = Rig::new(VersionSource {
        inner,
        version,
        asked: Arc::clone(&asked),
    });
    rig.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:abcdefghijk", title, "Vanessa Carlton");
    t.thumbnail = own.map(str::to_string);
    rig.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(
        rig.run_until(20, |r| r.snapshot().transport == Transport::Idle
            && r.samples.len() >= 180_000)
    );
    Played { rig, asked, opened }
}

fn entry_now(r: &Rig) -> Track {
    let player = r.shared.player.lock().unwrap();
    player.queue().entries()[0].track.clone()
}

#[test]
fn a_music_video_plays_as_its_song_version_and_the_entry_becomes_that_song() {
    let p = play_entry(
        "A Thousand Miles (Official Video)",
        Some(UPLOAD_STILL),
        Some(song_version("yt:songversion")),
    );
    let entry = entry_now(&p.rig);
    assert_eq!(
        (
            entry.key.as_str(),
            entry.title.as_str(),
            entry.thumbnail.as_deref()
        ),
        ("yt:songversion", "A Thousand Miles", Some(ALBUM_ART))
    );
    assert_eq!(
        p.opened.lock().unwrap().as_slice(),
        ["yt:songversion"],
        "the song's stream is the one opened, never the video's"
    );
    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_song_saved_with_its_uploads_thumbnail_gets_its_album_art_back() {
    // A song restored from the last session with a wrong picture: it is its own song version.
    let p = play_entry(
        "A Thousand Miles",
        Some(UPLOAD_STILL),
        Some(song_version("yt:abcdefghijk")),
    );
    let entry = entry_now(&p.rig);
    assert_eq!(
        (entry.key.as_str(), entry.thumbnail.as_deref()),
        ("yt:abcdefghijk", Some(ALBUM_ART))
    );
    assert_eq!(p.opened.lock().unwrap().as_slice(), ["yt:abcdefghijk"]);
}

#[test]
fn a_song_from_a_compilation_plays_as_the_artists_own_release() {
    // The entry is the song as a compilation lists it: real album art, but the compilation's.
    let compilation = "https://lh3.googleusercontent.com/2000s-chill=w544-h544";
    let p = play_entry(
        "A Thousand Miles",
        Some(compilation),
        Some(song_version("yt:songversion")),
    );
    let entry = entry_now(&p.rig);
    assert_eq!(
        (entry.key.as_str(), entry.thumbnail.as_deref()),
        ("yt:songversion", Some(ALBUM_ART))
    );
    assert_eq!(p.opened.lock().unwrap().as_slice(), ["yt:songversion"]);
    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_song_from_a_folder_on_this_computer_is_never_looked_up() {
    let asked = Arc::new(AtomicUsize::new(0));
    let mut r = Rig::new(VersionSource {
        inner: TestSource::local(),
        version: Some(song_version("yt:songversion")),
        asked: Arc::clone(&asked),
    });
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    assert!(r.run_until(20, |r| r.snapshot().transport == Transport::Idle));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    let player = r.shared.player.lock().unwrap();
    assert!(player.queue().entries()[0].track.key.starts_with("file:"));
}

#[test]
fn a_video_with_no_song_version_plays_as_it_is() {
    let p = play_entry("A Thousand Miles (Live at Paste)", Some(UPLOAD_STILL), None);
    let entry = entry_now(&p.rig);
    assert_eq!(
        (entry.key.as_str(), entry.thumbnail.as_deref()),
        ("yt:abcdefghijk", Some(UPLOAD_STILL))
    );
    assert_eq!(p.opened.lock().unwrap().as_slice(), ["yt:abcdefghijk"]);
    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
}

#[test]
fn core_and_sources_agree_on_what_a_video_still_is() {
    for url in [
        ALBUM_ART,
        UPLOAD_STILL,
        "https://i9.ytimg.com/vi_webp/x/y.webp",
        "https://i.ytimg.com/an_webp/x/y.webp",
        "http://i.ytimg.com/vi/x/y.jpg",
        "https://evil.example/i.ytimg.com/vi/x",
        "",
    ] {
        assert_eq!(
            pyxee_core::is_video_still(url),
            pyxee_sources::cover::is_video_still(url),
            "{url}"
        );
    }
}

#[test]
fn the_unknown_artist_text_is_the_same_in_core_and_sources() {
    assert_eq!(pyxee_core::UNKNOWN_ARTIST, pyxee_sources::UNKNOWN_ARTIST);
}

#[test]
fn seeking_never_lets_the_next_track_play_first() {
    // Re-opening the current track at the seek offset is slow over a network, while the next track
    // (already known) is prepared quickly. The next track must still wait its turn.
    let url = serve(
        make_wav(10),
        usize::MAX,
        Arc::new(AtomicBool::new(true)),
        Duration::from_millis(250),
    );
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |key| {
            if key == "yt:slow" {
                Ok(StreamInfo {
                    url: url.clone(),
                    ext: "wav".into(),
                    acodec: None,
                    abr_kbps: None,
                    ..Default::default()
                })
            } else {
                LocalSource.resolve_stream(key)
            }
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    let mut slow = Track::new("yt:slow", "Slow song", "x");
    slow.duration_ms = Some(10_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![slow, file_track("b_48k.wav")],
        start: 0,
    });
    let ids = r.entry_ids();
    assert!(r.run_until(30, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[0])));
    r.run_for(1500); // the next track is prefetched and queued behind it

    let at_seek = r.samples.len();
    r.cmd(Command::Seek(6000));
    r.run_for(4000); // plenty: the 4 s left of the song play at 6x speed, then the next song follows

    // The next song may only start after the rest of this one (4 s of audio) has been heard.
    let i = r
        .audible_log
        .iter()
        .position(|a| *a == Some(ids[1]))
        .expect("the next song follows gaplessly");
    let heard_before_next = (r.audible_at_samples[i] - at_seek) as f64 / 2.0 / 48_000.0;
    assert!(
        heard_before_next >= 3.5,
        "the next song cut in after only {heard_before_next:.2} s of the seeked song: {:?}",
        r.audible_log
    );
}

#[test]
#[allow(clippy::float_cmp)] // a volume of 0 is exactly silent
fn the_volume_setting_changes_how_loud_the_music_is() {
    let peak = |volume: u8| {
        let mut r = Rig::new(TestSource::local());
        r.volume.set_percent(volume);
        r.cmd(Command::SetAutoplay(false));
        r.cmd(Command::PlayTracks {
            tracks: vec![file_track("a_44k.wav")],
            start: 0,
        });
        assert!(
            r.run_until(15, |r| r.snapshot().transport == Transport::Idle
                && r.audible_log.len() >= 3)
        );
        r.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    };
    let (full, low, off) = (peak(100), peak(20), peak(0));
    assert!(
        full > 0.03,
        "the fixture tone is quiet but audible, got {full}"
    );
    assert!(
        (low - full * 0.04).abs() < full * 0.01,
        "20% on the slider is a gain of 0.04: {low} vs {full}"
    );
    assert_eq!(off, 0.0);
}

/// Rising zero crossings per second of the left channel: 440 Hz and 660 Hz tones are easy to tell apart.
fn dominant_hz(stereo: &[f32]) -> f64 {
    let left: Vec<f32> = stereo.chunks(2).map(|f| f[0]).collect();
    let rising = left
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    rising as f64 / (left.len() as f64 / 48_000.0)
}

#[test]
fn seeking_after_a_gapless_advance_stays_on_the_song_that_is_playing() {
    // a_44k.wav is a 440 Hz tone, b_48k.wav a 660 Hz tone. After A hands over to B, "seek to the start"
    // must restart B, not re-open A (the track the session originally started with).
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    let ids = r.entry_ids();
    assert!(r.run_until(20, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[1])));
    // The test device runs at DEVICE_SPEED times real time and B is only 2 s long: keep every wait short enough
    // that B is still playing (100 ms of wall clock is 0.6 s of audio at 6x).
    r.run_for(100);
    assert!(
        (dominant_hz(&r.samples[r.samples.len() - 9600..]) - 660.0).abs() < 50.0,
        "B is playing before the seek"
    );

    let at = r.samples.len();
    r.cmd(Command::Seek(0));
    r.run_for(100);
    let hz = dominant_hz(&r.samples[at + 2 * 960..at + 2 * 960 + 9600]);
    assert!(
        (hz - 660.0).abs() < 50.0,
        "after seeking, the tone should still be B's 660 Hz, but it is {hz:.0} Hz"
    );
    assert_eq!(r.snapshot().audible.map(|i| i.0), Some(ids[1]));
}

// ---- what the listener is told, and what the log records ---------------------------------------

impl Rig {
    fn notices(&self) -> Vec<String> {
        self.shared.notices.lock().unwrap().clone()
    }
}

#[test]
fn a_skipped_song_is_announced_with_its_title_and_the_reason() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    let missing = Track::new(
        &format!(
            "file:{}",
            std::env::temp_dir()
                .join("definitely_missing.mp3")
                .display()
        ),
        "Gone Song",
        "x",
    );
    r.cmd(Command::PlayTracks {
        tracks: vec![missing, file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    let notices = r.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].contains("\u{201c}Gone Song\u{201d}"),
        "{notices:?}"
    );
    assert!(
        notices[0].contains("it was skipped")
            && notices[0].contains("its file is no longer in")
            && notices[0].contains("moved, renamed or deleted"),
        "{notices:?}"
    );
    assert!(notices[0].contains("The log has details"), "{notices:?}");
}

#[test]
fn an_upcoming_song_that_cannot_play_is_announced_before_it_is_reached() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    let missing = Track::new(
        &format!(
            "file:{}",
            std::env::temp_dir()
                .join("definitely_missing.mp3")
                .display()
        ),
        "Later Song",
        "x",
    );
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), missing],
        start: 0,
    });
    assert!(r.run_until(10, |r| !r.notices().is_empty()));
    assert!(
        r.notices()[0].contains("it will be skipped"),
        "{:?}",
        r.notices()
    );
}

#[test]
fn being_offline_is_not_announced_as_a_skip() {
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(|_| Err(SourceError::Offline)),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav")],
        start: 0,
    });
    assert!(r.run_until(5, |r| matches!(
        r.snapshot().transport,
        Transport::Failed { .. }
    )));
    assert!(
        r.notices().is_empty(),
        "the player bar already shows this; no skip message: {:?}",
        r.notices()
    );
}

#[test]
fn normal_playback_says_nothing() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_44k.wav"), file_track("b_48k.wav")],
        start: 0,
    });
    assert!(
        r.run_until(15, |r| r.snapshot().transport == Transport::Idle
            && r.audible_log.len() >= 3)
    );
    assert!(r.notices().is_empty(), "{:?}", r.notices());
}

#[test]
fn the_codec_and_bitrate_of_the_stream_that_opened_are_reported_for_its_entry() {
    let url = serve(
        make_wav(2),
        usize::MAX,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    );
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            Ok(StreamInfo {
                url: url.clone(),
                ext: "webm".into(),
                acodec: Some("opus".into()),
                abr_kbps: Some(139.4),
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![Track::new("yt:quality", "Quality Song", "x")],
        start: 0,
    });
    assert!(r.run_until(15, |r| r.audible_log.iter().flatten().next().is_some()));
    let seen = r.shared.qualities.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "one stream opened: {seen:?}");
    assert_eq!(seen[0].1, "Opus \u{b7} 139 kbps");
    assert_eq!(
        Some(seen[0].0),
        r.audible_log.iter().flatten().next().copied(),
        "the label belongs to the entry that became audible"
    );
}

#[test]
fn a_stream_cut_off_long_before_its_known_length_is_reported() {
    // The server only has 4 s of audio, but the song is known to be 60 s long.
    let url = serve(
        make_wav(4),
        usize::MAX,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    );
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                acodec: None,
                abr_kbps: None,
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:cutoff", "Cut Off Song", "x");
    t.duration_ms = Some(60_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(
        r.run_until(30, |r| r.snapshot().transport == Transport::Idle
            && r.audible_log.len() >= 3)
    );
    let notices = r.notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("Cut Off Song"), "{notices:?}");
    assert!(
        notices[0].contains("0:03 of 1:00") || notices[0].contains("0:04 of 1:00"),
        "says how far it got and how long it should have been: {notices:?}"
    );
}

#[test]
fn the_early_end_rule_ignores_normal_endings_and_unknown_lengths() {
    use crate::engine::ended_early;
    assert!(!ended_early(199_000, Some(200_000)), "ends about on time");
    assert!(
        !ended_early(130_000, Some(200_000)),
        "65%: not worth a warning"
    );
    assert!(ended_early(41_000, Some(200_000)));
    assert!(!ended_early(1_000, None), "unknown length");
    assert!(
        !ended_early(2_000, Some(10_000)),
        "short songs are never flagged"
    );
}

#[test]
fn the_wording_names_the_song_and_the_reason() {
    use crate::engine::{early_end_notice, skipped_notice};
    use pyxee_core::Failure;
    let n = skipped_notice("My Song", &Failure::Decode, false);
    assert_eq!(
        n,
        "\u{201c}My Song\u{201d} can't be played, so it was skipped: its audio could not be read. The log has details."
    );
    assert!(
        skipped_notice(
            "S",
            &Failure::Other("the tool could not be started".into()),
            true
        )
        .contains("the tool could not be started")
    );
    assert!(early_end_notice("S", 41_000, 200_000).contains("0:41 of 3:20"));
}

/// Captures log records so a test can check what was written.
struct Capture(Mutex<Vec<String>>);
impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        self.0
            .lock()
            .unwrap()
            .push(format!("{} {}", r.level(), r.args()));
    }
    fn flush(&self) {}
}
static CAPTURE: Capture = Capture(Mutex::new(Vec::new()));

#[test]
fn the_log_tells_the_story_of_a_song_including_why_it_failed() {
    let _ = log::set_logger(&CAPTURE);
    log::set_max_level(log::LevelFilter::Info);
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    let ok = {
        let mut t = file_track("a_44k.wav");
        t.title = "LogProbe Good".into();
        t
    };
    let bad_key = format!(
        "file:{}",
        std::env::temp_dir()
            .join("definitely_missing.mp3")
            .display()
    );
    let bad = Track::new(&bad_key, "LogProbe Bad", "x");
    r.cmd(Command::PlayTracks {
        tracks: vec![bad, ok],
        start: 0,
    });
    assert!(
        r.run_until(15, |r| r.snapshot().transport == Transport::Idle
            && r.audible_log.len() >= 3)
    );
    let lines: Vec<String> = CAPTURE
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("LogProbe"))
        .cloned()
        .collect();
    let has = |needle: &str| lines.iter().any(|l| l.contains(needle));
    assert!(
        has(&format!("INFO start: \"LogProbe Bad\" ({bad_key})")),
        "{lines:#?}"
    );
    assert!(
        has("WARN could not start \"LogProbe Bad\""),
        "failures are warnings with the reason: {lines:#?}"
    );
    assert!(has("INFO ready: \"LogProbe Good\""), "{lines:#?}");
    assert!(has("INFO audible: \"LogProbe Good\""), "{lines:#?}");
    assert!(has("INFO ended: \"LogProbe Good\""), "{lines:#?}");
}

// ---- Opus: YouTube's preferred format, decoded in-process --------------------------------------

#[test]
fn an_opus_song_plays_and_the_next_song_follows() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![file_track("a_48k.opus"), file_track("b_48k.wav")],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    let ids = r.entry_ids();
    assert_eq!(r.snapshot().audible.map(|i| i.0), Some(ids[0]));
    assert!(
        r.run_until(10, |r| r.snapshot().audible.map(|i| i.0) == Some(ids[1])),
        "the next song must follow the Opus one"
    );
    assert!(r.notices().is_empty(), "{:?}", r.notices());
}

fn serve_without_range_support(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            // Ignores Range entirely, like a simple file server.
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
        }
    });
    format!("http://{addr}/track.wav")
}

#[test]
fn a_server_that_ignores_range_requests_fails_the_song_cleanly() {
    // The range reader cannot use such a server and there is no other way in: the song is
    // reported as unreadable instead of playing, hanging, or starting another program.
    let url = serve_without_range_support(make_wav(3));
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                acodec: None,
                abr_kbps: None,
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:norange", "No Range Song", "x");
    t.duration_ms = Some(3_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(
        r.run_until(10, |r| matches!(
            r.snapshot().transport,
            Transport::Failed { .. }
        )),
        "{:?}",
        r.snapshot()
    );
    assert!(
        r.audible_log.iter().all(Option::is_none),
        "nothing should have become audible: {:?}",
        r.audible_log
    );
    assert!(
        r.notices()
            .iter()
            .any(|n| n.contains("its audio could not be read")),
        "{:?}",
        r.notices()
    );
}

// ---- every failure has one clear meaning: transient (stay on the song) or permanent (skip) ------

#[test]
fn a_refused_request_says_it_was_refused_not_that_requests_are_limited() {
    use crate::engine::{failure_from_source, skip_reason};
    let why = skip_reason(&failure_from_source(&SourceError::Forbidden));
    assert!(why.contains("refused") && why.contains("HTTP 403"), "{why}");
}

#[test]
fn source_and_stream_errors_map_to_transient_or_permanent_failures() {
    use crate::engine::{failure_from_audio, failure_from_source, skip_reason};
    use pyxee_audio::AudioError;
    use pyxee_core::Failure;

    // Transient: the song is fine, so the player stays on it with a Retry and burns no tracks.
    for (what, f) in [
        (
            "yt-dlp rate limit",
            failure_from_source(&SourceError::RateLimited),
        ),
        ("yt-dlp offline", failure_from_source(&SourceError::Offline)),
        (
            "stream HTTP 429",
            failure_from_audio(&AudioError::RateLimited),
        ),
        (
            "stream network",
            failure_from_audio(&AudioError::Network("x".into())),
        ),
    ] {
        assert!(f.is_transient(), "{what}: {f:?}");
    }
    // Permanent: skipping is right.
    for (what, f) in [
        (
            "unavailable",
            failure_from_source(&SourceError::Unavailable("gone".into())),
        ),
        (
            "request refused",
            failure_from_source(&SourceError::Forbidden),
        ),
        (
            "URL refused",
            failure_from_audio(&AudioError::UrlExpired(403)),
        ),
        (
            "undecodable",
            failure_from_audio(&AudioError::Unsupported("x".into())),
        ),
        (
            "decode error",
            failure_from_audio(&AudioError::Decode("x".into())),
        ),
    ] {
        assert!(!f.is_transient(), "{what}: {f:?}");
    }
    assert_eq!(
        failure_from_audio(&AudioError::RateLimited),
        Failure::RateLimited
    );

    // And each one reads as its own cause: a 429 must not say "offline".
    let said = |f: Failure| skip_reason(&f);
    assert!(said(failure_from_audio(&AudioError::RateLimited)).contains("limiting requests"));
    assert!(said(failure_from_audio(&AudioError::Network("x".into()))).contains("offline"));
    assert!(said(failure_from_audio(&AudioError::UrlExpired(403))).contains("HTTP 403"));
}

#[test]
fn a_stream_that_fails_mid_song_says_why_in_words_not_in_enum_names() {
    use crate::engine::{failure_from_audio, stopped_early_notice};
    use pyxee_audio::AudioError;
    let said = |e: AudioError| stopped_early_notice("Song", &failure_from_audio(&e));
    let limited = said(AudioError::RateLimited);
    assert!(limited.contains("limiting requests"), "{limited}");
    let offline = said(AudioError::Network("x".into()));
    assert!(offline.contains("offline"), "{offline}");
    for n in [&limited, &offline] {
        assert!(!n.contains("RateLimited") && !n.contains("Network"), "{n}");
    }
}

#[test]
fn polling_is_quick_around_commands_and_near_the_end_and_slow_mid_song() {
    let dir = std::env::temp_dir().join(format!("pyxee-poll-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.wav");
    std::fs::write(&path, make_wav(20)).unwrap();
    let mut track = Track::new(&format!("file:{}", path.display()), "Long", "x");
    track.duration_ms = Some(20_000);

    let mut r = Rig::new(TestSource::local());
    r.speed = 1.0; // the device takes audio in real time, so "mid-song" lasts long enough to look at
    let (busy, playing, idle) = (
        Duration::from_millis(25),
        Duration::from_millis(100),
        Duration::from_millis(250),
    );
    assert_eq!(r.engine.poll_interval(), idle, "nothing audible");
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![track],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.engine.is_playing()));
    assert_eq!(r.engine.poll_interval(), busy, "a command was just given");

    r.run_for(2300);
    assert_eq!(r.engine.poll_interval(), playing, "mid-song, nothing due");

    r.cmd(Command::Seek(14_000));
    r.step();
    assert_eq!(
        r.engine.poll_interval(),
        busy,
        "a seek is being carried out"
    );

    // Once that is done, 6 s of the song are left and then fewer than 4 s: the end is watched closely.
    r.run_for(2100);
    assert!(r.engine.is_playing());
    assert_eq!(
        r.engine.poll_interval(),
        busy,
        "close to the end of the song"
    );

    r.cmd(Command::Pause);
    r.run_for(100);
    assert_eq!(r.engine.poll_interval(), idle, "paused");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_song_that_failed_to_load_does_not_keep_the_quick_poll_going_while_idle() {
    let mut r = Rig::new(TestSource::local());
    r.cmd(Command::SetAutoplay(false));
    let missing = Track::new(
        &format!(
            "file:{}",
            std::env::temp_dir()
                .join("definitely_missing.mp3")
                .display()
        ),
        "Gone Song",
        "x",
    );
    r.cmd(Command::PlayTracks {
        tracks: vec![missing],
        start: 0,
    });
    r.run_for(500);
    assert_eq!(
        r.engine.poll_interval(),
        Duration::from_millis(250),
        "nothing is being waited for after the failure"
    );
}

/// A rig whose engine steps over the given parts of `a_44k.wav` (2 s long), as if `SponsorBlock` had found them.
fn rig_with_ranges(enabled: bool, ranges: &[(u64, u64)]) -> (Rig, Track) {
    use crate::sponsor::SponsorBlock;
    use pyxee_sources::sponsorblock::Segment;
    let mut r = Rig::new(TestSource::local());
    let track = file_track("a_44k.wav");
    let sb = SponsorBlock::default();
    sb.configure(enabled, &["sponsor".to_string()], "");
    sb.preload(
        &track.key,
        ranges
            .iter()
            .map(|&(a, b)| Segment {
                start_ms: a,
                end_ms: b,
            })
            .collect(),
    );
    r.engine.set_sponsorblock(sb);
    r.cmd(Command::SetAutoplay(false));
    (r, track)
}

fn heard_seconds(r: &Rig) -> f64 {
    r.samples.len() as f64 / 2.0 / 48_000.0
}

#[test]
fn a_part_that_is_not_the_song_is_stepped_over() {
    let (mut r, track) = rig_with_ranges(true, &[(300, 1000)]);
    r.cmd(Command::PlayTracks {
        tracks: vec![track],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    let heard = heard_seconds(&r);
    assert!(
        (1.0..1.5).contains(&heard),
        "about 0.2 s, then the last second: heard {heard} s of 2 s"
    );
}

#[test]
fn nothing_is_stepped_over_while_it_is_off() {
    let (mut r, track) = rig_with_ranges(false, &[(500, 1500)]);
    r.cmd(Command::PlayTracks {
        tracks: vec![track],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    assert!(heard_seconds(&r) > 1.9, "heard {} s", heard_seconds(&r));
}

#[test]
fn a_seek_into_a_part_plays_it_instead_of_stepping_over_it() {
    let (mut r, track) = rig_with_ranges(true, &[(500, 1500)]);
    r.cmd(Command::PlayTracks {
        tracks: vec![track],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().audible.is_some()));
    // Paused, nothing is stepped over: the listener moves into the part and plays on from there.
    r.cmd(Command::Pause);
    r.run_for(50);
    r.cmd(Command::Seek(700));
    r.run_for(50);
    r.cmd(Command::Resume);
    let before = r.samples.len();
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    let after = (r.samples.len() - before) as f64 / 2.0 / 48_000.0;
    assert!(
        (1.2..1.45).contains(&after),
        "1.3 s remain after 0.7 s and none of them is stepped over: {after} s"
    );
}

#[test]
fn a_part_that_runs_to_the_end_goes_on_to_the_next_song() {
    use crate::sponsor::SponsorBlock;
    use pyxee_sources::sponsorblock::Segment;
    let mut r = Rig::new(TestSource::local());
    let (a, b) = (file_track("a_44k.wav"), file_track("b_48k.wav"));
    let sb = SponsorBlock::default();
    sb.configure(true, &["sponsor".to_string()], "");
    sb.preload(
        &a.key,
        vec![Segment {
            start_ms: 1200,
            end_ms: 2000,
        }],
    );
    r.engine.set_sponsorblock(sb);
    r.cmd(Command::SetAutoplay(false));
    r.cmd(Command::PlayTracks {
        tracks: vec![a, b],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.snapshot().transport == Transport::Idle));
    let ids = r.entry_ids();
    assert!(
        r.audible_log.contains(&Some(ids[1])),
        "the second song played"
    );
    let heard = heard_seconds(&r);
    assert!(
        (2.9..3.6).contains(&heard),
        "1.1 s of the first and all 2 s of the second: heard {heard} s"
    );
}

// ---- loudness ---------------------------------------------------------------------------------

/// The loudest sample in the part of what the device took that begins `from` (0.0 to 1.0) of the way through.
fn peak_at(r: &Rig, from: f64) -> f32 {
    let start = (r.samples.len() as f64 * from) as usize / 2 * 2;
    r.samples[start..(start + 9_600).min(r.samples.len())]
        .iter()
        .fold(0.0, |m, s| m.max(s.abs()))
}

fn wav_stream(url: String) -> TestSource {
    TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            Ok(StreamInfo {
                url: url.clone(),
                ext: "wav".into(),
                ..Default::default()
            })
        }),
    }
}

/// Plays a 20 s tone from a local server to its end, as the `YouTube` song `yt:loudloudlou`.
fn play_tone(analyzer: &Arc<Analyzer>, leveling: &Leveling, during: impl Fn(&Rig)) -> Rig {
    let url = serve(
        make_wav(20),
        usize::MAX,
        Arc::new(AtomicBool::new(true)),
        Duration::ZERO,
    );
    let mut r = Rig::new(wav_stream(url));
    r.speed = 3.0;
    r.engine.set_leveling(leveling.clone());
    r.engine.set_analyzer(Arc::clone(analyzer));
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:loudloudlou", "Tone", "x");
    t.duration_ms = Some(20_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(r.run_until(10, |r| r.samples.len() > 48_000 * 2 * 8));
    during(&r);
    assert!(
        r.run_until(30, |r| r.snapshot().transport == Transport::Idle
            && !r.samples.is_empty())
    );
    r
}

/// Where the analyzer keeps what it measured of the tone `play_tone` streams.
fn tone_identity() -> String {
    format!(
        "{}-wav",
        pyxee_sources::key::cache_id("yt:loudloudlou").unwrap()
    )
}

#[test]
fn a_song_is_measured_while_it_plays_and_starts_at_the_right_level_ever_after() {
    let analyzer = Analyzer::new(None);
    let leveling = Leveling::default();

    // The first time nothing is known: it starts as it is, and eases to the target once it has been measured.
    // Measuring runs on its own thread while the rig's device takes audio by the wall clock; on a slow machine (a CI
    // runner, a debug build) it could finish only after the song had played, so the device waits for it here, mid-song.
    let first = play_tone(&analyzer, &leveling, |_| {
        let until = Instant::now() + Duration::from_secs(60);
        while analyzer.get(&tone_identity()).is_none() && Instant::now() < until {
            sleep(Duration::from_millis(10));
        }
    });
    let measured = analyzer
        .get(&tone_identity())
        .expect("the stream was measured once it had arrived");
    let lufs = f64::from(measured.loudness_lufs.unwrap());
    let wanted = 10f64.powf((-14.0 - lufs) / 20.0) as f32;
    assert!(wanted < 0.7, "the tone is loud: {lufs} LUFS");
    let (early, late) = (peak_at(&first, 0.001), peak_at(&first, 0.95));
    assert!(
        (late / early - wanted).abs() < 0.02,
        "from {early} to {late}, wanted a factor of {wanted}"
    );
    // The loudest sample of each stretch of just over one period of the 440 Hz tone.
    let envelope: Vec<f32> = first
        .samples
        .chunks(220)
        .filter(|w| w.len() == 220)
        .map(|w| w.iter().fold(0.0f32, |m, s| m.max(s.abs())))
        .collect();
    // Where the device ran short (a slow machine can fall behind even a local stream), the pipeline fades out and in
    // over `CUT_FADE_MS` to avoid a click: that is the cut, not the level, so those few stretches are left out.
    let cut = 2 * (48_000 * pyxee_audio::pipeline::CUT_FADE_MS as usize / 1000) * 2;
    let near_cut = |i: usize| {
        let (from, to) = (i * 220, (i + 2) * 220);
        first
            .short_at_samples
            .iter()
            .any(|&at| from < at + cut && at < to + cut)
    };
    let pairs: Vec<usize> = (0..envelope.len().saturating_sub(1))
        .filter(|&i| !near_cut(i))
        .collect();
    assert!(
        pairs.len() * 10 >= envelope.len() * 9,
        "most of the song is looked at: {} of {} (runs short at {:?})",
        pairs.len(),
        envelope.len(),
        first.short_at_samples
    );
    if let Some(&i) = pairs
        .iter()
        .find(|&&i| (envelope[i + 1] - envelope[i]).abs() >= early * 0.02)
    {
        panic!(
            "the level moves gradually, never in a step: {} to {} at sample {} of {} (runs short at {:?})",
            envelope[i],
            envelope[i + 1],
            (i + 1) * 220,
            first.samples.len(),
            first.short_at_samples
        );
    }

    // Now it is known, so the very first sample is at the target.
    let second = play_tone(&analyzer, &leveling, |_| {});
    assert!(
        (peak_at(&second, 0.001) / early - wanted).abs() < 0.02,
        "{} vs {early}",
        peak_at(&second, 0.001)
    );

    // And a new target is heard in the song that is playing.
    let third = play_tone(&analyzer, &leveling, |_| leveling.set_target(-23.0));
    let quieter = peak_at(&third, 0.95) / peak_at(&third, 0.001);
    assert!(
        (quieter - 10f32.powf(-9.0 / 20.0)).abs() < 0.02,
        "9 dB quieter: {quieter}"
    );
}

#[test]
fn with_levelling_off_a_song_is_still_measured_for_its_shape_but_plays_as_it_is() {
    let analyzer = Analyzer::new(None);
    let r = play_tone(&analyzer, &Leveling::new(false), |_| {});
    assert!(analyzer.get(&tone_identity()).is_some());
    assert!((peak_at(&r, 0.95) / peak_at(&r, 0.001) - 1.0).abs() < 0.01);
    // The window is told the shape of the song that plays: a steady tone is level from end to end.
    let shapes = r.shared.shapes.lock().unwrap().clone();
    let (_, bins) = shapes.last().expect("a shape was sent");
    assert_eq!(bins.len(), pyxee_audio::analysis::SHAPE_BINS);
    assert!(bins.iter().all(|&v| v > 250), "{bins:?}");
}

#[test]
fn a_file_on_this_pc_is_measured_when_it_is_opened() {
    let analyzer = Analyzer::new(None);
    let mut r = Rig::new(TestSource::local());
    r.engine.set_analyzer(Arc::clone(&analyzer));
    r.cmd(Command::SetAutoplay(false));
    let track = file_track("a_44k.flac");
    let path = fixture("a_44k.flac").display().to_string();
    let identity = crate::analyzer::identity(&track.key, &path, "flac").unwrap();
    r.cmd(Command::PlayTracks {
        tracks: vec![track],
        start: 0,
    });
    assert!(r.run_until(20, |_| analyzer.get(&identity).is_some()));
}

// ---- resilience: readiness, the cut on starvation, revival -------------------------------------------------

/// Serves `body` with range requests, each answer taking `delay`, and counts every request in `count`. Past the first
/// `allow` requests, while `up` is not set, it answers "503 Service Unavailable": a network that is down, which the
/// download keeps retrying (unlike `serve`'s 403, which condemns the address).
fn serve_outage(
    body: Vec<u8>,
    allow: usize,
    up: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
    delay: Duration,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            sleep(delay);
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            if n > allow && !up.load(Ordering::SeqCst) {
                let _ = s.write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            let text = String::from_utf8_lossy(&req).to_string();
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, e) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            let to: usize = e
                .trim()
                .parse::<usize>()
                .unwrap_or(body.len() - 1)
                .min(body.len() - 1);
            let part = &body[from..=to];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(part);
        }
    });
    format!("http://{addr}/track.wav")
}

/// The largest jump between two frames that follow each other, over both channels.
fn largest_step(samples: &[f32]) -> f32 {
    samples
        .as_chunks::<2>()
        .0
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs()))
        .fold(0.0, f32::max)
}

#[test]
fn a_stream_that_stops_arriving_is_cut_cleanly_and_brought_back_by_itself_where_it_stopped() {
    let up = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    // The probe and two ranges arrive (2.25 MiB), then the network is
    // down.
    let url = serve_outage(make_wav(20), 3, up.clone(), count, Duration::ZERO);
    let mut r = Rig::new(wav_stream(url));
    r.engine.set_starve_limit(Duration::from_millis(1_500));
    r.cmd(Command::SetAutoplay(false));
    let mut t = Track::new("yt:outageoutag", "Song", "x");
    t.duration_ms = Some(20_000);
    r.cmd(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    assert!(
        r.run_until(20, |r| matches!(
            r.snapshot().transport,
            Transport::Stalled { .. }
        )),
        "the cut is reported as a stall at once: {:?}",
        r.snapshot()
    );
    assert!(
        r.run_until(20, |r| matches!(
            r.snapshot().transport,
            Transport::Failed { .. }
        )),
        "{:?}",
        r.snapshot()
    );
    let snap = r.snapshot();
    assert_eq!(
        snap.revival.map(|v| (v.attempt, v.after_ms)),
        Some((1, 2_000)),
        "it will try again by itself"
    );
    let cut_at = snap.position_ms;
    // The decoder stops 64 KiB (0.34 s) short of the first missing chunk: about 11.95 s.
    assert!(
        (11_500..12_500).contains(&cut_at),
        "cut just before the end of what arrived: {cut_at} ms"
    );
    let heard_before = r.samples.len();
    up.store(true, Ordering::SeqCst);
    assert!(
        r.run_until(30, |r| r.snapshot().transport == Transport::Idle),
        "{:?}",
        r.snapshot()
    );
    let starts: Vec<u64> = r
        .effects
        .iter()
        .filter_map(|e| match e {
            Effect::StartTrack { start_ms, .. } => Some(*start_ms),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [0, cut_at], "opened again where it stopped");
    let secs = r.samples.len() as f64 / 2.0 / 48_000.0;
    assert!(
        (19.5..20.6).contains(&secs),
        "the whole song was heard once, {secs:.2} s"
    );
    // A 440 Hz tone at half level moves at most 0.029 from one frame to the next: anything bigger is a click.
    let step = largest_step(&r.samples);
    assert!(
        step < 0.035,
        "the cut and the return are clean: a step of {step}"
    );
    let around =
        &r.samples[heard_before.saturating_sub(2)..(heard_before + 2).min(r.samples.len())];
    assert!(
        around.iter().all(|s| s.abs() < 0.01),
        "silent on both sides of the cut: {around:?}"
    );
}

#[test]
fn a_song_that_cannot_start_offline_is_tried_again_by_itself_and_plays() {
    let resolves = Arc::new(AtomicUsize::new(0));
    let r2 = resolves.clone();
    let url = working_server();
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |_| {
            if r2.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(SourceError::Offline)
            } else {
                Ok(StreamInfo {
                    url: url.clone(),
                    ext: "wav".into(),
                    ..Default::default()
                })
            }
        }),
    };
    let mut r = Rig::new(src);
    r.cmd(Command::SetAutoplay(false));
    play_one(&mut r, "yt:offlinefrst");
    assert!(r.run_until(5, |r| r.snapshot().revival.is_some()));
    let failed_at = Instant::now();
    assert!(
        r.run_until(10, |r| r.snapshot().audible.is_some()),
        "{:?}",
        r.snapshot()
    );
    let waited = failed_at.elapsed();
    assert!(
        waited >= Duration::from_millis(1_700),
        "it waited the first step of the backoff: {waited:?}"
    );
    assert_eq!(resolves.load(Ordering::SeqCst), 2);
    assert!(
        r.shared.notices.lock().unwrap().is_empty(),
        "being offline is not announced as a skip"
    );
}

#[test]
fn the_song_queued_next_downloads_only_its_start_while_the_one_heard_is_still_coming_in() {
    // Song 1 arrives slowly (a request every two seconds: five in all); song 2 is quick, and its requests are counted.
    let (a_count, b_count) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let up = Arc::new(AtomicBool::new(true));
    let a = serve_outage(
        make_wav(24),
        usize::MAX,
        up.clone(),
        a_count.clone(),
        Duration::from_secs(2),
    );
    let b = serve_outage(
        make_wav(24),
        usize::MAX,
        up,
        b_count.clone(),
        Duration::ZERO,
    );
    let src = TestSource {
        related: Vec::new(),
        resolve: Box::new(move |key| {
            Ok(StreamInfo {
                url: if key.ends_with('1') {
                    a.clone()
                } else {
                    b.clone()
                },
                ext: "wav".into(),
                ..Default::default()
            })
        }),
    };
    let mut r = Rig::new(src);
    r.speed = 1.0;
    r.cmd(Command::SetAutoplay(false));
    let tracks = ["yt:songnumber1", "yt:songnumber2"]
        .iter()
        .map(|k| {
            let mut t = Track::new(k, k, "x");
            t.duration_ms = Some(24_000);
            t
        })
        .collect();
    r.cmd(Command::PlayTracks { tracks, start: 0 });
    assert!(r.run_until(20, |r| !r.shared.prefetches.lock().unwrap().is_empty()));
    assert!(
        a_count.load(Ordering::SeqCst) < 5,
        "song 1 is still downloading (or this test is too slow to show anything)"
    );
    r.run_for(300);
    let held = b_count.load(Ordering::SeqCst);
    // Song 2 may go on once song 1 is in: that must not have happened yet, or `held` says nothing.
    assert!(
        a_count.load(Ordering::SeqCst) < 5,
        "song 1 was still downloading when song 2's requests were counted (or this test is too slow to show anything)"
    );
    // A chunk is kept past the decoder, which reads a little over one chunk of this uncompressed audio before it
    // waits: three of the four chunks at most, depending on which thread gets there first.
    assert!(
        held <= 4,
        "only the first request and the start of song 2 (three chunks at most), not {held} requests"
    );
    assert!(
        r.run_until(30, |_| b_count.load(Ordering::SeqCst) >= 5),
        "song 2 is downloaded in full once song 1 is: {} requests",
        b_count.load(Ordering::SeqCst)
    );
    assert!(a_count.load(Ordering::SeqCst) >= 5, "and not before");
}
