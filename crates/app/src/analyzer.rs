//! Measures songs (loudness, cue points: see `pyxee_audio::analysis`) on one thread of its own and remembers the
//! results, on disk too, so a song is measured once.
//!
//! A result belongs to one *source*, not just to a song: the `YouTube` stream of a video (`WebM` and M4A are cut a few
//! milliseconds apart) and a file on this PC (its path, size and modified time) each have an identity of their own, so
//! the times found in one are never applied to another. A stream's identity starts with the song's
//! `pyxee_sources::key::cache_id` (its source, its id and a hash of the exact id: the folder's file system ignores case,
//! video ids do not); results kept under the older `yt-<id>-<container>` names are renamed when the thread starts.

use pyxee_audio::analysis::{self, TrackAnalysis};
use pyxee_audio::decode::{ChunkSource, LibavSource};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

/// Songs waiting to be measured. The newest goes first (it is the one about to be heard); beyond this the oldest is
/// forgotten, and is measured if it comes up again.
const MAX_WAITING: usize = 6;
/// Results kept on disk. When there are more at start-up, the oldest quarter goes.
const MAX_KEPT: usize = 4000;

/// What a song is measured from.
pub enum Input {
    File(PathBuf),
    /// A stream that was downloaded completely, as the pieces it arrived in.
    Chunks(Vec<Arc<Vec<u8>>>),
}

type Done = Box<dyn FnOnce(Arc<TrackAnalysis>) + Send>;

struct Job {
    identity: String,
    input: Input,
    done: Done,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    memory: Mutex<HashMap<String, Arc<TrackAnalysis>>>,
    dir: Option<PathBuf>,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Analyzer {
    shared: Arc<Shared>,
}

/// A container name as it goes into an identity: short, and nothing but letters and digits.
fn plain_ext(ext: &str) -> bool {
    !ext.is_empty() && ext.len() <= 8 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The identity of the stream of the `YouTube` video `key` (`yt:<id>`) in the container `ext`.
fn stream_identity(key: &str, ext: &str) -> Option<String> {
    let scoped = pyxee_sources::key::cache_id(key)?;
    plain_ext(ext).then(|| format!("{scoped}-{}", ext.to_ascii_lowercase()))
}

/// Renames results kept under the names used before 0.9 (`yt-<id>-<container>.json`) to their identities now.
fn rename_old_results(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let Some((scope, ext)) = name.rsplit_once('-') else {
            continue;
        };
        // Already a scoped name, or not one of ours.
        if pyxee_sources::key::key_of_cache_id(scope).is_some() || !plain_ext(ext) {
            continue;
        }
        let Some(id) = scope.strip_prefix("yt-") else {
            continue;
        };
        if let Some(now) = stream_identity(&pyxee_sources::key::youtube(id), ext) {
            let _ = std::fs::rename(&path, kept_path(dir, &now));
        }
    }
}

/// The identity of the file at `path` as it is now.
fn file_identity(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let hex = digest[..16].iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    });
    Some(format!("file-{hex}-{}-{modified}", meta.len()))
}

/// The identity of what `url` (a stream address or a path) holds for the song `key`.
pub fn identity(key: &str, url: &str, ext: &str) -> Option<String> {
    if key.starts_with("yt:") {
        stream_identity(key, ext)
    } else if url.starts_with("http") {
        None
    } else {
        file_identity(Path::new(url))
    }
}

impl Analyzer {
    /// Results are kept in `dir` (`None`: only for as long as the program runs).
    pub fn new(dir: Option<PathBuf>) -> Arc<Self> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            memory: Mutex::new(HashMap::new()),
            dir,
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("pyxee-analyzer".into())
            .spawn(move || run(&worker));
        if let Err(e) = spawned {
            log::warn!("songs cannot be measured (no thread: {e})");
        }
        Arc::new(Self { shared })
    }

    /// What is already known about the source `identity`.
    pub fn get(&self, identity: &str) -> Option<Arc<TrackAnalysis>> {
        if let Some(a) = lock(&self.shared.memory).get(identity) {
            return Some(Arc::clone(a));
        }
        let path = kept_path(self.shared.dir.as_deref()?, identity);
        let a: TrackAnalysis = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        if a.version != analysis::VERSION {
            return None;
        }
        let a = Arc::new(a);
        lock(&self.shared.memory).insert(identity.to_string(), Arc::clone(&a));
        Some(a)
    }

    /// Measures `input` when its turn comes and hands the result to `done`. A failure is logged and `done` is dropped.
    pub fn submit(
        &self,
        identity: String,
        input: Input,
        done: impl FnOnce(Arc<TrackAnalysis>) + Send + 'static,
    ) {
        if let Some(a) = self.get(&identity) {
            done(a);
            return;
        }
        let mut q = lock(&self.shared.queue);
        q.jobs.retain(|j| j.identity != identity);
        q.jobs.push_back(Job {
            identity,
            input,
            done: Box::new(done),
        });
        while q.jobs.len() > MAX_WAITING {
            q.jobs.pop_front();
        }
        drop(q);
        self.shared.wake.notify_one();
    }
}

impl Drop for Analyzer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        lock(&self.shared.queue).closed = true;
        self.shared.wake.notify_all();
    }
}

fn kept_path(dir: &Path, identity: &str) -> PathBuf {
    dir.join(format!("{identity}.json"))
}

/// Removes the oldest results when there are more than `MAX_KEPT`.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= MAX_KEPT {
        return;
    }
    files.sort();
    let extra = files.len() - MAX_KEPT * 3 / 4;
    for (_, path) in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

fn measure(
    input: Input,
    stop: &AtomicBool,
) -> Result<Option<TrackAnalysis>, pyxee_audio::AudioError> {
    let mut source = match input {
        Input::File(path) => LibavSource::open_path(&path)?,
        Input::Chunks(chunks) => LibavSource::open(Box::new(ChunkSource::new(&chunks)))?,
    };
    analysis::analyze(&mut source, &|| !stop.load(Ordering::Relaxed))
}

fn run(shared: &Shared) {
    if let Some(dir) = &shared.dir {
        rename_old_results(dir);
        prune(dir);
    }
    loop {
        let job = {
            let mut q = lock(&shared.queue);
            loop {
                if q.closed {
                    return;
                }
                if let Some(j) = q.jobs.pop_back() {
                    break j;
                }
                q = shared.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Job {
            identity,
            input,
            done,
        } = job;
        // A damaged file must not end the thread that measures every other song.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            measure(input, &shared.stop)
        }));
        match result {
            Ok(Ok(Some(a))) => {
                if let Some(dir) = &shared.dir {
                    let kept = serde_json::to_vec(&a)
                        .map_err(std::io::Error::other)
                        .and_then(|bytes| {
                            std::fs::create_dir_all(dir)?;
                            pyxee_shell::atomic::write(&kept_path(dir, &identity), &bytes)
                        });
                    if let Err(e) = kept {
                        log::warn!("could not keep what was measured: {e}");
                    }
                }
                let a = Arc::new(a);
                lock(&shared.memory).insert(identity, Arc::clone(&a));
                done(a);
            }
            Ok(Ok(None)) => {}
            Ok(Err(e)) => log::debug!("{identity}: could not be measured: {e}"),
            Err(_) => log::warn!("{identity}: measuring it panicked"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../audio/tests/fixtures")
            .join(name)
    }

    fn some_fixture() -> PathBuf {
        std::fs::read_dir(fixture(""))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x == "flac" || x == "wav"))
            .expect("the audio tests have a flac or wav fixture")
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pyxee-analyzer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn identities_are_scoped_to_the_source() {
        let webm = identity("yt:abcdefghijk", "https://x", "webm").unwrap();
        let m4a = identity("yt:abcdefghijk", "https://x", "m4a").unwrap();
        assert_ne!(webm, m4a);
        assert_eq!(identity("yt:../../etc", "https://x", "webm"), None);
        let file = some_fixture();
        let a = identity("file:x", file.to_str().unwrap(), "flac").unwrap();
        assert!(a.starts_with("file-"), "{a}");
        assert_eq!(identity("file:x", "/nowhere/at/all.flac", "flac"), None);
    }

    #[test]
    fn a_streams_identity_names_its_source_and_its_exact_id() {
        let upper = identity("yt:abcdefghijK", "https://x", "webm").unwrap();
        let lower = identity("yt:abcdefghijk", "https://x", "WEBM").unwrap();
        assert!(
            upper.starts_with("yt-abcdefghijK-") && upper.ends_with("-webm"),
            "{upper}"
        );
        assert!(
            lower.ends_with("-webm"),
            "the container in lower case: {lower}"
        );
        assert_ne!(
            upper.to_ascii_lowercase(),
            lower.to_ascii_lowercase(),
            "apart on a file system that ignores case"
        );
        assert_eq!(identity("yt:abcdefghijk", "https://x", "we/bm"), None);
    }

    #[test]
    fn results_kept_under_the_old_names_are_renamed_and_found() {
        let dir = temp("rename");
        std::fs::create_dir_all(&dir).unwrap();
        let file = some_fixture();
        let measured = {
            let analyzer = Analyzer::new(None);
            let (tx, rx) = channel();
            analyzer.submit("x".into(), Input::File(file), move |a| tx.send(a).unwrap());
            rx.recv_timeout(Duration::from_secs(30)).unwrap()
        };
        let old = dir.join("yt-ab-cdefghij-webm.json");
        std::fs::write(&old, serde_json::to_vec(&*measured).unwrap()).unwrap();
        std::fs::write(dir.join("file-00ff-12-34.json"), b"{}").unwrap();
        let analyzer = Analyzer::new(Some(dir.clone()));
        let id = identity("yt:ab-cdefghij", "https://x", "webm").unwrap();
        let start = std::time::Instant::now();
        while analyzer.get(&id).is_none() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(analyzer.get(&id).as_deref(), Some(&*measured));
        assert!(!old.exists());
        assert!(
            dir.join("file-00ff-12-34.json").exists(),
            "a file's result keeps its name"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_is_measured_once_and_the_result_survives_a_restart() {
        let dir = temp("keep");
        let file = some_fixture();
        let id = file_identity(&file).unwrap();
        let first = {
            let analyzer = Analyzer::new(Some(dir.clone()));
            assert!(analyzer.get(&id).is_none());
            let (tx, rx) = channel();
            analyzer.submit(id.clone(), Input::File(file.clone()), move |a| {
                tx.send(a).unwrap();
            });
            rx.recv_timeout(Duration::from_secs(30)).unwrap()
        };
        assert!(first.duration_ms > 0);
        // A new analyzer finds it on disk, without the input being read again.
        let again = Analyzer::new(Some(dir.clone()));
        assert_eq!(again.get(&id).as_deref(), Some(&*first));
        let (tx, rx) = channel();
        again.submit(id, Input::File(PathBuf::from("/gone")), move |a| {
            tx.send(a).unwrap();
        });
        assert_eq!(*rx.recv_timeout(Duration::from_secs(5)).unwrap(), *first);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_is_not_audio_gives_no_result_and_the_next_one_still_works() {
        let analyzer = Analyzer::new(None);
        let bad = temp("bad");
        std::fs::create_dir_all(&bad).unwrap();
        let junk = bad.join("junk.mp3");
        std::fs::write(&junk, [0u8; 64]).unwrap();
        let (tx, rx) = channel();
        let tx2 = tx.clone();
        analyzer.submit("junk".into(), Input::File(junk), move |_| {
            tx.send("junk").unwrap();
        });
        // Newest first: give the first job a moment to be taken.
        std::thread::sleep(Duration::from_millis(100));
        analyzer.submit("good".into(), Input::File(some_fixture()), move |_| {
            tx2.send("good").unwrap();
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), "good");
        let _ = std::fs::remove_dir_all(bad);
    }
}
