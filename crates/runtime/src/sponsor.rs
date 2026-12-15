//! What the engine knows about `SponsorBlock`: whether it is on, which categories and server, and the ranges found for
//! the songs it has been told about. The lookups run on their own threads, so nothing about a song waits for the
//! network; a song whose ranges arrive late is simply stepped over from then on.

use pyxee_sources::SourceError;
use pyxee_sources::sponsorblock::{self, Segment};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Songs whose ranges are kept: enough for a long queue and the songs just played.
const KEEP: usize = 96;
/// After a failed lookup the same song is not asked for again for this long, and after the server said to slow down
/// no song is (a rate limit is not hammered).
const RETRY_AFTER: Duration = Duration::from_secs(60);

type Fetcher =
    dyn Fn(&str, &str, &[String], Option<u64>) -> Result<Vec<Segment>, SourceError> + Send + Sync;

enum Slot {
    Loading,
    Ready(Arc<[Segment]>),
    Failed(Instant),
}

#[derive(Default)]
struct Config {
    categories: Vec<String>,
    api: String,
}

struct Inner {
    on: AtomicBool,
    /// Bumped by every change of the settings, so the engine can ask again for the song that plays and a lookup that
    /// was started under older settings is dropped when it arrives.
    version: AtomicU64,
    config: Mutex<Config>,
    slots: Mutex<(HashMap<String, Slot>, VecDeque<String>)>,
    /// Until when nothing is asked, after the server answered that requests are coming too fast.
    cooling: Mutex<Option<Instant>>,
    fetch: Box<Fetcher>,
}

/// Cheap to clone; every clone is the same state.
#[derive(Clone)]
pub struct SponsorBlock {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for SponsorBlock {
    fn default() -> Self {
        Self::with_fetcher(Box::new(|api, id, cats, len| {
            sponsorblock::fetch(api, id, cats, len)
        }))
    }
}

impl SponsorBlock {
    fn with_fetcher(fetch: Box<Fetcher>) -> Self {
        Self {
            inner: Arc::new(Inner {
                on: AtomicBool::new(false),
                version: AtomicU64::new(0),
                config: Mutex::new(Config::default()),
                slots: Mutex::new((HashMap::new(), VecDeque::new())),
                cooling: Mutex::new(None),
                fetch,
            }),
        }
    }

    /// Takes the settings as saved: the categories are cleaned up and an unusable server address is the public one.
    /// A change of what is asked forgets the ranges found so far.
    pub fn configure(&self, enabled: bool, categories: &[String], api_url: &str) {
        let categories = sponsorblock::sanitize_categories(categories);
        let api = sponsorblock::normalize_api_url(api_url)
            .unwrap_or_else(|| sponsorblock::DEFAULT_API.to_string());
        let changed = {
            let mut c = lock(&self.inner.config);
            let changed = c.categories != categories || c.api != api;
            c.categories = categories;
            c.api = api;
            changed
        };
        if changed {
            let mut s = lock(&self.inner.slots);
            s.0.clear();
            s.1.clear();
        }
        let was = self.inner.on.swap(enabled, Ordering::SeqCst);
        if changed || was != enabled {
            self.inner.version.fetch_add(1, Ordering::SeqCst);
        }
    }

    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::SeqCst)
    }

    fn enabled(&self) -> bool {
        self.inner.on.load(Ordering::SeqCst) && !lock(&self.inner.config).categories.is_empty()
    }

    /// Starts the lookup for the song `key` unless it is off, not a `YouTube` song, already known or being looked up,
    /// failed less than a minute ago, or the server asked for a pause. Cheap when there is nothing to do: the engine
    /// calls it for the song that plays on every poll, so a lookup that failed is tried again by itself.
    pub fn want(&self, key: &str, length_ms: Option<u64>) {
        let Some(id) = sponsorblock::video_id_of(key) else {
            return;
        };
        if !self.enabled() {
            return;
        }
        if lock(&self.inner.cooling).is_some_and(|until| Instant::now() < until) {
            return;
        }
        {
            let mut s = lock(&self.inner.slots);
            match s.0.get(key) {
                Some(Slot::Loading | Slot::Ready(_)) => return,
                Some(Slot::Failed(at)) if at.elapsed() < RETRY_AFTER => return,
                _ => {}
            }
            if s.0.insert(key.to_string(), Slot::Loading).is_none() {
                s.1.push_back(key.to_string());
                while s.1.len() > KEEP {
                    if let Some(old) = s.1.pop_front() {
                        s.0.remove(&old);
                    }
                }
            }
        }
        let (this, key, id) = (self.clone(), key.to_string(), id.to_string());
        let version = self.version();
        let (categories, api) = {
            let c = lock(&self.inner.config);
            (c.categories.clone(), c.api.clone())
        };
        let spawned = std::thread::Builder::new()
            .name("pyxee-sponsor".into())
            .spawn(move || {
                let found = (this.inner.fetch)(&api, &id, &categories, length_ms);
                if this.version() != version {
                    return; // asked under settings that have since changed
                }
                let mut s = lock(&this.inner.slots);
                match found {
                    Ok(list) => {
                        if !list.is_empty() {
                            log::info!(
                                "sponsorblock: {} range(s) to step over in {key}",
                                list.len()
                            );
                        }
                        s.0.insert(key, Slot::Ready(list.into()));
                    }
                    Err(e) => {
                        log::info!("sponsorblock: no ranges for {key} ({e})");
                        if e == SourceError::RateLimited {
                            *lock(&this.inner.cooling) = Some(Instant::now() + RETRY_AFTER);
                        }
                        s.0.insert(key, Slot::Failed(Instant::now()));
                    }
                }
            });
        if let Err(e) = spawned {
            log::warn!("sponsorblock: could not start a lookup: {e}");
        }
    }

    /// The ranges to step over in `key`: none while it is off, not yet found, or there are none.
    pub fn segments(&self, key: &str) -> Option<Arc<[Segment]>> {
        if !self.enabled() {
            return None;
        }
        match lock(&self.inner.slots).0.get(key) {
            Some(Slot::Ready(list)) if !list.is_empty() => Some(Arc::clone(list)),
            _ => None,
        }
    }

    /// For the engine's tests: the ranges of a song, as if found.
    #[cfg(test)]
    pub fn preload(&self, key: &str, list: Vec<Segment>) {
        lock(&self.inner.slots)
            .0
            .insert(key.to_string(), Slot::Ready(list.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const KEY: &str = "yt:dQw4w9WgXcQ";

    fn seg(a: u64, b: u64) -> Segment {
        Segment {
            start_ms: a,
            end_ms: b,
        }
    }

    fn counting(result: Result<Vec<Segment>, SourceError>) -> (SponsorBlock, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let sb = SponsorBlock::with_fetcher(Box::new(move |_, _, _, _| {
            c.fetch_add(1, Ordering::SeqCst);
            result.clone()
        }));
        (sb, calls)
    }

    fn wait_for(sb: &SponsorBlock, key: &str) -> Option<Arc<[Segment]>> {
        for _ in 0..200 {
            if let Some(s) = sb.segments(key) {
                return Some(s);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn cats() -> Vec<String> {
        vec!["sponsor".to_string()]
    }

    #[test]
    fn nothing_is_asked_while_it_is_off_or_for_a_song_that_is_not_on_youtube() {
        let (sb, calls) = counting(Ok(vec![seg(1, 2)]));
        sb.want(KEY, None);
        sb.configure(true, &cats(), "");
        sb.want("file:C:/a.mp3", None);
        sb.want("yt:short", None);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        sb.configure(true, &[], "");
        sb.want(KEY, None);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "no category is nothing to ask"
        );
    }

    #[test]
    fn a_song_is_asked_once_and_its_ranges_are_kept() {
        let (sb, calls) = counting(Ok(vec![seg(1_000, 2_000)]));
        sb.configure(true, &cats(), "");
        sb.want(KEY, Some(200_000));
        sb.want(KEY, Some(200_000));
        assert_eq!(
            wait_for(&sb, KEY).as_deref(),
            Some(&[seg(1_000, 2_000)][..])
        );
        sb.want(KEY, None);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // Turned off, nothing is stepped over; on again, what was found is still there.
        sb.configure(false, &cats(), "");
        assert!(sb.segments(KEY).is_none());
        sb.configure(true, &cats(), "");
        assert!(sb.segments(KEY).is_some());
    }

    #[test]
    fn changing_what_is_asked_forgets_the_ranges_and_asks_again() {
        let (sb, calls) = counting(Ok(vec![seg(1_000, 2_000)]));
        sb.configure(true, &cats(), "");
        let v = sb.version();
        sb.want(KEY, None);
        wait_for(&sb, KEY).unwrap();
        sb.configure(true, &cats(), "https://sb.example.org");
        assert!(sb.version() > v);
        assert!(sb.segments(KEY).is_none());
        sb.want(KEY, None);
        wait_for(&sb, KEY).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        // The same settings again change nothing.
        let v = sb.version();
        sb.configure(true, &cats(), "https://sb.example.org");
        assert_eq!(sb.version(), v);
    }

    #[test]
    fn a_failed_lookup_is_not_repeated_at_once_and_a_song_without_ranges_has_none() {
        let (sb, calls) = counting(Err(SourceError::Offline));
        sb.configure(true, &cats(), "");
        sb.want(KEY, None);
        std::thread::sleep(Duration::from_millis(100));
        sb.want(KEY, None);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(sb.segments(KEY).is_none());

        let (sb, _) = counting(Ok(Vec::new()));
        sb.configure(true, &cats(), "");
        sb.want(KEY, None);
        std::thread::sleep(Duration::from_millis(100));
        assert!(sb.segments(KEY).is_none());
    }

    #[test]
    fn a_lookup_that_failed_a_while_ago_is_tried_again() {
        let (sb, calls) = counting(Ok(vec![seg(1_000, 2_000)]));
        sb.configure(true, &cats(), "");
        let long_ago = Instant::now()
            .checked_sub(RETRY_AFTER + Duration::from_secs(1))
            .unwrap();
        lock(&sb.inner.slots)
            .0
            .insert(KEY.to_string(), Slot::Failed(long_ago));
        sb.want(KEY, None);
        assert!(wait_for(&sb, KEY).is_some());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_rate_limit_holds_back_the_lookups_of_every_song_for_a_while() {
        let (sb, calls) = counting(Err(SourceError::RateLimited));
        sb.configure(true, &cats(), "");
        sb.want(KEY, None);
        for _ in 0..200 {
            if lock(&sb.inner.cooling).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        sb.want("yt:aaaaaaaaaaa", None);
        sb.want("yt:bbbbbbbbbbb", None);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "nothing else was asked");
        // Once the pause is over, songs are asked again.
        *lock(&sb.inner.cooling) = Instant::now().checked_sub(Duration::from_secs(1));
        sb.want("yt:aaaaaaaaaaa", None);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        // Any other failure pauses nothing but that song.
        let (sb, calls) = counting(Err(SourceError::Offline));
        sb.configure(true, &cats(), "");
        sb.want(KEY, None);
        std::thread::sleep(Duration::from_millis(100));
        sb.want("yt:aaaaaaaaaaa", None);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn only_the_latest_songs_are_kept() {
        let (sb, _) = counting(Ok(vec![seg(1, 2)]));
        sb.configure(true, &cats(), "");
        for i in 0..(KEEP + 5) {
            lock(&sb.inner.slots)
                .0
                .insert(format!("k{i}"), Slot::Ready(vec![seg(1, 2)].into()));
            lock(&sb.inner.slots).1.push_back(format!("k{i}"));
        }
        sb.want(KEY, None);
        wait_for(&sb, KEY).unwrap();
        let s = lock(&sb.inner.slots);
        assert!(s.0.len() <= KEEP && s.1.len() <= KEEP, "trimmed to {KEEP}");
        assert!(s.0.contains_key(KEY), "the newest is kept");
        assert!(!s.0.contains_key("k0"), "the oldest is dropped");
    }
}
