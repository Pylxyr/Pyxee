//! Threads that drive an engine: the real one (which also watches the audio output device and rebuilds the stream
//! when it is lost, comes back or is replaced as the default), and the simulator (`PYXEE_SIM=1`) for UI work without audio.

use crate::engine::{Engine, Host};
use crate::recorder::HistoryRecorder;
use crate::sim::{Sim, SimOut, TICK_MS, catalog};
use crate::state::{AppState, now_ms, publish, with_library};
use pyxee_audio::AudioError;
use pyxee_audio::output::{DeviceIdent, DeviceInfo, Output, StreamStop, output_connected};
use pyxee_core::{Command, Effect, EngineEvent, Failure};
use pyxee_shell::audiodev::{
    Action as DeviceAction, ComeBack, DeviceRef, DeviceWatch, Observation, UserEffect,
};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

struct AppHost {
    app: AppHandle,
    recorder: Mutex<HistoryRecorder>,
}

impl AppHost {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            recorder: Mutex::new(HistoryRecorder::default()),
        }
    }

    /// Feeds listening into the history: what became audible, and how long it has been heard.
    fn record(&self, e: &EngineEvent) {
        let Ok(mut rec) = self.recorder.lock() else {
            return;
        };
        match e {
            EngineEvent::Audible { id } => {
                let track = self
                    .app
                    .state::<AppState>()
                    .player()
                    .queue()
                    .get(*id)
                    .map(|entry| entry.track.clone());
                if let Some(track) = track {
                    rec.audible(*id, track);
                }
            }
            EngineEvent::Position { id, ms } => {
                if let Some(track) = rec.position(*id, *ms) {
                    drop(rec);
                    if let Err(err) = with_library(&self.app, |l| l.record_play(&track, now_ms())) {
                        log::warn!("could not record play: {err}");
                    }
                }
            }
            EngineEvent::TrackDetails { id, .. } => {
                // The player has already filled the queue entry; keep a saved copy in step.
                drop(rec);
                let track = self
                    .app
                    .state::<AppState>()
                    .player()
                    .queue()
                    .get(*id)
                    .map(|entry| entry.track.clone());
                if let Some(track) = track
                    && let Err(err) = with_library(&self.app, |l| l.refresh_track(&track))
                {
                    log::warn!("could not update a saved song: {err}");
                }
            }
            _ => {}
        }
    }
}

impl Host for AppHost {
    fn engine_event(&self, e: EngineEvent) {
        publish(&self.app, |p| p.engine(e.clone()));
        self.record(&e);
        crate::shell::on_engine_event(&self.app, &e);
    }
    fn notice(&self, message: String) {
        log::info!("notice shown to the listener: {message}");
        if let Err(e) = crate::shell::emit_noted(
            &self.app,
            crate::state::NOTICE_EVENT,
            crate::dto::NoticeDto { message },
        ) {
            log::warn!("could not send a notice to the window: {e}");
        }
    }

    fn quality(&self, id: u64, label: String) {
        if let Err(e) = crate::shell::emit_noted(
            &self.app,
            crate::state::QUALITY_EVENT,
            crate::dto::QualityDto { id, label },
        ) {
            log::warn!("could not send a stream's quality to the window: {e}");
        }
    }

    fn shape(&self, id: u64, bins: Vec<u8>) {
        if let Err(e) = crate::shell::emit_noted(
            &self.app,
            crate::state::SHAPE_EVENT,
            crate::dto::ShapeDto { id, bins },
        ) {
            log::warn!("could not send a song's shape to the window: {e}");
        }
    }

    fn command(&self, c: Command) {
        publish(&self.app, |p| p.command(c));
    }
}

pub fn spawn(app: AppHandle, rx: Receiver<Effect>) {
    if crate::commands::DEV_TOOLS && std::env::var_os("PYXEE_SIM").is_some() {
        spawn_sim(app, rx);
    } else {
        spawn_real(app, rx);
    }
}

/// How often the default output device is looked at (the system gives no "device changed" callback through cpal).
const DEVICE_CHECK_EVERY: Duration = Duration::from_millis(500);
/// How often a chosen output device is looked up (listing the devices costs more than asking for the default). A change
/// of the choice itself is noticed at the next check of the default and looked up at once.
const CHOSEN_CHECK_EVERY: Duration = Duration::from_secs(2);
/// The rate assumed for the engine when there is no output device at start; the first device that appears sets it.
const FALLBACK_RATE: u32 = 48_000;
/// After a device that is listed could not be opened (earbuds that have only just connected), the next try waits this long.
const HOLD_AFTER_MISS: Duration = Duration::from_secs(3);

/// The output device chosen in Settings (the system's id for it); `None` follows the system default.
fn chosen_output(app: &AppHandle) -> Option<String> {
    let shell = app.try_state::<crate::shell::ShellState>()?;
    let settings = shell.settings.lock().ok()?;
    settings.output_device.clone()
}

/// The watcher tells devices apart by cpal's stable id, which the audio crate hands over as a [`DeviceIdent`].
fn watched(d: &DeviceIdent) -> DeviceRef {
    DeviceRef {
        id: d.id.clone(),
        name: d.name.clone(),
    }
}

/// Opens the chosen output device (the system default when none is chosen or it is not connected) and starts the
/// stream on it, pulling from `engine`. When the device runs at another sample rate than the engine was built for,
/// the engine is rebuilt at the new rate first.
fn open_output(
    engine: &mut Engine,
    errors: &Sender<StreamStop>,
    preferred: Option<&str>,
) -> Result<Output, AudioError> {
    let device = DeviceInfo::output(preferred)?;
    engine.change_rate(device.rate());
    let tx = errors.clone();
    device.start_with(engine.consumer(), move |e| {
        let _ = tx.send(e);
    })
}

fn spawn_real(app: AppHandle, rx: Receiver<Effect>) {
    thread::spawn(move || {
        let host = Arc::new(AppHost::new(app.clone()));
        // A panic in the engine loop would end this thread and leave every command unanswered, with the window still
        // showing a player. Catch it, record it and tell the listener (the panic hook has logged the backtrace).
        let loop_host = Arc::clone(&host);
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            run_real(app, loop_host, rx);
        })) {
            let message = pyxee_audio::pipeline::panic_message(payload.as_ref());
            log::error!("the audio engine thread panicked: {message}");
            host.notice(
                "The audio engine stopped unexpectedly. Restart Pyxee to get sound back.".into(),
            );
        }
    });
}

/// The engine thread's work: owns the engine and the output stream until the app's command channel closes.
// The engine thread owns the handle, the host and the channel for its whole life, so they are passed by value.
#[allow(clippy::needless_pass_by_value)]
fn run_real(app: AppHandle, host: Arc<AppHost>, rx: Receiver<Effect>) {
    {
        let source = Arc::clone(&app.state::<AppState>().source);
        // What Settings says, and what is really looked for: the chosen device, else the one the stream lost by itself.
        let mut chosen = chosen_output(&app);
        let mut preferred = chosen.clone();
        let mut comeback = ComeBack::default();
        // After a way back that ended on another device (the earbuds are listed but cannot be opened yet) the next
        // attempt waits, so the stream is not torn down and rebuilt twice a second.
        let mut hold_until: Option<Instant> = None;
        let first = DeviceInfo::output(preferred.as_deref());
        let rate = first.as_ref().map_or(FALLBACK_RATE, DeviceInfo::rate);
        let mut engine = Engine::new(
            host.clone(),
            source,
            rate,
            app.state::<AppState>().volume.clone(),
            app.state::<AppState>().crossfade.clone(),
            app.state::<AppState>().eq.clone(),
            app.state::<AppState>().tune.clone(),
        );
        engine.set_sponsorblock(app.state::<AppState>().sponsorblock.clone());
        engine.set_leveling(app.state::<AppState>().leveling.clone());
        engine.set_fetch_ahead(app.state::<AppState>().fetch_ahead.clone());
        engine.set_analyzer(Arc::clone(&app.state::<Arc<crate::analyzer::Analyzer>>()));
        engine.set_audio_cache(Arc::clone(
            &app.state::<Arc<crate::audio_cache::AudioCache>>(),
        ));
        let (err_tx, err_rx) = channel::<StreamStop>();
        let clock = Instant::now();
        let since_start = || clock.elapsed().as_millis() as u64;
        // `output` keeps the audio stream alive on this thread. `None` while there is no usable device.
        let mut output: Option<Output> = None;
        let mut watch = DeviceWatch::new(None, 0);
        match first.and_then(|d| {
            let tx = err_tx.clone();
            d.start_with(engine.consumer(), move |e| {
                let _ = tx.send(e);
            })
        }) {
            Ok(o) => {
                watch = DeviceWatch::new(Some(watched(o.ident())), since_start());
                output = Some(o);
            }
            Err(e) => log::warn!("audio output unavailable at start: {e}"),
        }
        let mut last_check = Instant::now();
        // What the chosen device looked like at the last lookup, and when that was.
        let mut target_cache = DeviceInfo::target_ident(preferred.as_deref());
        let mut target_checked = Instant::now();
        loop {
            match rx.recv_timeout(engine.poll_interval()) {
                Ok(effect) => {
                    if matches!(
                        effect,
                        Effect::Resume
                            | Effect::StartTrack { .. }
                            | Effect::Stop
                            | Effect::Seek { .. }
                    ) {
                        watch.on_user(UserEffect::TookOver);
                    }
                    match effect {
                        // No device: say so instead of playing into the void. Retry works once one is back.
                        Effect::StartTrack { id, .. } if watch.is_lost() => {
                            host.engine_event(EngineEvent::LoadFailed {
                                id,
                                failure: Failure::Output(
                                    "No audio output device. Connect one and press play again."
                                        .into(),
                                ),
                            });
                        }
                        effect => engine.handle(effect),
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            engine.poll();
            let mut todo: VecDeque<DeviceAction> = VecDeque::new();
            while let Ok(stop) = err_rx.try_recv() {
                todo.extend(match stop {
                    StreamStop::Reopen(e) => {
                        watch.on_reopen(&e, since_start(), engine.is_playing())
                    }
                    StreamStop::Broken(e) => watch.on_stream_error(&e, engine.is_playing()),
                });
            }
            if last_check.elapsed() >= DEVICE_CHECK_EVERY {
                last_check = Instant::now();
                let now_chosen = chosen_output(&app);
                if now_chosen != chosen {
                    comeback.chose();
                    chosen = now_chosen;
                }
                let default_now = DeviceInfo::default_ident();
                comeback.tick(default_now.as_ref().map(|d| d.id.as_str()));
                let wanted = chosen
                    .clone()
                    .or_else(|| comeback.device().map(str::to_string));
                let observed = if wanted.is_none() {
                    default_now
                } else {
                    if wanted != preferred || target_checked.elapsed() >= CHOSEN_CHECK_EVERY {
                        target_cache = DeviceInfo::target_ident(wanted.as_deref());
                        target_checked = Instant::now();
                    }
                    target_cache.clone()
                };
                preferred = wanted;
                // While waiting after a way back that did not end on the device asked for, the stream stays as it is.
                let waiting = hold_until.is_some_and(|t| Instant::now() < t) && !watch.is_lost();
                let observed = if waiting {
                    output.as_ref().map(|o| o.ident().clone())
                } else {
                    observed
                };
                todo.extend(watch.tick(&Observation {
                    now_ms: since_start(),
                    default_device: observed.as_ref().map(watched),
                    callbacks: output.as_ref().map_or(0, Output::callbacks),
                    playing: engine.is_playing(),
                }));
            }
            // A stream error and the look at the default device can both ask for a rebuild in the same turn.
            let mut tried = false;
            while let Some(action) = todo.pop_front() {
                match action {
                    DeviceAction::Rebuild { .. } if tried => {}
                    DeviceAction::Rebuild { reason } => {
                        tried = true;
                        // The old stream (dead, or healthy on a device that is no longer the default) goes first.
                        let leaving = watch.active_id().map(str::to_string);
                        output = None;
                        match open_output(&mut engine, &err_tx, preferred.as_deref()) {
                            Ok(o) => {
                                // A device that is gone (not just no longer the default) is come back to when it returns.
                                if chosen.is_none()
                                    && let Some(id) = leaving
                                    && id != o.ident().id
                                    && !output_connected(&id)
                                {
                                    comeback.left(&id);
                                    preferred = Some(id);
                                }
                                let default_id = DeviceInfo::default_ident().map(|d| d.id);
                                comeback.opened(&o.ident().id, default_id.as_deref());
                                // Asked for a device and got another: it is listed but cannot be opened yet.
                                hold_until = (preferred.is_some()
                                    && target_cache.as_ref().is_some_and(|t| t.id != o.ident().id))
                                .then(|| Instant::now() + HOLD_AFTER_MISS);
                                // Errors reported by the stream that was just closed are not about this one.
                                while err_rx.try_recv().is_ok() {}
                                todo.extend(watch.rebuilt(
                                    &watched(o.ident()),
                                    o.rate(),
                                    since_start(),
                                ));
                                output = Some(o);
                            }
                            Err(e) => {
                                log::debug!("audio output rebuild ({reason}) failed: {e}");
                                todo.extend(watch.rebuild_failed(
                                    &e.to_string(),
                                    since_start(),
                                    engine.is_playing(),
                                ));
                            }
                        }
                    }
                    DeviceAction::PausePlayer => host.command(Command::Pause),
                    DeviceAction::ResumePlayer => host.command(Command::Resume),
                    DeviceAction::Notice(message) => host.notice(message),
                    DeviceAction::Log { warn: true, text } => log::warn!("{text}"),
                    DeviceAction::Log { warn: false, text } => log::info!("{text}"),
                }
            }
            // No periodic save of the playing position: that rewrote and flushed `session.json` every few seconds for as
            // long as a song played. A pause, skip, queue change, closing the window and quitting save by themselves
            // (see `AppState::request_save`), and the position is part of what they write.
        }
    }
}

fn spawn_sim(app: AppHandle, rx: Receiver<Effect>) {
    thread::spawn(move || {
        let mut sim = Sim::new(catalog());
        let tick = Duration::from_millis(TICK_MS);
        let mut next_tick = Instant::now() + tick;
        loop {
            match rx.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(effect) => sim.apply(&effect),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    next_tick += tick;
                    for out in sim.tick(TICK_MS) {
                        match out {
                            SimOut::Engine(e) => publish(&app, |p| p.engine(e)),
                            SimOut::Radio(t) => {
                                publish(&app, |p| p.command(Command::AppendRadio(t)));
                            }
                            SimOut::Command(c) => publish(&app, |p| p.command(c)),
                        }
                    }
                }
            }
        }
    });
}
