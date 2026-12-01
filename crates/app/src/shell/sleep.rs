//! Sleep timer glue: a one-second clock, the volume fade, and keeping the player's "stop after current" in step.

use super::ShellState;
use super::dto::{SleepStateDto, SleepStatusDto};
use crate::state::{AppState, now_ms, publish};
use pyxee_core::Command;
use pyxee_shell::sleep::SleepSetting;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Manager};

pub const SLEEP_EVENT: &str = "sleep-state";

/// The clock thread, so a new timer can wake it (`wake`).
static CLOCK: OnceLock<std::thread::Thread> = OnceLock::new();
/// How long the clock rests when no timed timer runs. `wake` ends it at once; this is only a safety net.
const IDLE_WAIT: Duration = Duration::from_mins(5);

pub fn spawn(app: AppHandle) {
    let clock = std::thread::spawn(move || {
        loop {
            // Nothing to count down (no timer, or one that counts songs): rest instead of waking every second.
            let timed = app
                .state::<ShellState>()
                .sleep
                .lock()
                .is_ok_and(|t| t.is_timed());
            if timed {
                std::thread::sleep(Duration::from_secs(1));
                tick(&app);
            } else {
                std::thread::park_timeout(IDLE_WAIT);
            }
        }
    });
    let _ = CLOCK.set(clock.thread().clone());
}

/// A timer may have been started: let the clock look at it now.
fn wake() {
    if let Some(clock) = CLOCK.get() {
        clock.unpark();
    }
}

fn tick(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let tick = match shell.sleep.lock() {
        Ok(mut t) => t.tick(now_ms().max(0) as u64),
        Err(_) => return,
    };
    let Some(t) = tick else {
        return;
    };
    let volume = &app.state::<AppState>().volume;
    // When the time is up the volume stays down. Raising it here (the tick says 1.0, for after the pause) would let
    // a moment of full volume through before the pause reaches the audio thread.
    volume.set_fade(if t.fire { 0.0 } else { t.volume_factor });
    if t.fire {
        log::info!("sleep timer: time is up, pausing");
        publish(app, |p| p.command(Command::Pause));
        // Stay silent until playback is started again, so nothing blips back in before the pause lands.
        shell.restore_fade.store(true, Ordering::Relaxed);
    }
    emit_status(app);
}

pub fn emit_status(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let status = shell
        .sleep
        .lock()
        .ok()
        .and_then(|t| t.status(now_ms().max(0) as u64))
        .map(SleepStatusDto::from);
    let payload = SleepStateDto { status };
    if let Err(e) = super::emit_awake(app, SLEEP_EVENT, payload) {
        log::warn!("could not send the sleep timer state: {e}");
    }
}

/// The player must know whether the current song is the last one.
pub fn sync_stop_flag(app: &AppHandle) {
    let flag = app
        .state::<ShellState>()
        .sleep
        .lock()
        .is_ok_and(|t| t.stop_after_current());
    publish(app, |p| p.command(Command::StopAfterCurrent(flag)));
}

pub fn set(app: &AppHandle, setting: SleepSetting) {
    let shell = app.state::<ShellState>();
    if let Ok(mut t) = shell.sleep.lock() {
        t.set(setting, now_ms().max(0) as u64);
    }
    wake();
    app.state::<AppState>().volume.set_fade(1.0);
    sync_stop_flag(app);
    emit_status(app);
}

pub fn cancel(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    if let Ok(mut t) = shell.sleep.lock() {
        t.cancel();
    }
    app.state::<AppState>().volume.set_fade(1.0);
    sync_stop_flag(app);
    emit_status(app);
}

pub fn extend(app: &AppHandle, minutes: u32) {
    let shell = app.state::<ShellState>();
    if let Ok(mut t) = shell.sleep.lock() {
        t.extend_minutes(minutes, now_ms().max(0) as u64);
    }
    wake();
    // Extending during the fade brings the volume back.
    app.state::<AppState>().volume.set_fade(1.0);
    sync_stop_flag(app);
    emit_status(app);
}

/// A song played to its end (the player has already parked if this was the last one).
pub fn on_track_finished(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let done = shell.sleep.lock().is_ok_and(|mut t| t.on_track_finished());
    if done {
        log::info!("sleep timer: last song finished, staying paused");
    }
    sync_stop_flag(app);
    emit_status(app);
}
