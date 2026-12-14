//! The library end to end, as the app drives it: start through the C ABI, calls and events as JSON. The engine runs
//! against the simulator (`PYXEE_SIM`, a developer build), so no audio device or network is needed.
//!
//! What it saw (every event, and the answer to each kind of call) is compared with the Android app's contract fixture
//! (`SAMPLES`): the Kotlin tests read each sample with the generated classes, strictly, so a shape the two sides
//! disagree on fails a test on one side or the other.

use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

/// The fixture the Android engine module's tests read.
const SAMPLES: &str = "../../android/engine/src/test/resources/engine-samples.json";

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

/// Events until `wanted` matches one, or `None` after `within`. Every event read is kept in `seen`.
fn wait_for(
    seen: &mut Vec<Value>,
    within: Duration,
    wanted: impl Fn(&Value) -> bool,
) -> Option<Value> {
    let end = Instant::now() + within;
    while Instant::now() < end {
        if let Some(e) = take(pyxee::pyxee_next_event(100)) {
            seen.push(e.clone());
            if wanted(&e) {
                return Some(e);
            }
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

    let mut seen = Vec::new();
    let mut answers = serde_json::Map::new();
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
    let queued = wait_for(&mut seen, Duration::from_secs(5), |e| {
        e["event"] == "player-state" && e["data"]["queue"].as_array().is_some_and(|q| q.len() == 3)
    });
    assert!(queued.is_some(), "the new queue reached the event stream");
    assert!(
        seen.iter().all(|e| e["event"] != "player-position"),
        "no positions before the app asks for them"
    );
    let listening = call("positionEvents", &json!({ "on": true }));
    assert_eq!(listening, json!({ "ok": null }));
    answers.insert("positionEvents".into(), listening);
    assert!(
        wait_for(&mut seen, Duration::from_secs(5), |e| e["event"]
            == "player-position")
        .is_some(),
        "the position moves while it plays, once asked for"
    );
    assert_eq!(
        call("positionEvents", &json!({ "on": false })),
        json!({ "ok": null })
    );

    let liked = call("setLiked", &json!({ "track": tracks[0], "liked": true }));
    assert_eq!(liked, json!({ "ok": null }));
    assert_eq!(
        call("liked", &Value::Null)["ok"].as_array().unwrap().len(),
        1
    );
    assert!(
        wait_for(&mut seen, Duration::from_secs(5), |e| e["event"]
            == "library-changed")
        .is_some(),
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

    answers.insert("state".into(), call("state", &Value::Null));
    answers.insert("library".into(), call("library", &Value::Null));
    answers.insert("home".into(), call("home", &Value::Null));
    answers.insert("liked".into(), call("liked", &Value::Null));
    answers.insert("playlist".into(), playlist);
    answers.insert("searchFilters".into(), call("searchFilters", &Value::Null));
    answers.insert("audioCache".into(), call("audioCache", &Value::Null));
    answers.insert("error".into(), unknown);
    // One of each kind of event is enough: positions and states come many times.
    let mut kinds = std::collections::BTreeMap::new();
    for e in seen {
        kinds
            .entry(e["event"].as_str().unwrap_or_default().to_string())
            .or_insert(e);
    }
    let samples = json!({ "events": kinds.into_values().collect::<Vec<_>>(), "answers": answers });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SAMPLES);
    let mut samples = samples;
    normalize_times(&mut samples);
    if std::env::var("PYXEE_UPDATE_SAMPLES").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&samples).unwrap() + "\n",
        )
        .unwrap();
    } else {
        let mut expected = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        normalize_times(&mut expected);
        assert_eq!(
            samples, expected,
            "check contract changes before setting PYXEE_UPDATE_SAMPLES=1"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

// The simulated playlist is created at wall-clock time. Keep the wire type under test.
fn normalize_times(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, v) in fields {
                if matches!(key.as_str(), "addedAt" | "createdAt" | "updatedAt") {
                    assert!(v.is_i64());
                    *v = json!(1_700_000_000_000_i64);
                } else {
                    normalize_times(v);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize_times),
        _ => {}
    }
}
