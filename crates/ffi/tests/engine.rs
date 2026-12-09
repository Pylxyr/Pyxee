//! The library end to end, as the app drives it: start through the C ABI, calls and events as JSON. The engine runs
//! against the simulator (`PYXEE_SIM`, a developer build), so no audio device or network is needed.

use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

fn take(p: *mut std::ffi::c_char) -> Option<Value> {
    if p.is_null() {
        return None;
    }
    // SAFETY: a string this library returned, read once and freed once.
    let text = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    // SAFETY: as above.
    unsafe { pyxee::pyxee_free(p) };
    Some(serde_json::from_str(&text).expect("the library answers JSON"))
}

fn call(method: &str, arguments: &Value) -> Value {
    let m = CString::new(method).unwrap();
    let a = CString::new(arguments.to_string()).unwrap();
    // SAFETY: two valid NUL-terminated strings.
    take(unsafe { pyxee::pyxee_call(m.as_ptr(), a.as_ptr()) }).unwrap()
}

/// Events until `wanted` matches one, or `None` after `within`.
fn wait_for(within: Duration, wanted: impl Fn(&Value) -> bool) -> Option<Value> {
    let end = Instant::now() + within;
    while Instant::now() < end {
        if let Some(e) = take(pyxee::pyxee_next_event(100))
            && wanted(&e)
        {
            return Some(e);
        }
    }
    None
}

#[test]
fn the_app_starts_the_engine_plays_saves_and_hears_back() {
    // SAFETY: set before the engine (and any other thread of this test binary) starts; this file has one test.
    unsafe { std::env::set_var("PYXEE_SIM", "1") };
    let dir = std::env::temp_dir().join(format!("pyxee-ffi-test-{}", std::process::id()));
    let config = CString::new(
        json!({ "dataDir": dir.join("files"), "cacheDir": dir.join("cache") }).to_string(),
    )
    .unwrap();
    // SAFETY: a valid NUL-terminated string.
    let started = take(unsafe { pyxee::pyxee_start(config.as_ptr()) }).unwrap();
    assert_eq!(started, json!({ "ok": null }));
    // Starting again (the service and the activity both may) is harmless.
    // SAFETY: as above.
    assert_eq!(
        take(unsafe { pyxee::pyxee_start(config.as_ptr()) }).unwrap(),
        started
    );

    let state = call("state", &Value::Null);
    assert!(
        state["ok"]["queue"].as_array().unwrap().is_empty(),
        "{state}"
    );

    let tracks: Vec<Value> = pyxee_runtime::sim::catalog()
        .iter()
        .take(3)
        .map(|t| serde_json::to_value(pyxee_runtime::dto::TrackDto::from(t)).unwrap())
        .collect();
    let played = call(
        "dispatch",
        &json!({ "command": { "type": "playTracks", "tracks": tracks, "start": 1 } }),
    );
    assert_eq!(played, json!({ "ok": null }));
    let queued = wait_for(Duration::from_secs(5), |e| {
        e["event"] == "player-state" && e["data"]["queue"].as_array().is_some_and(|q| q.len() == 3)
    });
    assert!(queued.is_some(), "the new queue reached the event stream");
    assert!(
        wait_for(Duration::from_secs(5), |e| e["event"] == "player-position").is_some(),
        "the position moves while it plays"
    );

    let liked = call("setLiked", &json!({ "track": tracks[0], "liked": true }));
    assert_eq!(liked, json!({ "ok": null }));
    assert_eq!(
        call("liked", &Value::Null)["ok"].as_array().unwrap().len(),
        1
    );
    assert!(
        wait_for(Duration::from_secs(5), |e| e["event"] == "library-changed").is_some(),
        "saving a song tells the app the library changed"
    );
    let id = call(
        "playlistCreate",
        &json!({ "name": "Road", "tracks": tracks }),
    )["ok"]
        .clone();
    let playlist = call("playlist", &json!({ "id": id }));
    assert_eq!(
        playlist["ok"]["entries"].as_array().map(Vec::len),
        Some(3),
        "{playlist}"
    );

    let unknown = call("nope", &Value::Null);
    assert_eq!(unknown["err"]["kind"], "unknown");
    let bad = call("setVolume", &json!({ "percent": "loud" }));
    assert_eq!(bad["err"]["kind"], "arguments");
    assert!(
        bad["err"]["message"]
            .as_str()
            .unwrap()
            .starts_with("setVolume:")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
