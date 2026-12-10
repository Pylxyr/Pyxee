//! Android's side of the shell: the media session (notification, lock screen, Bluetooth and headset buttons) with its
//! foreground service, audio focus, the headphones coming out, the network, the system bars and the browser.
//!
//! The Kotlin half is `dev.pyxee.app.PyxeePlugin` and `PlaybackBridge` in `gen/android`. It does not play anything:
//! the engine plays as on the desktop (cpal over `AAudio`), and the session is a mirror of the player that turns the
//! system's buttons back into player commands (`SystemEvent`). What it is told, and when, is decided by
//! `pyxee_shell::media_session`.
//!
//! Threads: a plugin call waits for the app's main thread, and the system's events arrive on it. So no call to the
//! Kotlin side is ever made from the main thread, and no event is handled on it: both go through one worker thread
//! (`Job`), which also keeps them in order.

use crate::dto::PlayerStateDto;
use crate::state::AppState;
use base64::Engine as _;
use pyxee_core::Command;
use pyxee_shell::media_session::{
    Change, SessionSong, SessionSync, SessionUpdate, Snapshot, Song, SystemEvent, state_name,
    wants_session,
};
use pyxee_shell::power::NetState;
use pyxee_shell::progress::Phase;
use serde::Serialize;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// The Kotlin package and class of the plugin.
const PLUGIN_PACKAGE: &str = "dev.pyxee.app";
const PLUGIN_CLASS: &str = "PyxeePlugin";
/// The window is told when the network changes (whether it is metered decides what is fetched ahead, see
/// `network.svelte.ts`).
pub const NETWORK_EVENT: &str = "network-changed";

static HANDLE: OnceLock<PluginHandle<Wry>> = OnceLock::new();
static WORKER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
static SYNC: Mutex<Option<SessionSync>> = Mutex::new(None);
/// The clock the session's positions are measured against.
static CLOCK: OnceLock<Instant> = OnceLock::new();

enum Job {
    /// Register for the system's events (once, first).
    Watch(AppHandle),
    Session(SessionUpdate),
    Event(AppHandle, SystemEvent),
}

/// The plugin that loads the Kotlin side when the app starts.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("pyxee-android")
        .setup(|_app, api| {
            let handle = api.register_android_plugin(PLUGIN_PACKAGE, PLUGIN_CLASS)?;
            let _ = HANDLE.set(handle);
            Ok(())
        })
        .build()
}

fn handle() -> Result<&'static PluginHandle<Wry>, String> {
    HANDLE
        .get()
        .ok_or_else(|| "The Android side of Pyxee is not loaded.".to_string())
}

fn now_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Lets every HTTPS connection be checked by Android's own certificate verifier (`rustls-platform-verifier`, which
/// `ureq` uses everywhere): it needs the JVM and the app's context before the first request. Called first in `setup`.
pub fn init_tls() {
    let ctx = ndk_context::android_context();
    // SAFETY: `ndk_context` holds the process's `JavaVM` pointer, set by the activity before the app's code runs.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
    let done = vm.attach_current_thread(|env| -> Result<(), jni::errors::Error> {
        // SAFETY: the application context `ndk_context` keeps a global reference to for the life of the process.
        let context = unsafe { jni::objects::JObject::from_raw(env, ctx.context().cast()) };
        rustls_platform_verifier::android::init_with_env(env, context)
    });
    if let Err(e) = done {
        log::error!("android: the certificate verifier could not start, HTTPS will fail: {e}");
    }
}

/// Starts the worker and registers for the system's events. Called once from `shell::init`.
pub fn init(app: &AppHandle) {
    let (tx, rx) = channel::<Job>();
    let spawned = std::thread::Builder::new()
        .name("android-session".into())
        .spawn(move || {
            for job in rx {
                match job {
                    Job::Watch(app) => watch(&app),
                    Job::Session(update) => send_session(&update),
                    Job::Event(app, event) => on_event(&app, event),
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("android: could not start the media session thread: {e}");
        return;
    }
    let _ = WORKER.set(Mutex::new(tx));
    submit(Job::Watch(app.clone()));
}

fn submit(job: Job) {
    if let Some(Ok(tx)) = WORKER.get().map(Mutex::lock) {
        let _ = tx.send(job);
    }
}

#[derive(Serialize)]
struct WatchArgs {
    channel: Channel,
}

/// Hands the Kotlin side a channel for the system's events. They arrive on the main thread, so each is passed on to
/// the worker at once.
fn watch(app: &AppHandle) {
    let Ok(handle) = handle() else {
        return;
    };
    let events_app = app.clone();
    let channel = Channel::new(move |body: InvokeResponseBody| {
        let text = match body {
            InvokeResponseBody::Json(text) => text,
            InvokeResponseBody::Raw(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        };
        match SystemEvent::from_json(&text) {
            Some(event) => submit(Job::Event(events_app.clone(), event)),
            None => log::debug!("android: unknown system event {text}"),
        }
        Ok(())
    });
    if let Err(e) = handle.run_mobile_plugin::<()>("watch", WatchArgs { channel }) {
        log::warn!("android: the media session cannot receive the system's buttons: {e}");
    }
}

fn send_session(update: &SessionUpdate) {
    let Ok(handle) = handle() else {
        return;
    };
    if let Err(e) = handle.run_mobile_plugin::<()>("session", update) {
        log::warn!("android: the media session was not updated: {e}");
        // Send everything again with the next state, so the session does not stay behind.
        if let Ok(mut sync) = SYNC.lock()
            && let Some(sync) = sync.as_mut()
        {
            sync.reset();
        }
    }
}

fn on_event(app: &AppHandle, event: SystemEvent) {
    let command = match event {
        SystemEvent::Play => Command::Resume,
        SystemEvent::Pause | SystemEvent::Stop => Command::Pause,
        SystemEvent::Toggle => Command::Toggle,
        SystemEvent::Next => Command::Next,
        SystemEvent::Previous => Command::Previous,
        SystemEvent::Seek { position_ms } => Command::Seek(position_ms),
        SystemEvent::Duck { gain } => {
            app.state::<AppState>().volume.set_duck(gain);
            return;
        }
        SystemEvent::Unduck => {
            app.state::<AppState>().volume.set_duck(1.0);
            return;
        }
        SystemEvent::Visible { visible } => {
            super::webview_power::set_visible(super::MAIN, visible);
            return;
        }
        SystemEvent::Network {
            online,
            metered,
            id,
        } => {
            app.state::<AppState>().fetch_ahead.set_metered(metered);
            if let Some(offline) = app.try_state::<std::sync::Arc<crate::offline::Offline>>() {
                offline.poke();
            }
            let _ = app.emit(NETWORK_EVENT, NetworkDto { online, metered });
            super::power::on_network(
                app,
                NetState {
                    online,
                    local_addr: id,
                },
            );
            return;
        }
    };
    super::command(app, command);
}

/// The network as the window is told it.
#[derive(Clone, Serialize)]
pub struct NetworkDto {
    pub online: bool,
    pub metered: bool,
}

/// The player's state as the session needs it.
fn snapshot(s: &PlayerStateDto, phase: Phase) -> Snapshot {
    let entry = s.current.and_then(|id| s.queue.iter().find(|e| e.id == id));
    Snapshot {
        phase,
        position_ms: s.position_ms,
        song: entry.map(|e| Song {
            entry: e.id,
            title: e.track.title.clone(),
            artist: e.track.artist.clone(),
            duration_ms: e.track.duration_ms,
            cover: e.track.thumbnail.clone(),
        }),
        // "Previous" goes back to the start of the song when there is nothing before it.
        has_previous: entry.is_some(),
        has_next: !s.upcoming.is_empty() || s.autoplay,
    }
}

/// The picture for the session: an `https` cover the system loads itself, or the picture of a song on the phone,
/// read here (the system cannot open the window's own `pyxeecover` addresses).
fn artwork(cover: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(url) = cover else {
        return (None, None);
    };
    if url.starts_with("https://") {
        return (Some(url.to_owned()), None);
    }
    let data = pyxee_sources::local::cover_url_path(url)
        .and_then(|path| pyxee_sources::local::read_cover(&path))
        .map(|c| base64::engine::general_purpose::STANDARD.encode(c.bytes));
    (None, data)
}

/// After every state change the player publishes: tells the session what changed, if anything did.
pub fn on_state(_app: &AppHandle, s: &PlayerStateDto, phase: Phase) {
    let now = snapshot(s, phase);
    let change = {
        let Ok(mut sync) = SYNC.lock() else {
            return;
        };
        sync.get_or_insert_with(SessionSync::new)
            .observe(&now, now_ms())
    };
    let song = match change {
        Change::None => return,
        Change::Playback => None,
        Change::Song => now.song.as_ref().map(|song| {
            let (artwork_url, artwork_data) = artwork(song.cover.as_deref());
            SessionSong {
                title: song.title.clone(),
                artist: song.artist.clone(),
                duration_ms: song.duration_ms,
                artwork_url,
                artwork_data,
                has_previous: now.has_previous,
                has_next: now.has_next,
            }
        }),
    };
    submit(Job::Session(SessionUpdate {
        active: wants_session(&now),
        state: state_name(phase),
        position_ms: now.position_ms,
        song,
    }));
}

#[derive(Serialize)]
struct BarsArgs {
    dark: Option<bool>,
}

/// Light or dark icons on the status and navigation bars, for a dark or light page (`None`: the system's theme).
/// Never called on the main thread (the command that calls it is async).
pub fn set_bars(_app: &AppHandle, dark: Option<bool>) -> Result<(), String> {
    handle()?
        .run_mobile_plugin::<()>("setBars", BarsArgs { dark })
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct BackArgs {
    enabled: bool,
}

/// Whether the page takes the system's Back (it has a sheet, Now Playing or an earlier page to go back to); otherwise
/// the system takes it. Called from a worker thread.
pub fn set_back(enabled: bool) -> Result<(), String> {
    handle()?
        .run_mobile_plugin::<()>("setBack", BackArgs { enabled })
        .map_err(|e| e.to_string())
}

/// The kinds of vibration the page asks for (PyxeePlugin.haptic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Haptic {
    Tick,
    Confirm,
    Reject,
    Press,
}

#[derive(Serialize)]
struct HapticArgs {
    kind: Haptic,
}

/// A short vibration, felt only when the system's touch feedback is on. Called from a worker thread.
pub fn haptic(kind: Haptic) -> Result<(), String> {
    handle()?
        .run_mobile_plugin::<()>("haptic", HapticArgs { kind })
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct UrlArgs<'a> {
    url: &'a str,
}

/// Opens an `https` address in the browser. Called from worker threads (sign-ins), never the main thread.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https addresses are opened.".into());
    }
    handle()?
        .run_mobile_plugin::<()>("openUrl", UrlArgs { url })
        .map_err(|e| format!("could not open the browser: {e}"))
}

/// A document the system's picker returned: its `content://` address and the name the listener sees.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Document {
    pub uri: String,
    pub name: Option<String>,
}

#[derive(serde::Deserialize)]
struct Documents {
    documents: Vec<Document>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickArgs<'a> {
    mime_types: &'a [&'a str],
    multiple: bool,
    persist: bool,
}

/// The system's document picker for files of `mime_types`. `persist` keeps the right to read them after a restart
/// (songs added to the library, the backdrop video); a one-off read (a playlist to import) does not need it. Empty
/// when the picker was closed.
pub async fn pick_documents(
    mime_types: &[&str],
    multiple: bool,
    persist: bool,
) -> Result<Vec<Document>, String> {
    let picked: Documents = handle()?
        .run_mobile_plugin_async(
            "pickDocument",
            PickArgs {
                mime_types,
                multiple,
                persist,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked.documents)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateArgs<'a> {
    file_name: &'a str,
    mime_type: &'a str,
}

#[derive(serde::Deserialize)]
struct Created {
    uri: Option<String>,
    name: Option<String>,
}

/// The system's "save as" picker. `None` when it was closed.
pub async fn create_document(file_name: &str, mime_type: &str) -> Result<Option<Document>, String> {
    let created: Created = handle()?
        .run_mobile_plugin_async(
            "createDocument",
            CreateArgs {
                file_name,
                mime_type,
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    Ok(created.uri.map(|uri| Document {
        uri,
        name: created.name,
    }))
}

#[derive(Serialize)]
struct UriArgs<'a> {
    uri: &'a str,
}

/// Gives back the lasting right to read a picked document (a song taken out of the library, a backdrop replaced).
pub async fn release_document(uri: &str) {
    if let Ok(handle) = handle()
        && let Err(e) = handle
            .run_mobile_plugin_async::<()>("releaseDocument", UriArgs { uri })
            .await
    {
        log::debug!("android: a document's permission was not given back: {e}");
    }
}

/// Whether the app may read the songs on the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Granted,
    Denied,
    Prompt,
}

#[derive(serde::Deserialize)]
struct PermissionAnswer {
    state: Permission,
}

/// The permission to read the phone's music, as it is now. Never called on the main thread.
pub fn audio_permission() -> Permission {
    handle()
        .and_then(|h| {
            h.run_mobile_plugin::<PermissionAnswer>("audioPermission", ())
                .map_err(|e| e.to_string())
        })
        .map_or(Permission::Prompt, |a| a.state)
}

/// Asks the listener for the permission to read the phone's music (the system's own dialog).
pub async fn request_audio_permission() -> Result<Permission, String> {
    let answer: PermissionAnswer = handle()?
        .run_mobile_plugin_async("requestAudioPermission", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(answer.state)
}

/// A song of the phone's media store.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreSong {
    pub uri: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified: u64,
}

#[derive(serde::Deserialize)]
struct StoreSongs {
    songs: Vec<StoreSong>,
}

/// Every song in the phone's media store (with the permission granted). Never called on the main thread.
pub fn query_audio() -> Result<Vec<StoreSong>, String> {
    handle()?
        .run_mobile_plugin::<StoreSongs>("queryAudio", ())
        .map(|s| s.songs)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::Haptic;

    #[test]
    fn haptics_are_named_as_the_kotlin_side_reads_them() {
        for (kind, name) in [
            (Haptic::Tick, "tick"),
            (Haptic::Confirm, "confirm"),
            (Haptic::Reject, "reject"),
            (Haptic::Press, "press"),
        ] {
            assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<Haptic>(&format!("\"{name}\"")).unwrap(),
                kind
            );
        }
        assert!(serde_json::from_str::<Haptic>("\"buzz\"").is_err());
    }
}
