//! Pages kept for a while in memory (an artist's page, the charts), so opening one again is instant and asks
//! `YouTube` nothing, and a page seen earlier still opens while `YouTube` cannot be reached.
//!
//! A page is fresh for `fresh` after it was fetched: it is used as it is. After that it is fetched again; only when
//! that fails because `YouTube` cannot be reached or is limiting requests is the older copy used, up to `keep` after it
//! was fetched. Nothing is written to disk.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

pub struct PageCache<V> {
    fresh: Duration,
    keep: Duration,
    max: usize,
    pages: Mutex<HashMap<String, (Instant, V)>>,
}

impl<V: Clone> PageCache<V> {
    #[must_use]
    pub fn new(fresh: Duration, keep: Duration, max: usize) -> Self {
        Self {
            fresh,
            keep: keep.max(fresh),
            max: max.max(1),
            pages: Mutex::new(HashMap::new()),
        }
    }

    /// The page, if it was fetched less than `fresh` ago.
    pub fn fresh(&self, key: &str) -> Option<V> {
        self.fresh_at(key, Instant::now())
    }

    /// The page, if it was fetched less than `keep` ago (what is shown when fetching it again failed).
    pub fn stale(&self, key: &str) -> Option<V> {
        self.stale_at(key, Instant::now())
    }

    pub fn store(&self, key: &str, page: V) {
        self.store_at(key, page, Instant::now());
    }

    fn fresh_at(&self, key: &str, now: Instant) -> Option<V> {
        self.within(key, now, self.fresh)
    }

    fn stale_at(&self, key: &str, now: Instant) -> Option<V> {
        self.within(key, now, self.keep)
    }

    fn within(&self, key: &str, now: Instant, age: Duration) -> Option<V> {
        let pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        pages
            .get(key)
            .filter(|(at, _)| now.saturating_duration_since(*at) < age)
            .map(|(_, page)| page.clone())
    }

    fn store_at(&self, key: &str, page: V, now: Instant) {
        let mut pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        pages.retain(|_, (at, _)| now.saturating_duration_since(*at) < self.keep);
        if !pages.contains_key(key) && pages.len() >= self.max {
            let oldest = pages
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                pages.remove(&k);
            }
        }
        pages.insert(key.to_string(), (now, page));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_mins(1);

    #[test]
    fn a_page_is_fresh_for_a_while_and_kept_longer_for_when_youtube_cannot_be_reached() {
        let c = PageCache::new(MIN * 30, MIN * 60 * 24, 4);
        let t = Instant::now();
        c.store_at("UCa", 1, t);
        assert_eq!(c.fresh_at("UCa", t + MIN * 29), Some(1));
        assert_eq!(c.fresh_at("UCa", t + MIN * 30), None);
        assert_eq!(c.stale_at("UCa", t + MIN * 30), Some(1));
        assert_eq!(c.stale_at("UCa", t + MIN * 60 * 24), None);
        assert_eq!(c.fresh_at("UCb", t), None);
    }

    #[test]
    fn a_new_copy_replaces_the_old_one_and_the_oldest_page_makes_room() {
        let c = PageCache::new(MIN, MIN * 10, 2);
        let t = Instant::now();
        c.store_at("a", 1, t);
        c.store_at("b", 2, t + MIN);
        c.store_at("a", 3, t + MIN * 2);
        assert_eq!(
            c.fresh_at("a", t + MIN * 2),
            Some(3),
            "replaced, not a third page"
        );
        assert_eq!(c.stale_at("b", t + MIN * 2), Some(2));
        c.store_at("c", 4, t + MIN * 3);
        assert_eq!(c.stale_at("b", t + MIN * 3), None, "the oldest made room");
        assert_eq!(c.stale_at("a", t + MIN * 3), Some(3));
    }

    #[test]
    fn pages_past_keeping_are_dropped_when_another_is_stored() {
        let c = PageCache::new(MIN, MIN * 2, 8);
        let t = Instant::now();
        c.store_at("a", 1, t);
        c.store_at("b", 2, t + MIN * 3);
        assert_eq!(c.pages.lock().unwrap().len(), 1);
    }
}
