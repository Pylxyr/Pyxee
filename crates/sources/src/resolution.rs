//! Shared by the offline worker, prefetch and foreground playback of one source.
use crate::{SourceError, StreamInfo};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Flight = Arc<OnceLock<Result<(StreamInfo, Instant), SourceError>>>;

#[derive(Default)]
pub(crate) struct Resolutions {
    by_key: Mutex<HashMap<String, Flight>>,
    levels: Mutex<HashMap<String, f64>>,
    path: OnceLock<PathBuf>,
}

/// Signed addresses expire on wall time. Keep two minutes for the first range and clock skew.
#[must_use]
pub fn fresh(url: &str, age: Duration) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    fresh_at(url, age, now)
}

fn fresh_at(url: &str, age: Duration, now: u64) -> bool {
    let expiry = url.split_once('?').and_then(|(_, query)| {
        query
            .split('&')
            .find_map(|part| part.strip_prefix("expire=")?.parse::<u64>().ok())
    });
    expiry.map_or(age < Duration::from_mins(15), |end| {
        now.saturating_add(120) < end && age < Duration::from_hours(24)
    })
}

impl Resolutions {
    pub fn resolve(
        &self,
        key: &str,
        fetch: impl FnOnce() -> Result<StreamInfo, SourceError>,
    ) -> Result<StreamInfo, SourceError> {
        let slot = {
            let mut map = self.by_key.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(Ok((s, at))) = map.get(key).and_then(|v| v.get())
                && !fresh(&s.url, at.elapsed())
            {
                map.remove(key);
            }
            if map.len() >= 256
                && !map.contains_key(key)
                && let Some(old) = map
                    .iter()
                    .filter_map(|(k, v)| Some((k, v.get()?.as_ref().ok()?.1)))
                    .min_by_key(|(_, t)| *t)
                    .map(|(k, _)| k.clone())
            {
                map.remove(&old);
            }
            Arc::clone(map.entry(key.to_owned()).or_default())
        };
        // No map lock across I/O. Only callers for the same video wait.
        let result = slot.get_or_init(|| fetch().map(|s| (s, Instant::now())));
        if result.is_err() {
            let mut map = self.by_key.lock().unwrap_or_else(PoisonError::into_inner);
            if map.get(key).is_some_and(|s| Arc::ptr_eq(s, &slot)) {
                map.remove(key);
            }
        }
        result.clone().map(|(s, _)| s)
    }

    pub fn invalidate(&self, key: &str) {
        self.by_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }

    pub fn load(&self, dir: &Path) {
        let path = dir.join("stream-levels.json");
        if self.path.set(path.clone()).is_err() {
            return;
        }
        if path.metadata().is_ok_and(|m| m.len() < 256 * 1024)
            && let Ok(bytes) = std::fs::read(path)
            && let Ok(map) = serde_json::from_slice::<HashMap<String, f64>>(&bytes)
        {
            self.levels
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(
                    map.into_iter()
                        .filter(|(k, v)| k.len() == 11 && v.abs() <= 60.0)
                        .take(4096),
                );
        }
    }

    pub fn level(
        &self,
        id: &str,
        from_stream: Option<f64>,
        lookup: impl FnOnce() -> Option<f64>,
    ) -> Option<f64> {
        let cached = self
            .levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .copied();
        let value = from_stream.or(cached).or_else(lookup)?;
        if Some(value) != cached {
            let mut levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
            if levels.len() >= 4096
                && let Some(first) = levels.keys().next().cloned()
            {
                levels.remove(&first);
            }
            levels.insert(id.to_owned(), value);
            if let Some(path) = self.path.get()
                && let Ok(bytes) = serde_json::to_vec(&*levels)
            {
                let temp = path.with_extension("tmp");
                if std::fs::write(&temp, bytes).is_ok() {
                    let _ = std::fs::rename(temp, path);
                }
            }
        }
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_obeys_the_signature_and_margin() {
        assert!(fresh_at(
            "https://host/?x=y&expire=7500",
            Duration::from_mins(50),
            6000
        ));
        assert!(!fresh_at("https://host/?expire=6120", Duration::ZERO, 6000));
        assert!(!fresh_at(
            "https://host/?expire=x",
            Duration::from_mins(15),
            0
        ));
    }

    #[test]
    fn simultaneous_listeners_share_one_fetch_and_errors_are_not_sticky() {
        let pool = Resolutions::default();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    pool.resolve("a", || {
                        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        Ok(StreamInfo::default())
                    })
                    .unwrap()
                });
            }
        });
        assert_eq!(calls.into_inner(), 1);
        pool.invalidate("a");
        assert!(pool.resolve("a", || Err(SourceError::Offline)).is_err());
        assert!(pool.resolve("a", || Ok(StreamInfo::default())).is_ok());
    }

    #[test]
    fn loudness_survives_a_restart_and_main_response_wins() {
        let path = std::env::temp_dir().join(format!("pyxee-levels-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let id = "abcdefghijk";
        let a = Resolutions::default();
        a.load(&path);
        assert_eq!(a.level(id, Some(1.0), || panic!()), Some(1.0));
        let b = Resolutions::default();
        b.load(&path);
        assert_eq!(b.level(id, None, || panic!()), Some(1.0));
        assert_eq!(b.level(id, Some(2.0), || panic!()), Some(2.0));
        std::fs::remove_file(path.join("stream-levels.json")).unwrap();
        let _ = std::fs::remove_dir(path);
    }
}
