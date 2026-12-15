//! Lists kept offline: the listener asks for Liked songs or a playlist to stay on this device, and its songs are
//! downloaded in the background, one at a time, into the offline cache (see `crate::audio_cache`). There they are
//! protected: the songs that merely played make way first, and "Remove kept songs" leaves them.
//!
//! Only `YouTube` songs are downloaded: a file on this device needs nothing. Nothing is downloaded while the offline
//! cache is off, on a metered connection unless the listener allowed downloading ahead there (see
//! `pyxee_shell::fetch_ahead`), or past the cache's limit. A song that cannot be downloaded is tried again later. A
//! playlist that is deleted stops being kept. The lists are remembered in `offline-lists.json` in the data folder.

use crate::audio_cache::AudioCache;
use crate::dto::{OfflineDto, OfflineListDto, OfflineStateDto};
use crate::state::AppState;
use pyxee_audio::http::{CompletionHook, HttpRangeSource};
use pyxee_sources::MusicSource;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A song that could not be downloaded is tried again after this long.
const RETRY_FAILED: Duration = Duration::from_mins(30);
/// A song too big for the room left is tried again after this long, or as soon as the limit changes.
const RETRY_NO_ROOM: Duration = Duration::from_hours(6);
/// With nothing to do, the keeper looks again this often anyway (it is woken by every change that matters).
const IDLE: Duration = Duration::from_hours(1);
/// Nothing tells the keeper the connection stopped being metered, so it looks this often while it waits for that.
const RECHECK_NETWORK: Duration = Duration::from_secs(15);
/// The library could not be read.
const RECHECK_ERROR: Duration = Duration::from_secs(60);
/// Between two songs: a listener's pace, not a crawler's.
const BETWEEN_SONGS: Duration = Duration::from_secs(12);
/// How long the keeper waits after `YouTube` said to slow down (or the hourly budget for background work was used)
/// before it asks for the next song. The songs stay as they were: nothing is marked as failed.
const RATE_LIMIT_PAUSE: Duration = Duration::from_mins(10);
/// Less room than this is no room: no song fits, so none is looked up.
const MIN_ROOM: u64 = 1024 * 1024;
/// The range reader reports a whole download only for files up to this size (`pyxee_audio::http`'s `FULL_LIMIT`):
/// about an hour of audio. A longer one cannot be kept.
const WHOLE_LIMIT: u64 = 64 * 1024 * 1024;
/// After the last byte is read, how long the cache may take to write the song.
const WRITE_WAIT: Duration = Duration::from_secs(30);

/// A list that can be kept offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum List {
    Liked,
    Playlist(i64),
}

impl List {
    /// `liked` or `playlist:<id>`, as the window names them.
    pub fn parse(s: &str) -> Option<Self> {
        if s == "liked" {
            return Some(Self::Liked);
        }
        let id = s.strip_prefix("playlist:")?.parse::<i64>().ok()?;
        (id > 0).then_some(Self::Playlist(id))
    }
}

impl std::fmt::Display for List {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Liked => write!(f, "liked"),
            Self::Playlist(id) => write!(f, "playlist:{id}"),
        }
    }
}

/// A song of a kept list: its key, and its title for the progress shown.
#[derive(Debug, Clone)]
pub struct Song {
    pub key: String,
    pub title: String,
}

/// How downloading one song went.
#[derive(Debug, PartialEq, Eq)]
pub enum Fetch {
    Kept,
    /// It does not fit in the room left (or is too long to keep at all).
    TooBig,
    /// Stopped halfway: the list stopped being kept, the cache was turned off, or the connection became metered.
    Stopped,
    /// `YouTube` asked to slow down, or the hourly budget for background work is used: this song is not at fault, so
    /// it is not marked as failed, and the keeper pauses instead of going on to the next one.
    RateLimited,
    Failed(String),
}

/// What the keeper needs from the app; tests give it a stand-in.
pub trait World {
    /// The songs of `list`; `None` when it is a playlist that is gone.
    fn songs(&self, list: List) -> Result<Option<Vec<Song>>, String>;
    /// Whether downloading ahead is allowed on this connection now.
    fn allowed(&self) -> bool;
    /// Downloads the song `key` into the cache, if it takes at most `room` bytes, giving up as soon as `stop` says so.
    fn download(&self, key: &str, room: u64, stop: &dyn Fn() -> bool) -> Fetch;
    /// Tells the window how far keeping has got.
    fn report(&self, status: &OfflineDto);
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    lists: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Room,
    Error,
}

struct Inner {
    lists: Vec<List>,
    /// Goes up with every change that matters (lists, library, limit): a waiting keeper looks again.
    generation: u64,
    /// Goes up when the lists change: the song being downloaded may no longer be wanted.
    lists_generation: u64,
    status: OfflineDto,
    /// The title of the song being downloaded.
    current: Option<String>,
    /// Songs that could not be downloaded, until when they are left alone, and why.
    failed: HashMap<String, (Instant, Why)>,
}

/// What the keeper should do after a look.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Again,
    Wait(Duration),
}

pub struct Offline {
    survey_lock: Mutex<()>,
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
    wake: Condvar,
}

/// The songs of the kept lists, as they are on this device.
struct Survey {
    lists: Vec<OfflineListDto>,
    /// Every song of every kept list that can be kept, once.
    wanted: Vec<String>,
    /// The wanted songs not kept yet, in list order.
    missing: Vec<Song>,
    /// Kept playlists that are gone.
    gone: Vec<List>,
}

fn survey(lists: &[List], cache: &AudioCache, world: &impl World) -> Result<Survey, String> {
    let mut out = Survey {
        lists: Vec::new(),
        wanted: Vec::new(),
        missing: Vec::new(),
        gone: Vec::new(),
    };
    let mut seen = HashSet::new();
    for &list in lists {
        let Some(songs) = world.songs(list)? else {
            out.gone.push(list);
            continue;
        };
        let (mut total, mut kept) = (0u32, 0u32);
        for song in songs {
            if pyxee_sources::key::cache_id(&song.key).is_none() {
                continue;
            }
            total += 1;
            let here = cache.kept_len(&song.key).is_some();
            kept += u32::from(here);
            if seen.insert(song.key.clone()) {
                out.wanted.push(song.key.clone());
                if !here {
                    out.missing.push(song);
                }
            }
        }
        out.lists.push(OfflineListDto {
            list: list.to_string(),
            songs: total,
            kept,
        });
    }
    Ok(out)
}

impl Offline {
    /// The lists saved in `path`, none when there is no such file.
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut lists: Vec<List> = Vec::new();
        let saved = path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
            .unwrap_or_default();
        for list in saved.lists.iter().filter_map(|l| List::parse(l)) {
            if !lists.contains(&list) {
                lists.push(list);
            }
        }
        let status = OfflineDto {
            lists: lists
                .iter()
                .map(|l| OfflineListDto {
                    list: l.to_string(),
                    songs: 0,
                    kept: 0,
                })
                .collect(),
            state: OfflineStateDto::Ready,
            current: None,
            failed: 0,
        };
        Self {
            survey_lock: Mutex::new(()),
            path,
            inner: Mutex::new(Inner {
                lists,
                generation: 0,
                lists_generation: 0,
                status,
                current: None,
                failed: HashMap::new(),
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> OfflineDto {
        self.lock().status.clone()
    }

    fn save(&self, lists: &[List]) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let saved = Saved {
            lists: lists.iter().map(ToString::to_string).collect(),
        };
        serde_json::to_vec(&saved)
            .map_err(std::io::Error::other)
            .and_then(|json| pyxee_shell::atomic::write(path, &json))
            .map_err(|e| format!("Could not save the lists kept offline: {e}"))
    }

    fn changed(&self, inner: &mut Inner) {
        inner.generation += 1;
        self.wake.notify_all();
    }

    /// Starts or stops keeping `list` offline.
    pub fn set_kept(&self, list: List, keep: bool) -> Result<(), String> {
        let mut inner = self.lock();
        if inner.lists.contains(&list) == keep {
            return Ok(());
        }
        let mut lists = inner.lists.clone();
        if keep {
            lists.push(list);
        } else {
            lists.retain(|l| *l != list);
        }
        self.save(&lists)?;
        inner.lists = lists;
        if !keep {
            let name = list.to_string();
            inner.status.lists.retain(|l| l.list != name);
        }
        inner.failed.clear();
        inner.lists_generation += 1;
        self.changed(&mut inner);
        Ok(())
    }

    /// Something the kept lists are made of changed (the library): the keeper looks again.
    pub fn poke(&self) {
        self.changed(&mut self.lock());
    }

    /// The offline cache's limit changed: songs that did not fit are tried again.
    pub fn limit_changed(&self) {
        let mut inner = self.lock();
        inner.failed.retain(|_, (_, why)| *why != Why::Room);
        self.changed(&mut inner);
    }

    fn forget(&self, gone: &[List]) {
        let mut inner = self.lock();
        inner.lists.retain(|l| !gone.contains(l));
        inner.lists_generation += 1;
        if let Err(e) = self.save(&inner.lists) {
            log::warn!("{e}");
        }
    }

    /// Looks at the kept lists, publishes how far keeping them has got, and says which song to download next.
    fn look(&self, cache: &AudioCache, world: &impl World) -> (Option<Song>, Next) {
        // Never let an older worker survey replace the protection computed after a restore or Undo.
        let survey_guard = self
            .survey_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let lists = self.lock().lists.clone();
        let s = match survey(&lists, cache, world) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("lists kept offline: could not read the library: {e}");
                return (None, Next::Wait(RECHECK_ERROR));
            }
        };
        if !s.gone.is_empty() {
            self.forget(&s.gone);
        }
        cache.protect(s.wanted.iter().map(String::as_str));
        let now = Instant::now();
        let mut inner = self.lock();
        inner.failed.retain(|_, (until, _)| *until > now);
        let failed = &inner.failed;
        let left_alone = |song: &Song| failed.contains_key(&song.key);
        let errors = s
            .missing
            .iter()
            .filter(|song| failed.get(&song.key).is_some_and(|f| f.1 == Why::Error))
            .count();
        let no_room = s
            .missing
            .iter()
            .any(|song| failed.get(&song.key).is_some_and(|f| f.1 == Why::Room));
        let next_retry = s
            .missing
            .iter()
            .filter_map(|song| failed.get(&song.key))
            .map(|f| f.0.saturating_duration_since(now))
            .min()
            .map_or(IDLE, |d| d.min(IDLE));
        let to_do: Vec<&Song> = s.missing.iter().filter(|song| !left_alone(song)).collect();
        let (state, song, next) = if s.lists.is_empty() {
            (OfflineStateDto::Ready, None, Next::Wait(IDLE))
        } else if !cache.enabled() {
            (OfflineStateDto::CacheOff, None, Next::Wait(IDLE))
        } else if to_do.is_empty() {
            let state = if no_room {
                OfflineStateDto::Full
            } else {
                OfflineStateDto::Ready
            };
            (state, None, Next::Wait(next_retry))
        } else if !world.allowed() {
            (OfflineStateDto::Metered, None, Next::Wait(RECHECK_NETWORK))
        } else if cache.room_for_protected() < MIN_ROOM {
            (OfflineStateDto::Full, None, Next::Wait(IDLE))
        } else {
            (
                OfflineStateDto::Downloading,
                Some(to_do[0].clone()),
                Next::Again,
            )
        };
        // A look while a song is being downloaded (the listener changed something) says so.
        let (state, current) = match &inner.current {
            Some(title) => (OfflineStateDto::Downloading, Some(title.clone())),
            None => (state, song.as_ref().map(|s| s.title.clone())),
        };
        let status = OfflineDto {
            lists: s.lists,
            state,
            current,
            failed: u32::try_from(errors).unwrap_or(u32::MAX),
        };
        if status != inner.status {
            inner.status = status.clone();
            drop(inner);
            drop(survey_guard);
            world.report(&status);
        }
        (song, next)
    }

    /// Publishes how far keeping has got now, without downloading (after the listener changed something).
    pub fn refresh(&self, cache: &AudioCache, world: &impl World) {
        let _ = self.look(cache, world);
    }

    /// One look, and the download of one song when one is due.
    pub fn pass(&self, cache: &AudioCache, world: &impl World) -> Next {
        let (song, next) = self.look(cache, world);
        let Some(song) = song else {
            return next;
        };
        let lists_generation = {
            let mut inner = self.lock();
            inner.current = Some(song.title.clone());
            inner.lists_generation
        };
        let stop = || {
            !cache.enabled() || !world.allowed() || self.lock().lists_generation != lists_generation
        };
        let fetched = world.download(&song.key, cache.room_for_protected(), &stop);
        let mut inner = self.lock();
        inner.current = None;
        let now = Instant::now();
        match fetched {
            Fetch::Kept => log::info!("{}: kept offline", song.key),
            Fetch::Stopped => {}
            Fetch::RateLimited => {
                log::info!(
                    "{}: YouTube asked to slow down; keeping lists offline waits {RATE_LIMIT_PAUSE:?}",
                    song.key
                );
                return Next::Wait(RATE_LIMIT_PAUSE);
            }
            Fetch::TooBig => {
                log::info!("{}: no room left to keep it offline", song.key);
                inner
                    .failed
                    .insert(song.key, (now + RETRY_NO_ROOM, Why::Room));
            }
            Fetch::Failed(e) => {
                log::warn!("{}: could not keep it offline: {e}", song.key);
                inner
                    .failed
                    .insert(song.key, (now + RETRY_FAILED, Why::Error));
            }
        }
        Next::Again
    }

    /// Waits until something changes after `seen`, or for `at_most`.
    fn wait(&self, seen: u64, at_most: Duration) {
        let until = Instant::now() + at_most;
        let mut inner = self.lock();
        while inner.generation == seen {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            inner = self
                .wake
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Keeps the lists offline for as long as the app runs.
    pub fn run(&self, cache: &AudioCache, world: &impl World) {
        loop {
            let seen = self.lock().generation;
            match self.pass(cache, world) {
                Next::Again => std::thread::sleep(BETWEEN_SONGS),
                Next::Wait(d) => self.wait(seen, d),
            }
        }
    }
}

/// Downloads the song `key` whole and keeps it in `cache`, the way playing it would.
fn download(
    source: &dyn MusicSource,
    cache: &Arc<AudioCache>,
    key: &str,
    room: u64,
    stop: &dyn Fn() -> bool,
    policy: &pyxee_shell::fetch_ahead::FetchAhead,
) -> Fetch {
    let revision = policy.revision();
    let stopped = || stop() || policy.revision() != revision;
    if stopped() {
        return Fetch::Stopped;
    }
    if cache.kept_len(key).is_some() {
        return Fetch::Kept;
    }
    // Nobody is waiting for these songs: they take the turn of background work, which the hourly budget holds back.
    let info = match pyxee_sources::gate::background(|| source.resolve_stream(key)) {
        Err(_) if stopped() => return Fetch::Stopped,
        Err(pyxee_sources::SourceError::RateLimited) => return Fetch::RateLimited,
        Ok(info) => info,
        Err(e) => return Fetch::Failed(e.to_string()),
    };
    if stopped() {
        return Fetch::Stopped;
    }
    if !info.url.starts_with("http") {
        return Fetch::Failed("it is not a stream".into());
    }
    let Some(keep) = cache.hook_for(key, &info.ext, info.meta.loudness_db) else {
        return Fetch::Failed(format!("a {} stream cannot be kept", info.ext));
    };
    let (written, done) = std::sync::mpsc::sync_channel::<()>(1);
    let hook: CompletionHook = Arc::new(move |chunks: &[Arc<Vec<u8>>]| {
        keep(chunks);
        let _ = written.try_send(());
    });
    let cancel = Arc::new(AtomicBool::new(false));
    // The HTTP worker reads ahead independently of our read loop.
    let guard = policy.clone();
    let allowed = move || guard.allowed() && guard.revision() == revision;
    let mut stream = match HttpRangeSource::open_guarded(
        &info.url,
        &info.headers,
        cancel,
        Some(hook),
        false,
        Some(Arc::new(allowed)),
    ) {
        Ok(s) => s,
        Err(pyxee_audio::AudioError::RateLimited) => return Fetch::RateLimited,
        Err(_) if stopped() => return Fetch::Stopped,
        Err(e) => return Fetch::Failed(e.to_string()),
    };
    let len = match stream
        .seek(SeekFrom::End(0))
        .and_then(|len| stream.seek(SeekFrom::Start(0)).map(|_| len))
    {
        Ok(len) => len,
        Err(e) => return Fetch::Failed(e.to_string()),
    };
    if len > room || len > WHOLE_LIMIT {
        return Fetch::TooBig;
    }
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if stopped() {
            return Fetch::Stopped;
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) if stopped() => return Fetch::Stopped,
            Err(e) if pyxee_audio::http::rate_limited(&e) => return Fetch::RateLimited,
            Err(e) => return Fetch::Failed(e.to_string()),
        }
    }
    if done.recv_timeout(WRITE_WAIT).is_err() || cache.kept_len(key).is_none() {
        return Fetch::Failed("it could not be written to the offline folder".into());
    }
    Fetch::Kept
}

/// The world as the running app has it: the library's lists, the connection's allowance, the music source, and the UI
/// that is told how far the keeping is.
struct AppWorld<'a> {
    state: &'a AppState,
}

impl World for AppWorld<'_> {
    fn songs(&self, list: List) -> Result<Option<Vec<Song>>, String> {
        let lib = self
            .state
            .library
            .lock()
            .map_err(|_| "The library is unavailable.".to_string())?;
        Ok(lib.offline_songs(list)?.map(|tracks| {
            tracks
                .into_iter()
                .map(|t| Song {
                    key: t.key,
                    title: t.title,
                })
                .collect()
        }))
    }

    fn allowed(&self) -> bool {
        self.state.fetch_ahead.allowed()
    }

    fn download(&self, key: &str, room: u64, stop: &dyn Fn() -> bool) -> Fetch {
        let result = download(
            self.state.source.as_ref(),
            &self.state.audio_cache,
            key,
            room,
            stop,
            &self.state.fetch_ahead,
        );
        if matches!(result, Fetch::RateLimited) {
            self.state.source.pause_background(RATE_LIMIT_PAUSE);
        }
        result
    }

    fn report(&self, status: &OfflineDto) {
        self.state.emit(crate::UiEvent::Offline(status.clone()));
    }
}

/// Starts the keeper, on a thread of its own for as long as the app runs.
pub fn spawn(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    let started = std::thread::Builder::new()
        .name("pyxee-offline".into())
        .spawn(move || {
            let offline = Arc::clone(&state.offline);
            let cache = Arc::clone(&state.audio_cache);
            offline.run(&cache, &AppWorld { state: &state });
        });
    if let Err(e) = started {
        log::warn!("could not start keeping lists offline: {e}");
    }
}

/// Starts (`keep`) or stops keeping `list` (`liked` or `playlist:<id>`) offline, and answers the new status. A list no
/// longer kept keeps its songs until they make way like any song that played.
pub fn keep(state: &AppState, list: &str, keep: bool) -> Result<OfflineDto, String> {
    let list = List::parse(list).ok_or("That list cannot be kept offline.")?;
    state.offline.set_kept(list, keep)?;
    refresh(state);
    Ok(state.offline.status())
}

pub(crate) fn refresh(state: &AppState) {
    state
        .offline
        .refresh(&state.audio_cache, &AppWorld { state });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const MIB: usize = 1024 * 1024;

    struct Fake {
        cache: Arc<AudioCache>,
        liked: RefCell<Vec<Song>>,
        playlists: RefCell<HashMap<i64, Vec<Song>>>,
        allowed: std::cell::Cell<bool>,
        sizes: HashMap<String, usize>,
        broken: HashSet<String>,
        limited: std::cell::Cell<bool>,
        downloads: RefCell<Vec<String>>,
        reports: RefCell<Vec<OfflineDto>>,
    }

    fn song(key: &str) -> Song {
        Song {
            key: key.into(),
            title: format!("Title of {key}"),
        }
    }

    impl World for Fake {
        fn songs(&self, list: List) -> Result<Option<Vec<Song>>, String> {
            Ok(match list {
                List::Liked => Some(self.liked.borrow().clone()),
                List::Playlist(id) => self.playlists.borrow().get(&id).cloned(),
            })
        }
        fn allowed(&self) -> bool {
            self.allowed.get()
        }
        fn download(&self, key: &str, room: u64, stop: &dyn Fn() -> bool) -> Fetch {
            self.downloads.borrow_mut().push(key.to_string());
            if self.limited.get() {
                return Fetch::RateLimited;
            }
            if self.broken.contains(key) {
                return Fetch::Failed("refused".into());
            }
            let size = self.sizes.get(key).copied().unwrap_or(1000);
            if size as u64 > room {
                return Fetch::TooBig;
            }
            if stop() {
                return Fetch::Stopped;
            }
            self.cache.store(key, "webm", &[Arc::new(vec![1u8; size])]);
            Fetch::Kept
        }
        fn report(&self, status: &OfflineDto) {
            self.reports.borrow_mut().push(status.clone());
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyxee-offline-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake(dir: &std::path::Path, limit_mb: u32) -> Fake {
        let cache = Arc::new(AudioCache::open(Some(dir.join("audio")), None));
        cache.set_limit_mb(limit_mb).unwrap();
        Fake {
            cache,
            liked: RefCell::new(Vec::new()),
            playlists: RefCell::new(HashMap::new()),
            allowed: std::cell::Cell::new(true),
            sizes: HashMap::new(),
            broken: HashSet::new(),
            limited: std::cell::Cell::new(false),
            downloads: RefCell::new(Vec::new()),
            reports: RefCell::new(Vec::new()),
        }
    }

    /// Passes until the keeper has nothing left to do.
    fn settle(o: &Offline, w: &Fake) -> Next {
        for _ in 0..100 {
            match o.pass(&w.cache, w) {
                Next::Again => {}
                wait @ Next::Wait(_) => return wait,
            }
        }
        panic!("the keeper never settled");
    }

    #[test]
    fn failed_saves_do_not_change_preferences_or_delete_audio() {
        let dir = scratch("denied");
        let blocked = dir.join("blocked.json");
        std::fs::create_dir(&blocked).unwrap();
        let cache = AudioCache::open(Some(dir.join("audio")), Some(blocked.clone()));
        let offline = Offline::load(Some(blocked.clone()));
        assert!(cache.set_limit_mb(8).is_err());
        assert_eq!(cache.usage().limit_mb, 0);
        assert!(offline.set_kept(List::Liked, true).is_err());
        assert_eq!(offline.lock().lists, []);
        std::fs::remove_dir(&blocked).unwrap();
        offline.set_kept(List::Liked, true).unwrap();
        assert_eq!(Offline::load(Some(blocked)).lock().lists, [List::Liked]);
    }

    #[cfg(windows)]
    #[test]
    fn locked_settings_keep_pins_limit_and_files_until_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("locked");
        let pins = dir.join("pins.json");
        let settings = dir.join("limit.json");
        let audio = dir.join("audio");
        let cache = Arc::new(AudioCache::open(
            Some(audio.clone()),
            Some(settings.clone()),
        ));
        let offline = Offline::load(Some(pins.clone()));
        cache.set_limit_mb(8).unwrap();
        offline.set_kept(List::Liked, true).unwrap();
        cache.hook_for("yt:aaaaaaaaaaa", "webm", None).unwrap()(&[Arc::new(vec![1; 4096])]);
        let locks = [&pins, &settings].map(|path| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(path)
                .unwrap()
        });
        assert!(cache.set_limit_mb(0).is_err());
        assert!(offline.set_kept(List::Liked, false).is_err());
        assert_eq!(offline.lock().lists, [List::Liked]);
        assert_eq!(cache.usage().limit_mb, 8);
        assert_eq!(cache.usage().songs, 1);
        drop(locks);
        assert_eq!(Offline::load(Some(pins)).lock().lists, [List::Liked]);
        assert_eq!(
            AudioCache::open(Some(audio), Some(settings))
                .usage()
                .limit_mb,
            8
        );
        cache.set_limit_mb(0).unwrap();
        offline.set_kept(List::Liked, false).unwrap();
        assert_eq!(cache.usage().songs, 0);
        assert_eq!(offline.lock().lists, []);
    }

    #[test]
    fn lists_parse_and_print_the_same_way() {
        assert_eq!(List::parse("liked"), Some(List::Liked));
        assert_eq!(List::parse("playlist:12"), Some(List::Playlist(12)));
        assert_eq!(List::Playlist(12).to_string(), "playlist:12");
        for bad in [
            "",
            "Liked",
            "playlist:",
            "playlist:x",
            "playlist:0",
            "playlist:-3",
            "album:1",
        ] {
            assert_eq!(List::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_kept_list_is_downloaded_once_song_by_song_and_only_its_youtube_songs() {
        let dir = scratch("keep");
        let w = fake(&dir, 100);
        w.playlists.borrow_mut().insert(
            7,
            vec![
                song("yt:aaaaaaaaaaa"),
                song("file:/music/x.mp3"),
                song("yt:bbbbbbbbbbb"),
                song("yt:aaaaaaaaaaa"),
            ],
        );
        let o = Offline::load(Some(dir.join("offline-lists.json")));
        assert!(matches!(settle(&o, &w), Next::Wait(_)));
        assert!(
            w.downloads.borrow().is_empty(),
            "nothing kept, nothing downloaded"
        );
        o.set_kept(List::Playlist(7), true).unwrap();
        assert_eq!(settle(&o, &w), Next::Wait(IDLE));
        assert_eq!(*w.downloads.borrow(), ["yt:aaaaaaaaaaa", "yt:bbbbbbbbbbb"]);
        let status = o.status();
        assert_eq!(status.state, OfflineStateDto::Ready);
        assert_eq!(status.current, None);
        assert_eq!(
            status.lists,
            [OfflineListDto {
                list: "playlist:7".into(),
                songs: 3,
                kept: 3
            }]
        );
        assert!(
            w.reports
                .borrow()
                .iter()
                .any(|r| r.state == OfflineStateDto::Downloading
                    && r.current.as_deref() == Some("Title of yt:aaaaaaaaaaa")),
            "the song being downloaded is shown"
        );
        // Remembered across a restart.
        let again = Offline::load(Some(dir.join("offline-lists.json")));
        assert_eq!(again.status().lists[0].list, "playlist:7");
    }

    #[test]
    fn kept_songs_survive_removing_played_songs_and_stop_being_protected_when_the_list_is_let_go() {
        let dir = scratch("protect");
        let w = fake(&dir, 100);
        w.liked.borrow_mut().push(song("yt:aaaaaaaaaaa"));
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        settle(&o, &w);
        w.cache
            .store("yt:ccccccccccc", "webm", &[Arc::new(vec![1u8; 10])]);
        w.cache.clear_played();
        assert!(w.cache.kept_len("yt:aaaaaaaaaaa").is_some());
        assert!(w.cache.kept_len("yt:ccccccccccc").is_none());
        o.set_kept(List::Liked, false).unwrap();
        settle(&o, &w);
        assert_eq!(o.status().lists, Vec::<OfflineListDto>::new());
        w.cache.clear_played();
        assert!(
            w.cache.kept_len("yt:aaaaaaaaaaa").is_none(),
            "no longer kept: an ordinary played song"
        );
    }

    #[test]
    fn nothing_is_downloaded_with_the_cache_off_or_on_a_metered_connection() {
        let dir = scratch("gates");
        let w = fake(&dir, 0);
        w.liked.borrow_mut().push(song("yt:aaaaaaaaaaa"));
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        settle(&o, &w);
        assert_eq!(o.status().state, OfflineStateDto::CacheOff);
        w.cache.set_limit_mb(100).unwrap();
        w.allowed.set(false);
        assert_eq!(settle(&o, &w), Next::Wait(RECHECK_NETWORK));
        assert_eq!(o.status().state, OfflineStateDto::Metered);
        assert!(w.downloads.borrow().is_empty());
        w.allowed.set(true);
        settle(&o, &w);
        assert_eq!(o.status().lists[0].kept, 1);
    }

    #[test]
    fn songs_that_do_not_fit_or_fail_are_left_alone_until_later_and_others_go_on() {
        let dir = scratch("full");
        let mut w = fake(&dir, 2);
        w.sizes.insert("yt:bbbbbbbbbbb".into(), 3 * MIB);
        w.broken.insert("yt:ccccccccccc".into());
        *w.liked.borrow_mut() = vec![
            song("yt:aaaaaaaaaaa"),
            song("yt:bbbbbbbbbbb"),
            song("yt:ccccccccccc"),
            song("yt:ddddddddddd"),
        ];
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        let next = settle(&o, &w);
        assert!(matches!(next, Next::Wait(d) if d <= RETRY_FAILED));
        let status = o.status();
        assert_eq!(status.state, OfflineStateDto::Full, "one song had no room");
        assert_eq!(status.failed, 1);
        assert_eq!(status.lists[0].kept, 2);
        assert_eq!(w.downloads.borrow().len(), 4, "each tried once");
        settle(&o, &w);
        assert_eq!(w.downloads.borrow().len(), 4, "not again right away");
        // A bigger limit tries the one that did not fit again, but not the broken one.
        w.cache.set_limit_mb(100).unwrap();
        o.limit_changed();
        settle(&o, &w);
        assert_eq!(w.downloads.borrow().len(), 5);
        assert_eq!(o.status().lists[0].kept, 3);
        assert_eq!(o.status().state, OfflineStateDto::Ready);
        // Asking for the list again tries every song again.
        w.broken.clear();
        o.set_kept(List::Liked, false).unwrap();
        o.set_kept(List::Liked, true).unwrap();
        settle(&o, &w);
        assert_eq!(o.status().lists[0].kept, 4);
    }

    #[test]
    fn fifty_songs_are_kept_once_even_on_a_second_pass() {
        let dir = scratch("fifty");
        let w = fake(&dir, 64);
        *w.liked.borrow_mut() = (0..50).map(|i| song(&format!("yt:{i:011}"))).collect();
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        settle(&o, &w);
        settle(&o, &w);
        assert_eq!(o.status().lists[0].kept, 50);
        assert_eq!(w.downloads.borrow().len(), 50);
    }

    #[test]
    fn a_rate_limit_pauses_the_keeper_and_marks_no_song_as_failed() {
        let dir = scratch("limited");
        let w = fake(&dir, 50);
        *w.liked.borrow_mut() = vec![song("yt:aaaaaaaaaaa"), song("yt:bbbbbbbbbbb")];
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        w.limited.set(true);
        assert!(matches!(o.pass(&w.cache, &w), Next::Wait(d) if d == RATE_LIMIT_PAUSE));
        assert_eq!(
            w.downloads.borrow().len(),
            1,
            "the second song is not asked"
        );
        assert_eq!(o.status().failed, 0, "nobody is at fault");
        // Once the limit is gone both are kept, with no wait for a retry time.
        w.limited.set(false);
        settle(&o, &w);
        assert_eq!(o.status().lists[0].kept, 2);
        assert_eq!(w.downloads.borrow().len(), 3);
    }

    #[test]
    fn a_deleted_playlist_stops_being_kept() {
        let dir = scratch("gone");
        let w = fake(&dir, 100);
        w.playlists
            .borrow_mut()
            .insert(3, vec![song("yt:aaaaaaaaaaa")]);
        let path = dir.join("offline-lists.json");
        let o = Offline::load(Some(path.clone()));
        o.set_kept(List::Playlist(3), true).unwrap();
        o.set_kept(List::Liked, true).unwrap();
        settle(&o, &w);
        w.playlists.borrow_mut().clear();
        o.poke();
        settle(&o, &w);
        let lists: Vec<String> = o.status().lists.into_iter().map(|l| l.list).collect();
        assert_eq!(lists, ["liked"]);
        assert_eq!(Offline::load(Some(path)).status().lists.len(), 1);
    }

    #[test]
    fn a_download_stops_when_its_list_is_let_go() {
        struct Letting<'a> {
            inner: &'a Fake,
            offline: &'a Offline,
        }
        impl World for Letting<'_> {
            fn songs(&self, list: List) -> Result<Option<Vec<Song>>, String> {
                self.inner.songs(list)
            }
            fn allowed(&self) -> bool {
                true
            }
            fn download(&self, key: &str, room: u64, stop: &dyn Fn() -> bool) -> Fetch {
                self.offline.set_kept(List::Liked, false).unwrap();
                assert!(stop(), "the list was let go meanwhile");
                self.inner.download(key, room, stop)
            }
            fn report(&self, _: &OfflineDto) {}
        }
        let dir = scratch("stop");
        let w = fake(&dir, 100);
        w.liked.borrow_mut().push(song("yt:aaaaaaaaaaa"));
        let o = Offline::load(None);
        o.set_kept(List::Liked, true).unwrap();
        let letting = Letting {
            inner: &w,
            offline: &o,
        };
        assert_eq!(o.pass(&w.cache, &letting), Next::Again);
        assert!(w.cache.kept_len("yt:aaaaaaaaaaa").is_none());
    }

    #[test]
    fn waiting_ends_as_soon_as_something_changes() {
        let o = Arc::new(Offline::load(None));
        let seen = o.lock().generation;
        let other = Arc::clone(&o);
        let poker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            other.poke();
        });
        let started = Instant::now();
        o.wait(seen, Duration::from_secs(30));
        assert!(started.elapsed() < Duration::from_secs(10));
        poker.join().unwrap();
    }
}
