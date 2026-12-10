//! System integration: on the desktop the tray, flyout, mini player, media keys, taskbar, Discord and power events; on
//! Android the media session, its notification and the phone's connection (`android`); everywhere the sleep timer,
//! Last.fm and lyrics. The decisions live in `pyxee-shell` / `pyxee-lyrics` and are unit tested there; this module
//! only connects them to Tauri. Anything that needs real Windows, a tray, a display or a phone can only be checked on one.

#[cfg(mobile)]
pub mod android;
#[cfg(target_os = "android")]
pub mod android_files;
pub mod commands;
#[cfg(desktop)]
pub mod discord;
pub mod dto;
#[cfg(desktop)]
mod flyout;
pub mod lastfm;
#[cfg(desktop)]
mod media;
#[cfg(desktop)]
mod mini;
mod power;
mod sleep;
#[cfg(desktop)]
mod tray;
#[cfg(desktop)]
mod tray_buttons;
#[cfg(windows)]
mod trim;
pub mod vault;
mod webview_power;
pub use webview_power::{emit_awake, emit_noted};

use crate::dto::{PlayerStateDto, TransportDto};
use crate::state::AppState;
use pyxee_core::{Command, EngineEvent};
use pyxee_lyrics::{Cooldown, Lyrics};
#[cfg(desktop)]
use pyxee_shell::cli::{CliAction, parse_args};
use pyxee_shell::progress::Phase;
#[cfg(desktop)]
use pyxee_shell::progress::{TaskbarProgress, taskbar_progress};
use pyxee_shell::settings::{self, ShellSettings};
use pyxee_shell::sleep::SleepTimer;
#[cfg(desktop)]
use pyxee_shell::toast::ToastGate;
use pyxee_shell::uiprefs::{self, UiPrefs};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tauri::{AppHandle, Manager};
#[cfg(desktop)]
use tauri_plugin_autostart::ManagerExt as _;

pub const MAIN: &str = "main";

/// What was last pushed to the OS, so unchanged values are not sent again on every position tick.
#[cfg(desktop)]
#[derive(Default)]
struct Sent {
    progress: Option<TaskbarProgressKey>,
    track: Option<(u64, Option<String>)>,
    playback: Option<(u8, u64)>,
    /// The transport phase the notification-area buttons last showed.
    controls: Option<Phase>,
}

#[cfg(desktop)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TaskbarProgressKey(TaskbarProgress);

pub struct ShellState {
    pub settings: Mutex<ShellSettings>,
    pub settings_path: Option<PathBuf>,
    pub sleep: Mutex<SleepTimer>,
    pub lyrics: Mutex<HashMap<String, Lyrics>>,
    /// When the lyrics service refused the app, how long to leave it alone (see `pyxee_lyrics::Cooldown`).
    pub lyrics_cooldown: Mutex<Cooldown>,
    /// The cooldown's clock: milliseconds since the app started.
    pub clock: Instant,
    /// Set by "Quit" so closing the window really ends the app even with close-to-tray on.
    #[cfg(desktop)]
    pub quitting: AtomicBool,
    #[cfg(desktop)]
    pub flyout_hidden_at: Mutex<Option<Instant>>,
    /// After a sleep timer fired its fade-out stays at silence until playback starts again.
    restore_fade: AtomicBool,
    /// The song that is audible now (for "a song ended" and for the change toast).
    audible: Mutex<Option<u64>>,
    /// Decides which song changes get a toast (never a pile of them while the listener is away).
    #[cfg(desktop)]
    toasts: Mutex<ToastGate>,
    #[cfg(desktop)]
    sent: Mutex<Sent>,
    #[cfg(desktop)]
    media: Mutex<Option<media::Media>>,
    #[cfg(desktop)]
    discord: Mutex<Option<discord::Discord>>,
    lastfm: Mutex<Option<lastfm::Lastfm>>,
    #[cfg(desktop)]
    mini_dirty: AtomicBool,
    #[cfg(desktop)]
    mini_saved: Mutex<Option<Instant>>,
}

impl ShellState {
    pub fn load(path: Option<PathBuf>) -> Self {
        let (settings, warning) = match path.as_deref() {
            Some(p) => {
                let l = settings::load(p);
                (l.settings, l.warning)
            }
            None => (ShellSettings::default(), None),
        };
        if let Some(w) = &warning {
            log::warn!("{w}");
        }
        Self {
            settings: Mutex::new(settings),
            settings_path: path,
            sleep: Mutex::new(SleepTimer::new()),
            lyrics: Mutex::new(HashMap::new()),
            lyrics_cooldown: Mutex::new(Cooldown::default()),
            clock: Instant::now(),
            #[cfg(desktop)]
            quitting: AtomicBool::new(false),
            #[cfg(desktop)]
            flyout_hidden_at: Mutex::new(None),
            restore_fade: AtomicBool::new(false),
            audible: Mutex::new(None),
            #[cfg(desktop)]
            toasts: Mutex::new(ToastGate::default()),
            #[cfg(desktop)]
            sent: Mutex::new(Sent::default()),
            #[cfg(desktop)]
            media: Mutex::new(None),
            #[cfg(desktop)]
            discord: Mutex::new(None),
            lastfm: Mutex::new(None),
            #[cfg(desktop)]
            mini_dirty: AtomicBool::new(false),
            #[cfg(desktop)]
            mini_saved: Mutex::new(None),
        }
    }

    pub fn save_settings(&self) {
        let (Some(path), Ok(s)) = (&self.settings_path, self.settings.lock()) else {
            return;
        };
        if let Err(e) = settings::save(path, &s) {
            log::warn!("could not save shell settings: {e}");
        }
    }
}

/// The page's own settings (theme, Look, volume, ...), which the page keeps in the web view's `localStorage`, copied to
/// `ui-prefs.json` so they outlive that store (see `pyxee_shell::uiprefs`). The page sends the whole set whenever one
/// changes, and asks for it once at start to put back what the web view no longer has.
pub struct UiPrefsState {
    path: Option<PathBuf>,
    prefs: Mutex<UiPrefs>,
}

impl UiPrefsState {
    pub fn load(path: Option<PathBuf>) -> Self {
        let prefs = path.as_deref().map_or_else(UiPrefs::default, |p| {
            let loaded = uiprefs::load(p);
            if let Some(w) = &loaded.warning {
                log::warn!("{w}");
            }
            loaded.prefs
        });
        Self {
            path,
            prefs: Mutex::new(prefs),
        }
    }

    pub fn items(&self) -> BTreeMap<String, String> {
        self.prefs.lock().map_or_default(|p| p.items.clone())
    }

    /// Replaces the saved set (after cleaning it) and writes the file, unless nothing changed.
    pub fn replace(&self, items: BTreeMap<String, String>) -> std::io::Result<()> {
        let next = UiPrefs::sanitized(items);
        let mut current = self
            .prefs
            .lock()
            .map_err(|_| std::io::Error::other("the saved settings are unavailable"))?;
        if *current == next {
            return Ok(());
        }
        if let Some(path) = &self.path {
            uiprefs::save(path, &next)?;
        }
        *current = next;
        Ok(())
    }
}

/// The equalizer as it was saved, handed to the audio side before the first song plays.
fn apply_saved_equalizer(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let saved = shell.settings.lock().ok().map(|s| s.eq.clone());
    if let Some(eq) = saved {
        app.state::<crate::state::AppState>()
            .eq
            .set(eq.enabled, eq.preamp, &eq.gains);
    }
}

/// Tempo and pitch as they were saved, handed to the audio side before the first song plays.
fn apply_saved_tune(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let saved = shell.settings.lock().ok().map(|s| s.tune);
    if let Some(tune) = saved {
        app.state::<crate::state::AppState>()
            .tune
            .set(tune.tempo, tune.pitch);
    }
}

/// `SponsorBlock` as it was saved, handed to the audio side before the first song plays.
fn apply_saved_sponsorblock(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let saved = shell.settings.lock().ok().map(|s| s.sponsorblock.clone());
    if let Some(sb) = saved {
        app.state::<crate::state::AppState>()
            .sponsorblock
            .configure(sb.enabled, &sb.categories, &sb.api_url);
    }
}

/// Called once from `setup`, after `AppState` is managed.
#[cfg(desktop)]
pub fn init(app: &AppHandle, args: &[String]) {
    apply_saved_equalizer(app);
    apply_saved_tune(app);
    apply_saved_sponsorblock(app);
    let cli = parse_args(args);
    let hide_to_tray = cli.autostart
        && app
            .state::<ShellState>()
            .settings
            .lock()
            .is_ok_and(|s| s.close_to_tray);
    if let Err(e) = tray::init(app) {
        log::warn!("could not create the tray icon: {e}");
    }
    sync_on_top(app);
    let controls = app
        .state::<ShellState>()
        .settings
        .lock()
        .is_ok_and(|s| s.tray_controls);
    tray_buttons::sync(app, controls);
    sleep::spawn(app.clone());
    power::spawn(app.clone());
    if let Ok(mut m) = app.state::<ShellState>().media.lock() {
        *m = media::init(app);
    }
    sync_discord(app);
    sync_lastfm(app, false);
    sync_autostart(app);
    if let Some(w) = app.get_webview_window(MAIN) {
        if hide_to_tray {
            log::info!("started by Windows at sign-in: staying in the tray");
            let _ = w.hide();
            webview_power::set_active(&w, false);
        } else {
            // A window in view is left alone: the page gives back what it only needed to start by itself within about
            // half a minute, and Windows takes the rest when something else needs it. Forcing it out (a working-set trim)
            // made the page fault it all back in while it was being used.
            let _ = w.show();
        }
    }
    run_actions(app, &cli.actions);
}

/// Called once from `setup`, after `AppState` is managed. The media session's service and notification start with
/// the first song (`android::on_state`); the phone tells the app when its connection changes (`power::on_network`).
#[cfg(mobile)]
pub fn init(app: &AppHandle, _args: &[String]) {
    apply_saved_equalizer(app);
    apply_saved_tune(app);
    apply_saved_sponsorblock(app);
    sleep::spawn(app.clone());
    android::init(app);
    sync_lastfm(app, false);
}

/// What the `shell-settings` event carries: the settings after a change made outside the window (the tray menu).
#[cfg(desktop)]
pub const SHELL_EVENT: &str = "shell-settings";

/// Keeps the main window above other windows, or not, as the saved setting says, and the tray menu's tick in step.
#[cfg(desktop)]
pub fn sync_on_top(app: &AppHandle) {
    let want = app
        .state::<ShellState>()
        .settings
        .lock()
        .is_ok_and(|s| s.always_on_top);
    if let Some(w) = app.get_webview_window(MAIN)
        && let Err(e) = w.set_always_on_top(want)
    {
        log::warn!("could not keep the window on top: {e}");
    }
    tray::show_on_top(want);
}

/// The tray menu's "Always on top": turns it over, saves it, and tells the window so its Settings switch follows.
#[cfg(desktop)]
pub fn toggle_on_top(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let now = {
        let Ok(mut s) = shell.settings.lock() else {
            return;
        };
        s.always_on_top = !s.always_on_top;
        dto::ShellSettingsDto::from(&*s)
    };
    shell.save_settings();
    sync_on_top(app);
    if let Err(e) = emit_noted(app, SHELL_EVENT, now) {
        log::warn!("could not send the settings to the window: {e}");
    }
}

/// Makes Discord Rich Presence match the saved setting: starts it when it is on (and an application ID is
/// configured), and clears the presence and stops it when it is off. Safe to call at any time.
#[cfg(desktop)]
pub fn sync_discord(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    let want = shell.settings.lock().is_ok_and(|s| s.discord_presence);
    let stopped = {
        let Ok(mut slot) = shell.discord.lock() else {
            return;
        };
        match (want, slot.is_some()) {
            (true, false) => {
                *slot = discord::init();
                None
            }
            (false, true) => {
                log::info!("discord presence: off (turned off in Settings)");
                slot.take()
            }
            _ => None,
        }
    };
    // Outside the lock: clearing waits for Discord (a second at most) and `on_state` must not be held up by it.
    if let Some(discord) = stopped {
        discord.shutdown();
    }
}

/// Makes Last.fm scrobbling match the saved setting: starts it when it is on (signing in first if there is no saved
/// session), and sends what is still waiting and stops it when it is off. `announce` says why it cannot start (a
/// build without a Last.fm application) to the listener, which is only wanted right after they turned it on.
/// Safe to call at any time.
/// Where scrobbles that could not be sent yet are kept (next to the settings), if there is a data folder.
fn lastfm_queue_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    let shell = app.state::<ShellState>();
    let dir = shell.settings_path.as_deref()?.parent()?.to_path_buf();
    Some(dir.join("lastfm-queue.json"))
}

pub fn sync_lastfm(app: &AppHandle, announce: bool) {
    let shell = app.state::<ShellState>();
    let (want, legacy) = shell.settings.lock().map_or((false, None), |s| {
        (s.lastfm_scrobbling, s.lastfm_session.clone())
    });
    let session = lastfm_session(app, legacy);
    let mut refused = None;
    let stopped = {
        let Ok(mut slot) = shell.lastfm.lock() else {
            return;
        };
        match (want, slot.is_some()) {
            (true, false) => {
                let handle = app.clone();
                match lastfm::init(session, lastfm_queue_file(app), move |e| {
                    on_lastfm_event(&handle, e);
                }) {
                    Ok(l) => *slot = Some(l),
                    Err(why) => refused = announce.then_some(why),
                }
                None
            }
            (false, true) => {
                log::info!("last.fm: off (turned off in Settings)");
                slot.take()
            }
            _ => None,
        }
    };
    if let Some(why) = refused {
        notify(app, why);
    }
    // Outside the lock: sending what is left can take a moment and `on_state` must not be held up by it.
    if let Some(lastfm) = stopped {
        // Turned off in Settings: what could not be sent is not kept for a later start (the listener said no). The
        // thread deletes it itself, in order with its other messages; the file is also removed here at once, in case
        // the thread is busy with a slow request and does not get to it for a while.
        lastfm.forget();
        if let Some(file) = lastfm_queue_file(app) {
            let _ = std::fs::remove_file(file);
        }
    }
}

fn notify(app: &AppHandle, message: String) {
    log::info!("notice shown to the listener: {message}");
    show_notice(app, message);
}

/// Shows `message` in the window without writing it to the log.
fn show_notice(app: &AppHandle, message: String) {
    if let Err(e) = emit_noted(
        app,
        crate::state::NOTICE_EVENT,
        crate::dto::NoticeDto { message },
    ) {
        log::warn!("could not send a notice to the window: {e}");
    }
}

/// What the Last.fm thread reports: something to tell the listener, or a session key to keep or to forget.
fn on_lastfm_event(app: &AppHandle, e: lastfm::Event) {
    match e {
        lastfm::Event::Notice(message) => notify(app, message),
        lastfm::Event::OpenYourself(url) => {
            log::info!("last.fm: showing the sign-in page's address to the listener");
            show_notice(
                app,
                format!("Last.fm: open this page to allow Pyxee: {url}"),
            );
        }
        lastfm::Event::Session(key) => set_lastfm_session(app, Some(key)),
        lastfm::Event::SessionLost => set_lastfm_session(app, None),
    }
}

/// The saved Last.fm session key, from the Windows Credential Manager. An older version kept it in the settings file:
/// it is moved into the vault the first time it is seen there, and the file forgets it.
fn lastfm_session(app: &AppHandle, legacy: Option<String>) -> Option<String> {
    let Some(key) = legacy else {
        return lastfm::vault::load();
    };
    if lastfm::vault::store(&key).is_ok()
        && let Some(shell) = app.try_state::<ShellState>()
    {
        if let Ok(mut s) = shell.settings.lock() {
            s.lastfm_session = None;
        }
        shell.save_settings();
    }
    Some(key)
}

fn set_lastfm_session(app: &AppHandle, key: Option<String>) {
    let Some(shell) = app.try_state::<ShellState>() else {
        return;
    };
    {
        // Held while the vault is written: turning scrobbling off or clearing the Last.fm data takes this lock first, so
        // a sign-in that was still being answered then cannot put a key back afterwards (the thread is only waited for
        // briefly, and its request can take longer).
        let Ok(mut s) = shell.settings.lock() else {
            return;
        };
        // The key goes into the vault; only where that is not possible does it stay in the settings file.
        s.lastfm_session = if let Some(k) = key {
            if !s.lastfm_scrobbling {
                return;
            }
            match lastfm::vault::store(&k) {
                Ok(()) => None,
                Err(_) => Some(k),
            }
        } else {
            lastfm::vault::forget();
            None
        };
    }
    shell.save_settings();
}

/// Clears everything Pyxee keeps for Last.fm: turns scrobbling off, stops its thread, deletes the scrobbles that were
/// waiting to be sent and forgets the saved sign-in (the Credential Manager entry and, from an older version, the copy
/// in the settings file). What Last.fm already has stays on the user's Last.fm account. Turning scrobbling on again
/// opens the browser to sign in again.
pub fn clear_lastfm(app: &AppHandle) {
    let Some(shell) = app.try_state::<ShellState>() else {
        return;
    };
    // The settings file's copy goes first: `sync_lastfm` would otherwise move it into the vault again.
    if let Ok(mut s) = shell.settings.lock() {
        s.lastfm_scrobbling = false;
        s.lastfm_session = None;
    }
    shell.save_settings();
    sync_lastfm(app, false);
    // After the thread has stopped, so a sign-in that finished a moment ago cannot put the key back.
    lastfm::vault::forget();
    if let Some(file) = lastfm_queue_file(app) {
        let _ = std::fs::remove_file(file);
    }
}

/// Makes Windows' start-with-sign-in match the saved setting (the user may have removed it in Task Manager).
#[cfg(desktop)]
pub fn sync_autostart(app: &AppHandle) {
    let want = app
        .state::<ShellState>()
        .settings
        .lock()
        .is_ok_and(|s| s.start_with_windows);
    let manager = app.autolaunch();
    match manager.is_enabled() {
        Ok(have) if have != want => {
            let r = if want {
                manager.enable()
            } else {
                manager.disable()
            };
            if let Err(e) = r {
                log::warn!(
                    "could not {} start with Windows: {e}",
                    if want { "enable" } else { "disable" }
                );
            }
        }
        Ok(_) => {}
        Err(e) => log::warn!("could not read the start-with-Windows state: {e}"),
    }
}

/// A second launch or a jump-list task: forward its actions to the running player.
#[cfg(desktop)]
pub fn on_second_launch(app: &AppHandle, argv: &[String]) {
    let cli = parse_args(argv);
    if cli.actions.is_empty() {
        show_main(app);
    }
    run_actions(app, &cli.actions);
}

#[cfg(desktop)]
pub(crate) fn run_actions(app: &AppHandle, actions: &[CliAction]) {
    for a in actions {
        match a {
            CliAction::PlayPause => command(app, Command::Toggle),
            CliAction::Play => command(app, Command::Resume),
            CliAction::Pause => command(app, Command::Pause),
            CliAction::Next => command(app, Command::Next),
            CliAction::Previous => command(app, Command::Previous),
            CliAction::Mini => mini::toggle(app),
        }
    }
}

pub fn command(app: &AppHandle, c: Command) {
    crate::state::publish(app, |p| p.command(c));
}

#[cfg(desktop)]
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        webview_power::set_active(&w, true);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Really ends the app: saves, flushes settings, and exits even if close-to-tray is on.
#[cfg(desktop)]
pub fn quit(app: &AppHandle) {
    let shell = app.state::<ShellState>();
    shell.quitting.store(true, Ordering::Relaxed);
    mini::flush(app);
    app.state::<AppState>().save_session();
    // Take the presence down while the process is still alive; waits at most a second.
    let discord = shell.discord.lock().ok().and_then(|mut d| d.take());
    if let Some(discord) = discord {
        discord.shutdown();
    }
    // Sends the scrobbles still waiting; also at most a couple of seconds.
    let lastfm = shell.lastfm.lock().ok().and_then(|mut l| l.take());
    if let Some(lastfm) = lastfm {
        lastfm.shutdown();
    }
    app.exit(0);
}

/// Window events from `main.rs`.
#[cfg(desktop)]
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let app = window.app_handle();
    match (window.label(), event) {
        (MAIN, tauri::WindowEvent::CloseRequested { api, .. }) => {
            let shell = app.state::<ShellState>();
            let to_tray = shell.settings.lock().is_ok_and(|s| s.close_to_tray);
            if to_tray && !shell.quitting.load(Ordering::Relaxed) {
                api.prevent_close();
                let _ = window.hide();
                if let Some(w) = app.get_webview_window(MAIN) {
                    webview_power::set_active(&w, false);
                }
            } else {
                quit(app);
            }
        }
        // Minimized or restored: a minimized window is as invisible as one in the tray. (Hidden stays asleep.)
        (MAIN, tauri::WindowEvent::Resized(_)) => {
            let active =
                window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
            if let Some(w) = app.get_webview_window(MAIN) {
                webview_power::set_active(&w, active);
            }
        }
        (MAIN, tauri::WindowEvent::Focused(true)) => {
            if let Ok(mut g) = app.state::<ShellState>().toasts.lock() {
                g.window_focused();
            }
            // A window that has focus is on screen: whichever way it got there, its page must be awake.
            if let Some(w) = app.get_webview_window(MAIN) {
                webview_power::set_active(&w, true);
            }
        }
        (flyout::LABEL, tauri::WindowEvent::Focused(false)) => flyout::hide(app),
        (mini::LABEL, tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)) => {
            mini::on_moved(app);
        }
        (mini::LABEL, tauri::WindowEvent::CloseRequested { api, .. }) => {
            // Closing the mini player only hides it; it keeps its place.
            api.prevent_close();
            mini::hide(app);
        }
        _ => {}
    }
}

/// The window's events on Android: the app has one window, which the system closes and opens again as it likes; the
/// music and its notification carry on without it.
#[cfg(mobile)]
pub fn on_window_event(_window: &tauri::Window, _event: &tauri::WindowEvent) {}

/// The transport as the system's media controls see it, and the song it is about.
fn phase_of(t: &TransportDto) -> (Phase, Option<u64>) {
    match t {
        TransportDto::Idle => (Phase::Idle, None),
        TransportDto::Loading { id } | TransportDto::Stalled { id } => (Phase::Loading, Some(*id)),
        TransportDto::Playing { id } => (Phase::Playing, Some(*id)),
        TransportDto::Paused { id, .. } => (Phase::Paused, Some(*id)),
        TransportDto::Failed { id, .. } => (Phase::Failed, Some(*id)),
    }
}

/// After every state change the player publishes. Cheap: it only touches the OS when something visible changed.
#[cfg(mobile)]
pub fn on_state(app: &AppHandle, s: &PlayerStateDto) {
    let Some(shell) = app.try_state::<ShellState>() else {
        return;
    };
    let entry = s.current.and_then(|id| s.queue.iter().find(|e| e.id == id));
    let (phase, id) = phase_of(&s.transport);
    if phase == Phase::Playing && shell.restore_fade.swap(false, Ordering::Relaxed) {
        app.state::<AppState>().volume.set_fade(1.0);
    }
    android::on_state(app, s, phase);
    if let Ok(guard) = shell.lastfm.lock()
        && let Some(lastfm) = guard.as_ref()
    {
        lastfm.on_state(phase, id, entry.map(|e| &e.track), s.position_ms);
    }
}

/// After every state change the player publishes. Cheap: it only touches the OS when something visible changed.
#[cfg(desktop)]
pub fn on_state(app: &AppHandle, s: &PlayerStateDto) {
    let Some(shell) = app.try_state::<ShellState>() else {
        return;
    };
    let entry = s.current.and_then(|id| s.queue.iter().find(|e| e.id == id));
    let duration = entry.and_then(|e| e.track.duration_ms);
    let (phase, id) = phase_of(&s.transport);

    if phase == Phase::Playing && shell.restore_fade.swap(false, Ordering::Relaxed) {
        app.state::<AppState>().volume.set_fade(1.0);
    }

    let Ok(mut sent) = shell.sent.lock() else {
        return;
    };

    let progress = taskbar_progress(phase, s.position_ms, duration);
    if sent.progress != Some(TaskbarProgressKey(progress)) {
        sent.progress = Some(TaskbarProgressKey(progress));
        apply_taskbar_progress(app, progress);
    }

    let track_key = entry.map(|e| (e.id, e.track.thumbnail.clone()));
    if sent.track != track_key {
        sent.track.clone_from(&track_key);
        if let Some(e) = entry {
            tray::set_tooltip(
                app,
                &pyxee_shell::tray_controls::track_tooltip(&e.track.title, &e.track.artist),
            );
        } else {
            tray::set_tooltip(app, "Pyxee");
        }
        if let (Some(m), Ok(mut guard)) = (entry, shell.media.lock())
            && let Some(media) = guard.as_mut()
        {
            media.set_track(&m.track);
        }
        sent.playback = None; // new song: send its state afresh
    }

    if sent.controls != Some(phase) {
        sent.controls = Some(phase);
        tray_buttons::update(app, phase);
    }

    let key = (
        match phase {
            Phase::Playing => 1,
            Phase::Paused => 2,
            Phase::Idle => 0,
            _ => 3,
        },
        s.position_ms / 1000,
    );
    if sent.playback != Some(key) {
        sent.playback = Some(key);
        if let Ok(mut guard) = shell.media.lock()
            && let Some(media) = guard.as_mut()
        {
            media.set_playback(phase, s.position_ms, id.is_some());
        }
    }

    // Discord decides for itself (and cheaply) whether anything changed enough to be worth sending.
    if let Ok(guard) = shell.discord.lock()
        && let Some(discord) = guard.as_ref()
    {
        discord.on_state(phase, entry.map(|e| &e.track), s.position_ms);
    }
    if let Ok(guard) = shell.lastfm.lock()
        && let Some(lastfm) = guard.as_ref()
    {
        lastfm.on_state(phase, id, entry.map(|e| &e.track), s.position_ms);
    }
}

#[cfg(desktop)]
fn apply_taskbar_progress(app: &AppHandle, p: TaskbarProgress) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    let Some(w) = app.get_webview_window(MAIN) else {
        return;
    };
    let (status, progress) = match p {
        TaskbarProgress::None => (ProgressBarStatus::None, None),
        TaskbarProgress::Indeterminate => (ProgressBarStatus::Indeterminate, None),
        TaskbarProgress::Normal(n) => (ProgressBarStatus::Normal, Some(u64::from(n))),
        TaskbarProgress::Paused(n) => (ProgressBarStatus::Paused, Some(u64::from(n))),
        TaskbarProgress::Error => (ProgressBarStatus::Error, Some(100)),
    };
    if let Err(e) = w.set_progress_bar(ProgressBarState {
        status: Some(status),
        progress,
    }) {
        log::debug!("taskbar progress not applied: {e}");
    }
}

/// Engine events seen after the player has processed them: a song ended (sleep timer), a song became audible (toast).
pub fn on_engine_event(app: &AppHandle, e: &EngineEvent) {
    let Some(shell) = app.try_state::<ShellState>() else {
        return;
    };
    match e {
        EngineEvent::Audible { id } => {
            let changed = shell
                .audible
                .lock()
                .is_ok_and(|mut a| a.replace(id.0) != Some(id.0));
            #[cfg(desktop)]
            if changed {
                toast_for(app, id.0);
            }
            #[cfg(mobile)]
            let _ = changed;
        }
        EngineEvent::Ended { id } => {
            let genuine = shell
                .audible
                .lock()
                .is_ok_and(|mut a| a.take() == Some(id.0));
            if genuine {
                sleep::on_track_finished(app);
            }
        }
        _ => {}
    }
}

#[cfg(desktop)]
fn toast_for(app: &AppHandle, id: u64) {
    use tauri_plugin_notification::NotificationExt;
    let shell = app.state::<ShellState>();
    if !shell.settings.lock().is_ok_and(|s| s.toast_on_change) {
        return;
    }
    // Only when the window is not in front of the user (the player bar already shows the song then), and not as a
    // pile while they are away: see `pyxee_shell::toast`.
    let focused = app
        .get_webview_window(MAIN)
        .is_some_and(|w| w.is_focused().unwrap_or(false));
    let now_ms = shell.clock.elapsed().as_millis() as u64;
    if !shell
        .toasts
        .lock()
        .is_ok_and(|mut g| g.allow(id, now_ms, focused))
    {
        return;
    }
    let track = app
        .state::<AppState>()
        .player()
        .queue()
        .get(pyxee_core::EntryId(id))
        .map(|e| e.track.clone());
    if let Some(t) = track
        && let Err(e) = app
            .notification()
            .builder()
            .title(&t.title)
            .body(&t.artist)
            .show()
    {
        log::debug!("toast not shown: {e}");
    }
}

/// The player's phase right now (for code that is not handed a state, like the taskbar button callback).
#[cfg(desktop)]
pub(crate) fn current_phase(app: &AppHandle) -> (Phase, bool) {
    let Some(state) = app.try_state::<AppState>() else {
        return (Phase::Idle, false);
    };
    let p = state.player();
    let dto = crate::dto::state_dto(&p);
    (phase_of(&dto.transport).0, dto.current.is_some())
}
