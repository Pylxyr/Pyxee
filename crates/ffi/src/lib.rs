//! The engine as a native library for the Android app (`libpyxee.so`).
//!
//! The whole surface is four operations, offered twice over the same core: as a C ABI (`pyxee_*`, for `dart:ffi`) and
//! as JNI methods of `dev.pyxee.engine.Native` (for Kotlin):
//!
//! - **start** the engine once per process, with the app's folders. Starting again is harmless and changes nothing: the
//!   playback service and the activity may both ask.
//! - **call** a named function with JSON arguments ([`calls`]); the answer is `{"ok": ..}` or `{"err": ..}`. Calls may
//!   block on the network or the disk: the app makes them off its main thread.
//! - **next event**: wait up to a timeout for the engine's next event ([`events`]). One reader thread in the app loops on
//!   this. The queue is bounded and keeps only the newest snapshot of each kind, so a UI that stops reading in the
//!   background costs nothing.
//! - **free** a string the library returned (C ABI only; JNI strings belong to Java).
//!
//! On Android, `Native.init(context)` runs before any of these: it hands Rust the JVM and the application context, which
//! the HTTPS certificate check, the audio output and the opening of `content://` songs need.
//!
//! JSON across the boundary is a measured choice (see the bake-off notes on the dev branch): the DTOs already have one
//! serde shape, shared with the desktop's TypeScript; the calls are coarse (a search, a dispatch), and a full player
//! state is a few kilobytes.

pub mod calls;
pub mod events;
#[cfg(target_os = "android")]
mod jni_api;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod once_each;

use events::{Events, QueueUi};
use serde::Deserialize;
use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// The engine once started, for the life of the process.
use calls::Engine;

static ENGINE: OnceLock<Engine> = OnceLock::new();

/// What the app tells the engine at start.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartConfig {
    /// Where the library, the session and the settings live (`Context.getFilesDir()`).
    pub data_dir: PathBuf,
    /// Where what can be thrown away lives (`Context.getCacheDir()`): kept songs, lyrics, measurements.
    pub cache_dir: PathBuf,
    /// The engine's log level (`info`, `debug`, ...): written to `files/logs/pyxee.log` and to logcat (tag `pyxee`).
    /// Absent, nothing is logged: release builds send none.
    #[serde(default)]
    pub log_level: Option<String>,
}

/// Starts the engine (once; later calls do nothing). `Err` only for a config that cannot be read.
pub fn start(config_json: &str) -> Result<(), String> {
    let config: StartConfig =
        serde_json::from_str(config_json).map_err(|e| format!("start: {e}"))?;
    ENGINE.get_or_init(|| {
        let events = Arc::new(Events::default());
        let ui = Arc::new(QueueUi(Arc::clone(&events)));
        // Android cannot run yt-dlp: the switch stays off and every request goes to YouTube directly.
        let switch = pyxee_sources::ytdlp::ToolSwitch::new(false);
        let source = pyxee_runtime::music_source(
            pyxee_sources::ytdlp::YtDlpSource::new("yt-dlp"),
            &switch,
            None,
        );
        let cache = Some(config.cache_dir.as_path());
        let state = pyxee_runtime::start(pyxee_runtime::Config {
            audio_dir: pyxee_shell::datadir::audio_cache_dir(None, cache),
            lyrics_dir: pyxee_shell::datadir::lyrics_cache_dir(None, cache),
            analysis_dir: pyxee_shell::datadir::analysis_dir(None, cache),
            data_dir: Some(config.data_dir),
            notes: Vec::new(),
            source,
            ytdlp: switch,
            ui,
            log_level: config.log_level,
        });
        Engine {
            state,
            events,
            device: std::sync::Mutex::new(Vec::new()),
        }
    });
    Ok(())
}

fn engine() -> Result<&'static Engine, String> {
    ENGINE
        .get()
        .ok_or_else(|| "the engine is not started".to_string())
}

/// Runs a call; the answer as the app reads it. Before [`start`], an error answer.
#[must_use]
pub fn call(method: &str, arguments: &str) -> String {
    match engine() {
        Ok(e) => calls::call_json(e, method, arguments),
        Err(message) => {
            serde_json::json!({ "err": { "kind": "unknown", "message": message } }).to_string()
        }
    }
}

/// The next event as JSON, waiting up to `timeout`; `None` when none came (or before [`start`]).
#[must_use]
pub fn next_event(timeout: Duration) -> Option<String> {
    let e = ENGINE.get()?;
    e.events.next(timeout).map(|q| q.json)
}

// ---------------------------------------------------------------- C ABI

fn to_c(text: String) -> *mut c_char {
    // A NUL inside would cut the string short; JSON escapes it, so this only guards against a bug.
    CString::new(text)
        .or_else(|e| {
            let mut bytes = e.into_vec();
            bytes.retain(|b| *b != 0);
            CString::new(bytes)
        })
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// `p` is null or a NUL-terminated string valid for the call.
unsafe fn from_c(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the caller promises a valid NUL-terminated string.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn guarded(f: impl FnOnce() -> String) -> String {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        serde_json::json!({ "err": { "kind": "unknown", "message": "the engine failed (a bug): see the log" } })
            .to_string()
    })
}

/// Starts the engine with a JSON [`StartConfig`]. Answers `{"ok":null}` or `{"err":..}`; free it with [`pyxee_free`].
///
/// # Safety
/// `config` is null or a NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pyxee_start(config: *const c_char) -> *mut c_char {
    // SAFETY: forwarded from the caller.
    let config = unsafe { from_c(config) };
    to_c(guarded(|| match start(&config) {
        Ok(()) => r#"{"ok":null}"#.to_string(),
        Err(message) => {
            serde_json::json!({ "err": { "kind": "arguments", "message": message } }).to_string()
        }
    }))
}

/// Runs the call `method` with JSON `arguments`. Free the answer with [`pyxee_free`]. May block: not on a UI thread.
///
/// # Safety
/// `method` and `arguments` are null or NUL-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pyxee_call(
    method: *const c_char,
    arguments: *const c_char,
) -> *mut c_char {
    // SAFETY: forwarded from the caller.
    let (method, arguments) = unsafe { (from_c(method), from_c(arguments)) };
    to_c(guarded(|| call(&method, &arguments)))
}

/// The next event as JSON, waiting up to `timeout_ms`; null when none came. Free it with [`pyxee_free`].
#[unsafe(no_mangle)]
pub extern "C" fn pyxee_next_event(timeout_ms: u32) -> *mut c_char {
    std::panic::catch_unwind(|| next_event(Duration::from_millis(u64::from(timeout_ms))))
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), to_c)
}

/// Frees a string this library returned.
///
/// # Safety
/// `s` is null or a pointer this library returned and that was not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pyxee_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: `s` came from `CString::into_raw` in `to_c`.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_before_start_is_a_clear_error() {
        if ENGINE.get().is_some() {
            return;
        }
        let v: serde_json::Value = serde_json::from_str(&call("state", "")).unwrap();
        assert_eq!(v["err"]["message"], "the engine is not started");
    }

    #[test]
    fn a_bad_config_is_refused_and_says_why() {
        assert!(start("{}").unwrap_err().contains("dataDir"));
    }

    #[test]
    fn strings_cross_the_c_boundary_and_back() {
        let p = to_c("{\"a\":\"é\"}".to_string());
        // SAFETY: `p` was just made by `to_c`.
        let back = unsafe { from_c(p) };
        // SAFETY: `p` was made by `to_c` and is freed once.
        unsafe { pyxee_free(p) };
        assert_eq!(back, "{\"a\":\"é\"}");
        // SAFETY: null is allowed.
        unsafe { pyxee_free(std::ptr::null_mut()) };
    }
}
