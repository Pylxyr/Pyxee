//! Public player transforms. Protocol from yt-dlp jsc/_builtin/ejs.py, Unlicense.
//! Never bind host functions, a module loader or a path supplied by a response.
use crate::SourceError;
use rquickjs::{Context, Runtime};
use serde_json::{Value, json};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(10);
const LIB: &str = include_str!("../ejs/lib.min.js");
const CORE: &str = include_str!("../ejs/core.min.js");
const GLUE: &str = r"
function require(name) {return (lib.lib ?? lib)[name]}
function structuredClone(value) {return JSON.parse(JSON.stringify(value))}
";
/// Jobs that may wait for the worker while it runs one.
const QUEUE: usize = 3;

struct Job {
    data: String,
    /// When the caller stops waiting: a job still in line then is dropped unrun.
    give_up: Instant,
    response: mpsc::SyncSender<Option<String>>,
}

/// Why a transform gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unsolved {
    /// The worker had no room, or the answer did not come in time: says nothing about the script.
    Busy,
    /// The script ran and gave no answer.
    Failed,
}

fn runtime() -> Option<Runtime> {
    let rt = Runtime::new().ok()?;
    rt.set_memory_limit(64 * 1024 * 1024);
    rt.set_max_stack_size(1024 * 1024);
    Some(rt)
}

fn run(rt: &Runtime, data: &str, deadline: Instant) -> Option<String> {
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(rt).ok()?;
    context.with(|ctx| {
        for source in [LIB, GLUE, CORE] {
            ctx.eval::<(), _>(source).ok()?;
        }
        ctx.globals().set("inputJson", data).ok()?;
        ctx.eval::<String, _>("JSON.stringify(jsc.default(JSON.parse(inputJson)))")
            .ok()
    })
}

/// Starts the worker thread: one job at a time, each given `limit` from when it starts (not from when it was queued,
/// so a job that waited in line still gets its whole time). If the runtime cannot start, the thread ends, and the next
/// job finds it gone and starts another (see [`submit`]).
fn start_worker(limit: Duration) -> mpsc::SyncSender<Job> {
    let (tx, rx) = mpsc::sync_channel::<Job>(QUEUE);
    let started = std::thread::Builder::new()
        .name("player-js".into())
        .stack_size(4 * 1024 * 1024)
        .spawn(move || {
            let Some(rt) = runtime() else {
                log::warn!("player script: the JavaScript runtime did not start; trying again with the next song");
                return;
            };
            for job in rx {
                let now = Instant::now();
                if now < job.give_up {
                    let result = run(&rt, &job.data, (now + limit).min(job.give_up));
                    rt.run_gc();
                    let _ = job.response.send(result);
                }
            }
        });
    if let Err(e) = started {
        log::warn!("player script: the worker thread did not start ({e})");
    }
    tx
}

/// Hands `job` to the worker in `slot`, starting one with `start` when there is none or the one there is gone.
fn submit(
    slot: &Mutex<Option<mpsc::SyncSender<Job>>>,
    start: impl Fn() -> mpsc::SyncSender<Job>,
    job: Job,
) -> Result<(), Unsolved> {
    let mut worker = slot.lock().unwrap_or_else(PoisonError::into_inner);
    let tx = worker.get_or_insert_with(&start);
    match tx.try_send(job) {
        Ok(()) => Ok(()),
        Err(mpsc::TrySendError::Full(_)) => {
            log::info!("player script: the worker is busy; this client is skipped, not rested");
            Err(Unsolved::Busy)
        }
        Err(mpsc::TrySendError::Disconnected(job)) => {
            log::info!("player script: the worker had stopped; starting it again");
            let tx = worker.insert(start());
            tx.try_send(job).map_err(|_| Unsolved::Busy)
        }
    }
}

fn solve_with(
    slot: &Mutex<Option<mpsc::SyncSender<Job>>>,
    start: impl Fn() -> mpsc::SyncSender<Job>,
    limit: Duration,
    input: &Value,
) -> Result<Value, Unsolved> {
    let (response, rx) = mpsc::sync_channel(1);
    // Room for the jobs ahead in line and this one.
    let give_up = Instant::now() + limit * u32::try_from(QUEUE + 1).unwrap_or(u32::MAX);
    submit(
        slot,
        start,
        Job {
            data: input.to_string(),
            give_up,
            response,
        },
    )?;
    let result = rx
        .recv_timeout(give_up.saturating_duration_since(Instant::now()))
        .map_err(|_| Unsolved::Busy)?
        .ok_or(Unsolved::Failed)?;
    serde_json::from_str(&result).map_err(|_| Unsolved::Failed)
}

fn solve(input: &Value) -> Result<Value, Unsolved> {
    static WORKER: Mutex<Option<mpsc::SyncSender<Job>>> = Mutex::new(None);
    solve_with(&WORKER, || start_worker(LIMIT), LIMIT, input)
}

fn cached_input(code: &str, requests: &Value) -> Value {
    json!({"type":"preprocessed","preprocessed_player":code,"requests":requests})
}
fn failed() -> SourceError {
    SourceError::Parse("Unsupported player script".into())
}
/// What a caller reports when the worker had no time for it.
const BUSY: &str = "The player script worker is busy";
fn unsolved(e: Unsolved) -> SourceError {
    match e {
        Unsolved::Busy => SourceError::Failed(BUSY.into()),
        Unsolved::Failed => failed(),
    }
}
/// Whether `e` says only that the worker was busy: the client that met it is not to blame and does not rest.
pub(crate) fn is_busy(e: &SourceError) -> bool {
    matches!(e, SourceError::Failed(m) if m == BUSY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_player_and_cached_transforms() {
        let prepared=solve(&json!({"type":"player","player":"(function(){var local=1;}).call(this);","output_preprocessed":true,"requests":[]})).unwrap();
        assert!(prepared["preprocessed_player"].is_string());
        let data = cached_input(
            r#"
            if(typeof fetch!=="undefined"||typeof process!=="undefined"||typeof require==="function" && require("fs"))throw Error();
            _result.sig=s=>s.split("").reverse().join(""); _result.n=s=>s+"a";
            "#,
            &json!([{"type":"sig","challenges":["abc"]},{"type":"n","challenges":["xy"]}]),
        );
        let out = solve(&data).unwrap();
        assert_eq!(out["responses"][0]["data"]["abc"], "cba");
        assert_eq!(out["responses"][1]["data"]["xy"], "xya");
    }

    fn quick_job() -> Value {
        cached_input(
            "_result.n=s=>s+'a';",
            &json!([{"type":"n","challenges":["xy"]}]),
        )
    }

    #[test]
    fn a_full_queue_is_reported_as_busy_and_the_client_is_not_blamed() {
        // No room and nobody taking the job: the worker is busy.
        let (tx, _rx) = mpsc::sync_channel::<Job>(0);
        let slot = Mutex::new(Some(tx));
        let e = solve_with(
            &slot,
            || -> mpsc::SyncSender<Job> { unreachable!("the worker is there") },
            Duration::from_millis(50),
            &quick_job(),
        )
        .unwrap_err();
        assert_eq!(e, Unsolved::Busy);
        assert!(crate::player_js::is_busy(&unsolved(e)));
        assert!(
            !is_busy(&unsolved(Unsolved::Failed)),
            "a script that fails is the client's"
        );
    }

    #[test]
    fn a_worker_that_stopped_is_started_again_for_the_next_job() {
        let dead = {
            let (tx, rx) = mpsc::sync_channel::<Job>(QUEUE);
            drop(rx);
            tx
        };
        let slot = Mutex::new(Some(dead));
        let starts = std::sync::atomic::AtomicUsize::new(0);
        let out = solve_with(
            &slot,
            || {
                starts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                start_worker(LIMIT)
            },
            LIMIT,
            &quick_job(),
        )
        .unwrap();
        assert_eq!(out["responses"][0]["data"]["xy"], "xya");
        assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_job_that_waited_in_line_still_gets_its_whole_time() {
        let limit = Duration::from_secs(2);
        let slot = Mutex::new(None);
        std::thread::scope(|s| {
            let slow = s.spawn(|| {
                solve_with(
                    &slot,
                    || start_worker(limit),
                    limit,
                    &cached_input("for(;;){}", &json!([])),
                )
            });
            // Long enough for the slow job to be taken first; the quick one then waits almost its whole limit.
            std::thread::sleep(Duration::from_millis(20));
            let quick = solve_with(&slot, || start_worker(limit), limit, &quick_job());
            assert_eq!(slow.join().unwrap(), Err(Unsolved::Failed));
            assert_eq!(quick.unwrap()["responses"][0]["data"]["xy"], "xya");
        });
    }

    #[test]
    fn interrupt_and_memory_limits_survive_failure() {
        let rt = runtime().unwrap();
        for (code, limit) in [
            ("for(;;){}", Duration::from_millis(150)),
            ("new ArrayBuffer(80 * 1024 * 1024)", LIMIT),
        ] {
            let input = cached_input(code, &json!([])).to_string();
            assert!(run(&rt, &input, Instant::now() + limit).is_none());
        }
        assert!(
            run(
                &rt,
                &cached_input("", &json!([])).to_string(),
                Instant::now() + LIMIT
            )
            .is_some()
        );
    }
}

use form_urlencoded::{Serializer, parse};
use std::path::Path;

fn player_id(path: &str) -> Option<&str> {
    let path = path.strip_prefix("https://www.youtube.com").unwrap_or(path);
    let (id, rest) = path.strip_prefix("/s/player/")?.split_once('/')?;
    (id.len() == 8
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && rest.ends_with("/base.js")
        && !rest.contains("..")
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b)))
    .then_some(id)
}

fn get(url: &str) -> Result<String, SourceError> {
    let mut reply = crate::net::agent()
        .get(url)
        .config()
        .max_redirects(0)
        .timeout_global(Some(LIMIT))
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|_| SourceError::Offline)?;
    match reply.status().as_u16() {
        200 => reply
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()
            .map_err(|_| failed()),
        429 => Err(SourceError::RateLimited),
        _ => Err(failed()),
    }
}

fn player_path(answer: &Value) -> Result<String, SourceError> {
    if let Some(path) = answer.pointer("/assets/js").and_then(Value::as_str) {
        return player_id(path)
            .map(|_| {
                path.strip_prefix("https://www.youtube.com")
                    .unwrap_or(path)
                    .to_owned()
            })
            .ok_or_else(failed);
    }
    let api = get("https://www.youtube.com/iframe_api")?.replace("\\/", "/");
    let id = api
        .split_once("/s/player/")
        .and_then(|(_, s)| s.split('/').next())
        .ok_or_else(failed)?;
    Ok(format!("/s/player/{id}/player_ias.vflset/en_US/base.js"))
}

fn transform(path: &str, dir: Option<&Path>, requests: &Value) -> Result<Value, SourceError> {
    let id = player_id(path).ok_or_else(failed)?;
    let file = dir.map(|d| d.join(format!("ejs-090-{id}.js")));
    if let Some(f) = &file
        && let Ok(m) = f.symlink_metadata()
        && m.is_file()
        && m.len() <= 6 * 1024 * 1024
        && m.modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_hours(24 * 5))
        && let Ok(code) = std::fs::read_to_string(f)
    {
        match solve(&cached_input(&code, requests)) {
            Ok(result) => return Ok(result),
            // The script kept here is fine; there was no time to run it. A fresh copy would wait just the same.
            Err(Unsolved::Busy) => return Err(unsolved(Unsolved::Busy)),
            Err(Unsolved::Failed) => {}
        }
    }
    let player = get(&format!("https://www.youtube.com{path}"))?;
    let result = solve(
        &json!({"type":"player","player":player,"output_preprocessed":true,"requests":requests}),
    )
    .map_err(unsolved)?;
    if let (Some(f), Some(code)) = (file, result["preprocessed_player"].as_str())
        && code.len() <= 6 * 1024 * 1024
        && result["responses"]
            .as_array()
            .is_some_and(|a| a.iter().all(|r| r["type"] == "result"))
    {
        let temp = f.with_extension("tmp");
        if let Ok(mut out) = std::fs::File::create_new(&temp) {
            use std::io::Write;
            let written = out.write_all(code.as_bytes()).is_ok();
            drop(out);
            if written {
                let _ = std::fs::rename(&temp, &f);
            }
            let _ = std::fs::remove_file(temp);
        }
    }
    Ok(result)
}

fn param(query: &str, name: &str) -> Option<String> {
    parse(query.as_bytes())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}
pub(crate) fn replace(url: &str, key: &str, value: &str) -> String {
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let mut parts = query
        .split('&')
        .filter(|p| !p.is_empty() && p.split('=').next() != Some(key))
        .collect::<Vec<_>>();
    let pair = Serializer::new(String::new())
        .append_pair(key, value)
        .finish();
    parts.push(&pair);
    format!("{base}?{}", parts.join("&"))
}

fn repair(
    format: &Value,
    mut solve: impl FnMut(&Value) -> Result<Value, SourceError>,
) -> Result<String, SourceError> {
    let cipher = format["signatureCipher"]
        .as_str()
        .or_else(|| format["cipher"].as_str())
        .unwrap_or_default();
    let mut url = param(cipher, "url")
        .or_else(|| format["url"].as_str().map(str::to_owned))
        .ok_or_else(failed)?;
    if !crate::innertube::is_media_url(&url) || url.contains(['#', '\\', '@']) {
        return Err(failed());
    }
    let sig = param(cipher, "s");
    let sp = param(cipher, "sp").unwrap_or_else(|| "signature".into());
    if !matches!(sp.as_str(), "sig" | "lsig" | "signature") {
        return Err(failed());
    }
    let n = url.split_once('?').and_then(|(_, q)| param(q, "n"));
    let mut requests = vec![];
    let mut changes = vec![];
    for (kind, key, val) in [("sig", sp.as_str(), sig), ("n", "n", n)] {
        if let Some(input) = val {
            requests.push(json!({"type":kind,"challenges":[input]}));
            changes.push((key, input));
        }
    }
    if !requests.is_empty() {
        let out = solve(&Value::Array(requests))?;
        for (i, (key, input)) in changes.iter().enumerate() {
            let data = out["responses"][i]["data"][input]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() < 4096)
                .ok_or_else(failed)?;
            url = replace(&url, key, data);
        }
    }
    Ok(url)
}

pub(crate) fn prepare(body: &str, id: &str, dir: Option<&Path>) -> Result<String, SourceError> {
    let mut v: Value = serde_json::from_str(body).map_err(|_| failed())?;
    if v["playabilityStatus"]["status"] != "OK" || v["videoDetails"]["videoId"] != id {
        return Ok(body.into());
    }
    let formats = v
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or_else(failed)?;
    let mut audio = formats
        .iter()
        .filter(|f| {
            f["mimeType"]
                .as_str()
                .is_some_and(|m| m.starts_with("audio/"))
                && f.get("drmFamilies").is_none()
                && f.get("licenseInfos").is_none()
        })
        .cloned()
        .collect::<Vec<_>>();
    for f in &mut audio {
        if let Some(c) = f["signatureCipher"]
            .as_str()
            .or_else(|| f["cipher"].as_str())
            && let Some(url) = param(c, "url")
        {
            f["url"] = json!(url);
        }
    }
    let ms = v["videoDetails"]["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|n| n.checked_mul(1000));
    let best = crate::innertube::best_url(&audio, ms).ok_or_else(failed)?;
    let mut f = audio
        .iter()
        .find(|f| f["url"] == best)
        .ok_or_else(failed)?
        .clone();
    let url = repair(&f, |requests| transform(&player_path(&v)?, dir, requests))?;
    f["url"] = json!(url);
    v["streamingData"]["adaptiveFormats"] = json!([f]);
    Ok(v.to_string())
}

#[cfg(test)]
mod protocol {
    use super::*;
    #[test]
    fn strictly_scoped_player_and_query() {
        for bad in [
            "https://evil/s/player/abababab/x/base.js",
            "/s/player/aa/../base.js",
            "/s/player/abababab/../base.js",
            "/s/player/12345678/x/base.js?x",
        ] {
            assert!(player_id(bad).is_none());
        }
        assert_eq!(player_id("/s/player/abcdef01/x/base.js"), Some("abcdef01"));
        let f = json!({"signatureCipher":"url=https%3A%2F%2Fa.googlevideo.com%2Fv%3Fn%3Dk%26a%3D1&s=abc&sp=sig"});
        let result = repair(&f, |req| {
            solve(&cached_input(
                "_result.sig=s=>'x'+s; _result.n=s=>'y'+s;",
                req,
            ))
            .map_err(unsolved)
        })
        .unwrap();
        assert_eq!(result, "https://a.googlevideo.com/v?a=1&sig=xabc&n=yk");
        assert!(repair(&f, |_| Err(failed())).is_err());
    }
    #[test]
    #[ignore = "explicit public playback probe only"]
    fn live_player() {
        if let Ok(id) = std::env::var("PYXEE_LIVE_PUBLIC_ID") {
            let c = crate::innertube::CLIENTS
                .iter()
                .find(|c| c.key == "TVHTML5")
                .unwrap();
            let body = crate::innertube::post_as(c, crate::innertube::ENDPOINT, &id).unwrap();
            let answer = prepare(&body, &id, None).unwrap();
            crate::innertube::parse_player_as(c, &answer, &id).unwrap();
        }
    }
}
