//! Songs kept on disk after they were played, so they play again without the network, without resolving their address
//! and without yt-dlp: instantly, and when `YouTube` does not answer.
//!
//! A song is kept when its stream was downloaded completely while it played (the range reader reports that, see
//! `pyxee_audio::http::CompletionHook`). The files live in one folder, named by `pyxee_sources::key::cache_id` (the
//! source, the video and a hash of its exact id, since the folder's file system ignores case and video ids do not), and
//! the oldest-used ones are deleted when the folder grows past the limit the listener chose. Files kept by versions
//! before 0.9 (named after the bare video id) are renamed when the cache opens.
//!
//! The songs of the lists the listener keeps offline (see `crate::offline`) are protected: they are downloaded on
//! purpose, so the oldest-used songs that merely played go before any of them, and "Remove kept songs" leaves them.

// Tauri hands a command its arguments by value (`State`, the deserialised payload): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::AudioCacheDto;
use pyxee_audio::http::CompletionHook;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;
use tauri::State;

/// What a song is kept as: what `YouTube` serves for it, which is also all the player has to read.
const EXTENSIONS: [&str; 2] = ["webm", "m4a"];
const PART: &str = "part";
/// A kept song's loudness (see `Leveling`), in a small file of its own beside it (`<name>.webm.loud`): the audio file
/// has no place for it.
const LOUD: &str = "loud";
const MIB: u64 = 1024 * 1024;
/// Numbers the temporary files, see `AudioCache::store`.
static NEXT_PART: AtomicU64 = AtomicU64::new(0);
/// The limit until the listener chooses one: 0, so nothing is kept.
pub const DEFAULT_LIMIT_MB: u32 = 0;
/// The most the cache may ever take (4 GB), whatever was asked or saved.
pub const MAX_LIMIT_MB: u32 = 4096;

#[derive(Serialize, Deserialize)]
struct Saved {
    limit_mb: u32,
}

pub struct AudioCache {
    /// `None`: there is no data folder to keep songs in, so nothing is kept.
    dir: Option<PathBuf>,
    /// Where the limit is kept between runs.
    settings: Option<PathBuf>,
    limit_bytes: AtomicU64,
    /// The lyrics of the songs looked up while songs are being kept: they follow the same switch, so turning the
    /// cache off or removing the kept songs removes them too. `None`: there is no folder for them.
    lyrics: Option<pyxee_lyrics::Store>,
    /// The names (see `stem`) of the songs of the lists kept offline: evicted last, and never by "Remove kept songs".
    protected: Mutex<HashSet<String>>,
}

/// What the Offline page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub songs: u32,
    pub used_mb: u32,
    pub limit_mb: u32,
}

/// The name a song is kept under (without extension), for a `yt:` key; `None` for anything that is not kept.
fn stem(key: &str) -> Option<String> {
    pyxee_sources::key::cache_id(key)
}

/// The loudness file beside the kept file `path`.
fn loud_path(path: &std::path::Path) -> PathBuf {
    path.with_added_extension(LOUD)
}

fn extension_of(ext: &str) -> Option<&'static str> {
    EXTENSIONS
        .iter()
        .copied()
        .find(|e| e.eq_ignore_ascii_case(ext))
}

impl AudioCache {
    /// The cache in `dir` (created when the first song is kept), with the limit saved in `settings` or the default.
    pub fn open(dir: Option<PathBuf>, settings: Option<PathBuf>) -> Self {
        let saved_mb = settings
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
            .map_or(DEFAULT_LIMIT_MB, |s| s.limit_mb);
        let limit_mb = saved_mb.min(MAX_LIMIT_MB);
        let cache = Self {
            dir,
            settings,
            limit_bytes: AtomicU64::new(u64::from(limit_mb) * MIB),
            lyrics: None,
            protected: Mutex::new(HashSet::new()),
        };
        cache.remove_partial_files();
        cache.rename_old_files();
        if saved_mb > limit_mb {
            // A limit saved by an older version that allowed more than the cap: trim what no longer fits.
            cache.evict();
        }
        cache
    }

    /// The same cache, keeping lyrics in `dir` too (only while songs are kept: with the cache off, what an earlier run
    /// left there is removed now).
    #[must_use]
    pub fn with_lyrics(mut self, dir: Option<PathBuf>) -> Self {
        self.lyrics = dir.map(pyxee_lyrics::Store::new);
        if let Some(store) = &self.lyrics {
            store.tidy();
            if !self.enabled() {
                store.clear();
            }
        }
        self
    }

    /// The kept lyrics of the song `key`, when songs are being kept and its lyrics were looked up before.
    pub fn lyrics_lookup(&self, key: &str) -> Option<pyxee_lyrics::Lyrics> {
        if !self.enabled() {
            return None;
        }
        self.lyrics.as_ref()?.get(key)
    }

    /// Keeps the lyrics of the song `key` for next time, when songs are being kept.
    pub fn lyrics_keep(&self, key: &str, lyrics: &pyxee_lyrics::Lyrics) {
        if !self.enabled() {
            return;
        }
        if let Some(store) = &self.lyrics
            && let Err(e) = store.put(key, lyrics)
        {
            log::warn!("could not keep the lyrics of {key}: {e}");
        }
    }

    fn limit_mb(&self) -> u32 {
        u32::try_from(self.limit_bytes.load(Ordering::Relaxed) / MIB).unwrap_or(u32::MAX)
    }

    /// Whether songs are kept at all.
    pub fn enabled(&self) -> bool {
        self.dir.is_some() && self.limit_bytes.load(Ordering::Relaxed) > 0
    }

    /// Changes the limit (0 keeps nothing and empties the folder; more than `MAX_LIMIT_MB` is cut to it), remembers it,
    /// and deletes what no longer fits.
    pub fn set_limit_mb(&self, mb: u32) {
        let mb = mb.min(MAX_LIMIT_MB);
        self.limit_bytes
            .store(u64::from(mb) * MIB, Ordering::Relaxed);
        if let Some(p) = &self.settings {
            let saved = serde_json::to_vec(&Saved { limit_mb: mb });
            if let Err(e) = saved
                .map_err(std::io::Error::other)
                .and_then(|json| pyxee_shell::atomic::write(p, &json))
            {
                log::warn!("could not save the offline cache limit: {e}");
            }
        }
        if mb == 0 {
            self.clear();
        } else {
            self.evict();
        }
    }

    fn files(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Some(dir) = &self.dir else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let ext = path.extension()?.to_str()?;
                extension_of(ext)?;
                let meta = e.metadata().ok()?;
                meta.is_file().then(|| {
                    (
                        path,
                        meta.len(),
                        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    )
                })
            })
            .collect()
    }

    pub fn usage(&self) -> Usage {
        let files = self.files();
        let bytes: u64 = files.iter().map(|f| f.1).sum();
        Usage {
            songs: u32::try_from(files.len()).unwrap_or(u32::MAX),
            used_mb: u32::try_from(bytes.div_ceil(MIB)).unwrap_or(u32::MAX),
            limit_mb: self.limit_mb(),
        }
    }

    /// The kept file of the song `key` and its extension, if there is one. Looking it up counts as using it.
    pub fn lookup(&self, key: &str) -> Option<(PathBuf, &'static str)> {
        if !self.enabled() {
            return None;
        }
        let id = stem(key)?;
        let dir = self.dir.as_ref()?;
        for ext in EXTENSIONS {
            let path = dir.join(format!("{id}.{ext}"));
            if std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 0) {
                // The oldest-used go first when space is needed: opening one makes it new again.
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                    let _ = f.set_modified(SystemTime::now());
                }
                return Some((path, ext));
            }
        }
        None
    }

    /// How far above `YouTube`'s reference level the kept file `kept` (from `lookup`) is, when it was known as it was
    /// kept.
    pub fn loudness(kept: &std::path::Path) -> Option<f64> {
        let db: f64 = std::fs::read_to_string(loud_path(kept))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        db.is_finite().then_some(db)
    }

    /// The size of the kept file of the song `key`, if there is one. Unlike `lookup` this does not count as using it.
    pub fn kept_len(&self, key: &str) -> Option<u64> {
        if !self.enabled() {
            return None;
        }
        let id = stem(key)?;
        let dir = self.dir.as_ref()?;
        EXTENSIONS.iter().find_map(|ext| {
            std::fs::metadata(dir.join(format!("{id}.{ext}")))
                .ok()
                .filter(|m| m.is_file() && m.len() > 0)
                .map(|m| m.len())
        })
    }

    /// The songs `keys` are the ones of the lists kept offline from now on (see `protected`).
    pub fn protect<'a>(&self, keys: impl IntoIterator<Item = &'a str>) {
        let names = keys.into_iter().filter_map(stem).collect();
        *self
            .protected
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = names;
    }

    fn is_protected(&self, path: &std::path::Path) -> bool {
        let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
            return false;
        };
        self.protected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(name)
    }

    /// The room left for the songs of the lists kept offline: the limit less what their kept songs already take.
    /// Songs that merely played do not count, since they make way.
    pub fn room_for_protected(&self) -> u64 {
        let taken: u64 = self
            .files()
            .iter()
            .filter(|f| self.is_protected(&f.0))
            .map(|f| f.1)
            .sum();
        self.limit_bytes
            .load(Ordering::Relaxed)
            .saturating_sub(taken)
    }

    /// Forgets the kept file of `key` (it could not be played).
    pub fn remove(&self, key: &str) {
        let (Some(id), Some(dir)) = (stem(key), &self.dir) else {
            return;
        };
        for ext in EXTENSIONS {
            let path = dir.join(format!("{id}.{ext}"));
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(loud_path(&path));
        }
    }

    /// Keeps a song without a loudness.
    #[cfg(test)]
    pub fn store(&self, key: &str, ext: &str, chunks: &[Arc<Vec<u8>>]) {
        self.keep(key, ext, chunks, None);
    }

    /// Keeps the song `key`, whose stream was `ext`, as the chunks put together, with its loudness when it is known.
    /// Written under a temporary name and renamed, so a song is never half there.
    fn keep(&self, key: &str, ext: &str, chunks: &[Arc<Vec<u8>>], loudness: Option<f64>) {
        use std::io::Write;
        if !self.enabled() {
            return;
        }
        let (Some(id), Some(ext), Some(dir)) = (stem(key), extension_of(ext), &self.dir) else {
            return;
        };
        let size: u64 = chunks.iter().map(|c| c.len() as u64).sum();
        if size == 0 || size > self.limit_bytes.load(Ordering::Relaxed) {
            return;
        }
        // One temporary name per write: the same song can be downloaded twice at once (it is queued twice), and a
        // shared name let one writer truncate the file the other was about to rename into place.
        let n = NEXT_PART.fetch_add(1, Ordering::Relaxed);
        let part = dir.join(format!("{id}.{ext}.{n}.{PART}"));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(dir)?;
            let mut file = std::fs::File::create(&part)?;
            for c in chunks {
                file.write_all(c)?;
            }
            drop(file);
            std::fs::rename(&part, dir.join(format!("{id}.{ext}")))
        };
        match write() {
            Ok(()) => {
                log::info!("{key}: kept for offline replay ({} KiB)", size / 1024);
                let sidecar = loud_path(&dir.join(format!("{id}.{ext}")));
                match loudness.filter(|db| db.is_finite()) {
                    Some(db) => {
                        let _ = pyxee_shell::atomic::write(&sidecar, format!("{db:.2}").as_bytes());
                    }
                    None => {
                        let _ = std::fs::remove_file(&sidecar);
                    }
                }
                self.evict();
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                log::warn!("could not keep {key} for offline replay: {e}");
            }
        }
    }

    /// What the range reader calls when a song of `key` (a stream of type `ext`) has been downloaded completely. `None`
    /// when the song cannot or should not be kept.
    pub fn hook_for(
        self: &Arc<Self>,
        key: &str,
        ext: &str,
        loudness: Option<f64>,
    ) -> Option<CompletionHook> {
        if !self.enabled() || stem(key).is_none() || extension_of(ext).is_none() {
            return None;
        }
        let (cache, key, ext) = (Arc::clone(self), key.to_string(), ext.to_string());
        Some(Arc::new(move |chunks: &[Arc<Vec<u8>>]| {
            cache.keep(&key, &ext, chunks, loudness);
        }))
    }

    /// Deletes the oldest-used songs until what is kept fits the limit: songs that merely played first, the songs of
    /// the lists kept offline only when they alone no longer fit (the limit was lowered).
    fn evict(&self) {
        let limit = self.limit_bytes.load(Ordering::Relaxed);
        let mut files = self.files();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= limit {
            return;
        }
        files.sort_by_cached_key(|f| (self.is_protected(&f.0), f.2));
        for (path, len, _) in files {
            if total <= limit {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
                let _ = std::fs::remove_file(loud_path(&path));
            }
        }
    }

    /// Removes every kept song and the kept lyrics.
    pub fn clear(&self) {
        for (path, _, _) in self.files() {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(loud_path(&path));
        }
        if let Some(store) = &self.lyrics {
            store.clear();
        }
    }

    /// Removes the songs kept because they played, and the kept lyrics; the songs of the lists kept offline stay.
    pub fn clear_played(&self) {
        for (path, _, _) in self.files() {
            if !self.is_protected(&path) {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(loud_path(&path));
            }
        }
        if let Some(store) = &self.lyrics {
            store.clear();
        }
    }

    /// Files kept before the names were scoped by source (`<video id>.webm`, with `<video id>.loud` shared by both of a
    /// song's files) get their names (see `stem`), each with its own copy of the loudness.
    fn rename_old_files(&self) {
        let Some(dir) = &self.dir else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut old_loud = Vec::new();
        for e in entries.flatten() {
            let path = e.path();
            let (Some(name), Some(ext)) = (
                path.file_stem().and_then(|n| n.to_str()),
                path.extension().and_then(|x| x.to_str()),
            ) else {
                continue;
            };
            // Old names were exactly an 11-character video id; new ones are longer.
            if name.len() != 11 {
                continue;
            }
            let Some(id) = stem(&pyxee_sources::key::youtube(name)) else {
                continue;
            };
            if ext == LOUD {
                old_loud.push(path);
                continue;
            }
            let Some(ext) = extension_of(ext) else {
                continue;
            };
            let to = dir.join(format!("{id}.{ext}"));
            if std::fs::rename(&path, &to).is_ok() {
                let _ = std::fs::copy(dir.join(format!("{name}.{LOUD}")), loud_path(&to));
                log::info!("offline cache: {name}.{ext} renamed to {id}.{ext}");
            }
        }
        for path in old_loud {
            let _ = std::fs::remove_file(path);
        }
    }

    /// A song that was being written when the app closed leaves a `.part` file: nothing will ever finish it.
    fn remove_partial_files(&self) {
        let Some(dir) = &self.dir else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|x| x == PART) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

impl From<Usage> for AudioCacheDto {
    fn from(u: Usage) -> Self {
        Self {
            songs: u.songs,
            used_mb: u.used_mb,
            limit_mb: u.limit_mb,
        }
    }
}

#[tauri::command(async)]
pub fn audio_cache_get(cache: State<Arc<AudioCache>>) -> AudioCacheDto {
    cache.usage().into()
}

/// 0 turns the cache off and empties it.
#[tauri::command(async)]
pub fn audio_cache_set_limit(
    cache: State<Arc<AudioCache>>,
    offline: State<Arc<crate::offline::Offline>>,
    limit_mb: u32,
) -> AudioCacheDto {
    cache.set_limit_mb(limit_mb);
    offline.limit_changed();
    cache.usage().into()
}

#[tauri::command(async)]
pub fn audio_cache_clear(cache: State<Arc<AudioCache>>) -> AudioCacheDto {
    cache.clear_played();
    cache.usage().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "yt:aaaaaaaaaaa";
    const B: &str = "yt:bbbbbbbbbbb";
    const C: &str = "yt:ccccccccccc";

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pyxee-audiocache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn chunks(bytes: usize) -> Vec<Arc<Vec<u8>>> {
        vec![
            Arc::new(vec![7u8; bytes / 2]),
            Arc::new(vec![8u8; bytes - bytes / 2]),
        ]
    }

    fn cache(dir: &std::path::Path, limit_mb: u32) -> Arc<AudioCache> {
        let c = Arc::new(AudioCache::open(Some(dir.to_path_buf()), None));
        c.limit_bytes
            .store(u64::from(limit_mb) * MIB, Ordering::Relaxed);
        c
    }

    #[test]
    fn a_stored_song_is_found_again_with_every_byte_and_unknown_songs_are_not() {
        let dir = scratch("roundtrip");
        let c = cache(&dir, 100);
        assert!(c.lookup(A).is_none());
        c.store(A, "webm", &chunks(3000));
        let (path, ext) = c.lookup(A).expect("kept");
        assert_eq!(ext, "webm");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 3000);
        assert!(bytes[..1500].iter().all(|b| *b == 7) && bytes[1500..].iter().all(|b| *b == 8));
        assert!(c.lookup(B).is_none());
        c.remove(A);
        assert!(c.lookup(A).is_none());
    }

    #[test]
    fn a_songs_loudness_is_kept_with_it_and_goes_when_it_goes() {
        let dir = scratch("loudness");
        let c = cache(&dir, 100);
        let loud = |key: &str| c.lookup(key).and_then(|(p, _)| AudioCache::loudness(&p));
        let hook = c.hook_for(A, "webm", Some(3.9)).unwrap();
        hook(&chunks(2000));
        assert_eq!(loud(A), Some(3.9));
        assert_eq!(loud(B), None);
        // The same song kept again without a loudness forgets the old one.
        c.keep(A, "webm", &chunks(2000), None);
        assert_eq!(loud(A), None);
        c.keep(A, "webm", &chunks(2000), Some(-1.5));
        assert_eq!(loud(A), Some(-1.5));
        // Its other file keeps a loudness of its own: losing one does not take the other's.
        c.keep(A, "m4a", &chunks(2000), Some(2.0));
        let webm = c.lookup(A).unwrap().0;
        assert_eq!(AudioCache::loudness(&webm), Some(-1.5));
        std::fs::remove_file(&webm).unwrap();
        std::fs::remove_file(loud_path(&webm)).unwrap();
        assert_eq!(
            loud(A),
            Some(2.0),
            "the M4A is still there, with its loudness"
        );
        c.remove(A);
        assert_eq!(loud(A), None);
        c.keep(B, "webm", &chunks(2000), Some(1.0));
        c.clear();
        assert_eq!(loud(B), None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // A damaged file is no loudness.
        c.keep(A, "webm", &chunks(2000), None);
        let (kept, _) = c.lookup(A).unwrap();
        std::fs::write(loud_path(&kept), "loud").unwrap();
        assert_eq!(AudioCache::loudness(&kept), None);
    }

    #[test]
    fn only_youtube_songs_of_a_playable_kind_are_kept_and_names_cannot_escape_the_folder() {
        let dir = scratch("names");
        let c = cache(&dir, 100);
        c.store("file:/music/x.mp3", "webm", &chunks(100));
        c.store("yt:../../etc/passwd", "webm", &chunks(100));
        c.store("yt:with/slash", "webm", &chunks(100));
        c.store(A, "exe", &chunks(100));
        c.store(A, "mp3", &chunks(100));
        assert_eq!(c.usage().songs, 0);
        assert!(c.hook_for("file:/x", "webm", None).is_none());
        assert!(c.hook_for(A, "exe", None).is_none());
        assert!(c.hook_for(A, "m4a", None).is_some());
    }

    #[test]
    fn the_oldest_used_songs_go_first_when_the_limit_is_passed() {
        let dir = scratch("evict");
        let c = cache(&dir, 3);
        let mib = usize::try_from(MIB).unwrap();
        c.store(A, "webm", &chunks(mib + mib / 2));
        std::thread::sleep(std::time::Duration::from_millis(30));
        c.store(B, "webm", &chunks(mib + mib / 2));
        std::thread::sleep(std::time::Duration::from_millis(30));
        // Playing A again makes it the newest, so B is the oldest when C needs the room.
        assert!(c.lookup(A).is_some());
        std::thread::sleep(std::time::Duration::from_millis(30));
        c.store(C, "webm", &chunks(mib + mib / 2));
        assert!(c.lookup(A).is_some(), "recently used: kept");
        assert!(c.lookup(B).is_none(), "oldest: deleted");
        assert!(c.lookup(C).is_some());
        assert!(c.usage().used_mb <= 3);
    }

    #[test]
    fn a_song_bigger_than_the_whole_limit_is_not_kept_and_zero_keeps_nothing() {
        let dir = scratch("limits");
        let c = cache(&dir, 1);
        let mib = usize::try_from(MIB).unwrap();
        c.store(A, "webm", &chunks(2 * mib));
        assert_eq!(c.usage().songs, 0);
        c.set_limit_mb(50);
        c.store(A, "webm", &chunks(1000));
        assert_eq!(c.usage().songs, 1);
        c.set_limit_mb(0);
        assert_eq!(c.usage().songs, 0, "turning it off empties it");
        assert!(!c.enabled());
        c.store(B, "webm", &chunks(1000));
        assert!(c.lookup(B).is_none());
    }

    #[test]
    fn the_limit_survives_a_restart_and_half_written_files_are_swept() {
        let dir = scratch("restart");
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.json");
        let c = AudioCache::open(Some(dir.clone()), Some(settings.clone()));
        assert_eq!(c.usage().limit_mb, DEFAULT_LIMIT_MB);
        c.set_limit_mb(256);
        std::fs::write(dir.join("aaaaaaaaaaa.webm.part"), b"half").unwrap();
        let again = AudioCache::open(Some(dir.clone()), Some(settings));
        assert_eq!(again.usage().limit_mb, 256);
        assert!(!dir.join("aaaaaaaaaaa.webm.part").exists());
    }

    #[test]
    fn the_cache_starts_off_and_never_takes_more_than_4_gb() {
        let dir = scratch("max");
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.json");
        let c = AudioCache::open(Some(dir.clone()), Some(settings.clone()));
        assert_eq!(c.usage().limit_mb, 0);
        assert!(!c.enabled(), "off until the listener turns it on");
        c.set_limit_mb(16384);
        assert_eq!(c.usage().limit_mb, MAX_LIMIT_MB);
        // A bigger limit saved by an older version is cut to the cap too.
        std::fs::write(&settings, br#"{"limit_mb":16384}"#).unwrap();
        let again = AudioCache::open(Some(dir), Some(settings));
        assert_eq!(again.usage().limit_mb, MAX_LIMIT_MB);
    }

    #[test]
    fn songs_kept_by_an_older_version_are_renamed_and_keep_their_loudness() {
        let dir = scratch("rename");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aaaaaaaaaaa.webm"), b"webm").unwrap();
        std::fs::write(dir.join("aaaaaaaaaaa.m4a"), b"m4a").unwrap();
        std::fs::write(dir.join("aaaaaaaaaaa.loud"), "1.25").unwrap();
        std::fs::write(dir.join("notes.txt"), b"not ours").unwrap();
        let c = cache(&dir, 100);
        let (path, ext) = c.lookup(A).expect("found under its new name");
        assert_eq!(ext, "webm");
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{}.webm", stem(A).unwrap())
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"webm");
        assert_eq!(AudioCache::loudness(&path), Some(1.25));
        let m4a = dir.join(format!("{}.m4a", stem(A).unwrap()));
        assert_eq!(
            AudioCache::loudness(&m4a),
            Some(1.25),
            "each file has its own copy"
        );
        assert!(!dir.join("aaaaaaaaaaa.loud").exists());
        assert!(
            dir.join("notes.txt").exists(),
            "what is not ours is left alone"
        );
        assert_eq!(c.usage().songs, 2);
        // Opening it again changes nothing.
        let again = cache(&dir, 100);
        assert_eq!(again.usage().songs, 2);
        assert_eq!(again.lookup(A).unwrap().0, path);
    }

    #[test]
    fn two_videos_whose_ids_differ_only_in_case_are_kept_apart() {
        let dir = scratch("case");
        let c = cache(&dir, 100);
        c.store("yt:abcdefghijK", "webm", &[Arc::new(b"upper".to_vec())]);
        c.store("yt:abcdefghijk", "webm", &[Arc::new(b"lower".to_vec())]);
        let read = |key: &str| std::fs::read(c.lookup(key).unwrap().0).unwrap();
        assert_eq!(read("yt:abcdefghijK"), b"upper");
        assert_eq!(read("yt:abcdefghijk"), b"lower");
    }

    #[test]
    fn the_songs_of_lists_kept_offline_go_last_and_stay_when_played_songs_are_removed() {
        let dir = scratch("protected");
        let c = cache(&dir, 3);
        let mib = usize::try_from(MIB).unwrap();
        c.protect([A]);
        c.store(A, "webm", &chunks(mib));
        std::thread::sleep(std::time::Duration::from_millis(30));
        c.store(B, "webm", &chunks(mib));
        assert_eq!(
            c.room_for_protected(),
            2 * MIB,
            "B makes way, so it takes no room"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
        c.store(C, "webm", &chunks(mib + mib / 2));
        assert!(c.kept_len(A).is_some(), "A is the oldest but kept offline");
        assert!(c.kept_len(B).is_none(), "B went instead");
        assert!(c.kept_len(C).is_some());
        c.clear_played();
        assert!(
            c.kept_len(A).is_some(),
            "removing played songs leaves the kept lists"
        );
        assert!(c.kept_len(C).is_none());
        // A lower limit that the kept list alone does not fit in takes from it too.
        c.store(B, "webm", &chunks(mib));
        c.protect([A, B]);
        c.set_limit_mb(1);
        assert_eq!(c.usage().songs, 1);
        c.set_limit_mb(0);
        assert_eq!(c.usage().songs, 0, "off removes everything");
    }

    #[test]
    fn kept_len_does_not_count_as_a_play() {
        let dir = scratch("kept-len");
        let c = cache(&dir, 3);
        let mib = usize::try_from(MIB).unwrap();
        c.store(A, "webm", &chunks(mib + mib / 2));
        std::thread::sleep(std::time::Duration::from_millis(30));
        c.store(B, "webm", &chunks(mib));
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(c.kept_len(A), Some(MIB + MIB / 2));
        c.store(C, "webm", &chunks(mib));
        assert!(c.kept_len(A).is_none(), "still the oldest-used");
    }

    #[test]
    fn without_a_folder_nothing_is_kept_and_nothing_breaks() {
        let c = Arc::new(AudioCache::open(None, None));
        assert!(!c.enabled());
        c.store(A, "webm", &chunks(100));
        assert!(c.lookup(A).is_none());
        assert!(c.hook_for(A, "webm", None).is_none());
        assert_eq!(c.usage().songs, 0);
        c.clear();
    }
}
