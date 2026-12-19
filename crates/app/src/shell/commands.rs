//! Commands the UI calls for the shell features.

// Tauri hands a command its arguments by value (`State`, `AppHandle`, the deserialised payload): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

use super::dto::{AudioDeviceDto, AudioDevicesDto};
use super::dto::{
    EqDto, LyricsDto, ShellSettingsDto, SleepSettingDto, SleepStateDto, SleepStatusDto,
    SponsorBlockDto, TuneDto,
};
use super::{ShellState, UiPrefsState, sleep};
use super::{flyout, mini};
use crate::state::{AppState, now_ms};
use pyxee_audio::output::{DeviceIdent, list_outputs};
use pyxee_shell::settings::OUTPUT_DEVICE_ID_MAX;
use pyxee_shell::settings::{EqSettings, SponsorBlockSettings, TuneSettings};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// The most a cover may weigh for the app to fetch it (a 64 px thumbnail is a few KB).
const COVER_MAX_BYTES: u64 = 512 * 1024;

/// True for an https address on `YouTube`'s or Google's image hosts, the only places covers come from.
fn cover_host_ok(url: &str) -> bool {
    pyxee_sources::is_cover_host(url)
}

/// The bytes of a cover, for the colour of the album art. The page cannot read the pixels of an image from another
/// site unless that site allows it, so the app fetches the (small) picture itself and hands it over.
#[tauri::command]
pub async fn cover_bytes(url: String) -> Result<tauri::ipc::Response, String> {
    // The cover of a song on this PC: read from the file itself (the address names it, and only a song is opened).
    if let Some(song) = pyxee_sources::local::cover_url_path(&url) {
        let cover =
            tauri::async_runtime::spawn_blocking(move || pyxee_sources::local::read_cover(&song))
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "this song has no cover".to_string())?;
        return Ok(tauri::ipc::Response::new(cover.bytes));
    }
    if !cover_host_ok(&url) {
        return Err("not a cover address".into());
    }
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        // No redirects: a cover host that sends the app somewhere else is not a cover host this app vetted.
        let agent: ureq::Agent = pyxee_net::agent_config()
            .timeout_global(Some(Duration::from_secs(8)))
            .max_redirects(0)
            .build()
            .into();
        let mut response =
            pyxee_net::retry_stale(|| agent.get(&url).call()).map_err(|e| e.to_string())?;
        // With redirects off a redirect comes back as an ordinary answer: it is not a picture.
        if !response.status().is_success() {
            return Err(format!("the cover address answered {}", response.status()));
        }
        response
            .body_mut()
            .with_config()
            .limit(COVER_MAX_BYTES)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => "the cover is too large".to_string(),
                e => e.to_string(),
            })
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Synced lyrics for a song (see `pyxee_runtime::lyrics`): its own `.lrc` file, the answers kept for the session and
/// on disk with the offline songs, then LRCLIB.
#[tauri::command]
pub async fn lyrics_get(
    app: AppHandle,
    key: String,
    title: String,
    artist: String,
    duration_ms: Option<u64>,
) -> LyricsDto {
    let state = Arc::clone(&app.state::<AppState>());
    tauri::async_runtime::spawn_blocking(move || {
        pyxee_runtime::api::lyrics(&state, &key, &title, &artist, duration_ms)
    })
    .await
    .unwrap_or_else(|e| LyricsDto::Error {
        message: format!("lyrics lookup stopped: {e}"),
    })
}

#[tauri::command]
pub fn sleep_set(app: AppHandle, setting: SleepSettingDto) {
    sleep::set(&app, setting.into());
}

#[tauri::command]
pub fn sleep_cancel(app: AppHandle) {
    sleep::cancel(&app);
}

#[tauri::command]
pub fn sleep_extend(app: AppHandle, minutes: u32) {
    sleep::extend(&app, minutes);
}

#[tauri::command]
pub fn sleep_get(app: AppHandle) -> SleepStateDto {
    let shell = app.state::<ShellState>();
    let status = shell
        .sleep
        .lock()
        .ok()
        .and_then(|t| t.status(now_ms().max(0) as u64))
        .map(SleepStatusDto::from);
    SleepStateDto { status }
}

#[tauri::command]
pub fn shell_get(app: AppHandle) -> ShellSettingsDto {
    let shell = app.state::<ShellState>();
    let settings = shell.settings.lock().map(|s| ShellSettingsDto::from(&*s));
    settings.unwrap_or(ShellSettingsDto {
        close_to_tray: false,
        start_with_windows: false,
        toast_on_change: false,
        tray_controls: false,
        flyout_on_click: true,
        always_on_top: false,
        discord_presence: false,
        lastfm_scrobbling: false,
        check_prereleases: false,
    })
}

// Off the window's thread: saving, start-with-Windows and stopping Last.fm (which waits for its thread) can each take a
// moment, and the window would freeze meanwhile. The tray buttons and the window are changed on the main thread.
#[tauri::command(async)]
pub fn shell_set(app: AppHandle, settings: ShellSettingsDto) -> Result<ShellSettingsDto, String> {
    let shell = app.state::<ShellState>();
    let _change = shell
        .lastfm_changes
        .lock()
        .map_err(|_| "Settings are unavailable.")?;
    let lastfm_turned_on;
    {
        let mut s = shell
            .settings
            .lock()
            .map_err(|_| "Settings are unavailable.".to_string())?;
        lastfm_turned_on = !s.lastfm_scrobbling && settings.lastfm_scrobbling;
        s.close_to_tray = settings.close_to_tray;
        s.start_with_windows = settings.start_with_windows;
        s.toast_on_change = settings.toast_on_change;
        s.tray_controls = settings.tray_controls;
        s.flyout_on_click = settings.flyout_on_click;
        s.always_on_top = settings.always_on_top;
        s.discord_presence = settings.discord_presence;
        if s.lastfm_scrobbling && !settings.lastfm_scrobbling {
            shell
                .lastfm_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        s.lastfm_scrobbling = settings.lastfm_scrobbling;
        s.check_prereleases = settings.check_prereleases;
    }
    shell.save_settings();
    super::sync_autostart(&app);
    let (handle, tray_controls) = (app.clone(), settings.tray_controls);
    if let Err(e) = app.run_on_main_thread(move || {
        super::tray_buttons::sync(&handle, tray_controls);
        super::sync_on_top(&handle);
    }) {
        log::warn!("could not apply the window settings: {e}");
    }
    super::sync_discord(&app);
    super::sync_lastfm(&app, lastfm_turned_on);
    Ok(settings)
}

/// The devices as the window shows them, with the choice that is saved.
fn devices_dto(app: &AppHandle, found: Vec<(DeviceIdent, bool)>) -> AudioDevicesDto {
    let selected = app.try_state::<ShellState>().and_then(|shell| {
        shell
            .settings
            .lock()
            .ok()
            .and_then(|s| s.output_device.clone())
    });
    AudioDevicesDto {
        devices: found
            .into_iter()
            .map(|(d, is_default)| AudioDeviceDto {
                id: d.id,
                name: d.name,
                is_default,
            })
            .collect(),
        selected,
    }
}

/// Settings > Playback > Output device: the devices that are connected and the one chosen. Listing them asks the
/// system, so it runs off the window's thread.
// Tauri hands a command its `AppHandle` by value: the signature is not ours to change.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub async fn audio_devices_get(app: AppHandle) -> Result<AudioDevicesDto, String> {
    let found = tauri::async_runtime::spawn_blocking(list_outputs)
        .await
        .map_err(|e| e.to_string())?;
    Ok(devices_dto(&app, found))
}

/// Chooses the output device (`None`: follow the system default again). Only the id of a device that is connected is
/// accepted, so nothing but what the system itself listed is ever saved. The audio thread follows the change within a
/// moment. Resolves to the list as it is now.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub async fn audio_device_set(
    app: AppHandle,
    id: Option<String>,
) -> Result<AudioDevicesDto, String> {
    if let Some(id) = &id
        && (id.is_empty() || id.len() > OUTPUT_DEVICE_ID_MAX)
    {
        return Err("That is not an output device.".into());
    }
    let found = tauri::async_runtime::spawn_blocking(list_outputs)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(id) = &id
        && !found.iter().any(|(d, _)| d.id == *id)
    {
        return Err("That output device is not connected.".into());
    }
    {
        let shell = app.state::<ShellState>();
        let mut s = shell
            .settings
            .lock()
            .map_err(|_| "Settings are unavailable.".to_string())?;
        s.output_device = id;
    }
    app.state::<ShellState>().save_settings();
    Ok(devices_dto(&app, found))
}

/// Settings > Connections > "Clear Last.fm data": signs out, deletes the saved sign-in and the scrobbles waiting to be
/// sent, and turns scrobbling off. Resolves to the settings now in effect.
// Off the window's thread: it waits for the Last.fm thread to stop.
#[tauri::command(async)]
pub fn lastfm_clear(app: AppHandle) -> Result<ShellSettingsDto, String> {
    super::clear_lastfm(&app)?;
    Ok(shell_get(app))
}

/// The page's saved settings (see [`UiPrefsState`]): asked once at start, before the page reads its own store.
#[tauri::command]
pub fn ui_prefs_get(app: AppHandle) -> BTreeMap<String, String> {
    app.state::<UiPrefsState>().items()
}

/// Saves the page's settings: the whole set, whenever one of them changed.
#[tauri::command]
pub fn ui_prefs_set(app: AppHandle, items: BTreeMap<String, String>) -> Result<(), String> {
    app.state::<UiPrefsState>()
        .replace(items)
        .map_err(|e| format!("Could not save the settings: {e}"))
}

#[tauri::command]
pub fn tune_get(app: AppHandle) -> TuneDto {
    let shell = app.state::<ShellState>();
    let tune = shell.settings.lock().map(|s| s.tune);
    TuneDto::from(tune.unwrap_or_default())
}

/// Sets tempo and pitch: heard from the next audio buffer on. `save` is false while a slider is being dragged and true
/// when it is let go or reset, like `eq_set`.
#[tauri::command]
pub fn tune_set(app: AppHandle, tune: TuneDto, save: bool) -> Result<TuneDto, String> {
    let tune = TuneSettings::from(tune);
    app.state::<AppState>().tune.set(tune.tempo, tune.pitch);
    let shell = app.state::<ShellState>();
    shell
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .tune = tune;
    if save {
        shell.save_settings();
    }
    Ok(TuneDto::from(tune))
}

#[tauri::command]
pub fn eq_get(app: AppHandle) -> EqDto {
    let shell = app.state::<ShellState>();
    let settings = shell.settings.lock().map(|s| EqDto::from(&s.eq));
    settings.unwrap_or_else(|_| EqDto::from(&EqSettings::default()))
}

/// Sets the equalizer: heard from the next audio buffer on. `save` is false while a slider is being dragged (every
/// step would otherwise rewrite the settings file) and true when it is let go or a switch or preset is used.
#[tauri::command]
pub fn eq_set(app: AppHandle, eq: EqDto, save: bool) -> Result<EqDto, String> {
    let eq = EqSettings::from(eq);
    app.state::<AppState>()
        .eq
        .set(eq.enabled, eq.preamp, &eq.gains);
    let shell = app.state::<ShellState>();
    shell
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .eq = eq.clone();
    if save {
        shell.save_settings();
    }
    Ok(EqDto::from(&eq))
}

#[tauri::command]
pub fn sponsorblock_get(app: AppHandle) -> SponsorBlockDto {
    let shell = app.state::<ShellState>();
    let settings = shell
        .settings
        .lock()
        .map(|s| SponsorBlockDto::from(&s.sponsorblock));
    settings.unwrap_or_else(|_| SponsorBlockDto::from(&SponsorBlockSettings::default()))
}

/// Sets `SponsorBlock`: the categories are cleaned up and a server address that is not plain `https` is refused, so
/// what is saved is what is used. Takes effect at the next look at the song that plays.
#[tauri::command]
pub fn sponsorblock_set(
    app: AppHandle,
    settings: SponsorBlockDto,
) -> Result<SponsorBlockDto, String> {
    let api_url = pyxee_sources::sponsorblock::normalize_api_url(&settings.api_url)
        .ok_or("The server address must start with https:// and have no login, query or #.")?;
    let saved = SponsorBlockSettings {
        enabled: settings.enabled,
        categories: pyxee_sources::sponsorblock::sanitize_categories(&settings.categories),
        // The public server is kept as "empty", so a later default change is followed.
        api_url: if api_url == pyxee_sources::sponsorblock::DEFAULT_API {
            String::new()
        } else {
            api_url
        },
    };
    app.state::<crate::state::AppState>()
        .sponsorblock
        .configure(saved.enabled, &saved.categories, &saved.api_url);
    let shell = app.state::<ShellState>();
    shell
        .settings
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?
        .sponsorblock = saved.clone();
    shell.save_settings();
    Ok(SponsorBlockDto::from(&saved))
}

#[tauri::command]
pub fn flyout_hide(app: AppHandle) {
    flyout::hide(&app);
}

/// "Open Pyxee" from the flyout.
#[tauri::command]
pub fn flyout_open_main(app: AppHandle) {
    flyout::hide(&app);
    super::show_main(&app);
}

/// Async, so it runs off the main thread: building the mini player's window from a synchronous command (on the main
/// thread) hangs on Windows, as Tauri documents, and the player bar's Mini player button is the first caller that builds it.
#[tauri::command]
pub async fn mini_toggle(app: AppHandle) {
    mini::toggle(&app);
}

#[tauri::command]
pub fn main_show(app: AppHandle) {
    super::show_main(&app);
}
