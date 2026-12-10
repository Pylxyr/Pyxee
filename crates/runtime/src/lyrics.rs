//! Lyrics for the playing song, shared by every platform: a song's own `.lrc` file beside it, then the answers kept
//! for this session, then those kept on disk with the offline songs, and last LRCLIB, which is left alone for a while
//! after it refuses the app so flipping through songs cannot hammer a block.

use crate::dto::LyricsDto;
use crate::state::AppState;
use pyxee_lyrics::{Cooldown, LRCLIB, Lyrics, Query, fetch};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// How many answers are kept for the session before the memory is cleared.
const CACHE_MAX: usize = 64;

/// What is remembered between lookups.
pub struct LyricsMemory {
    cache: Mutex<HashMap<String, Lyrics>>,
    cooldown: Mutex<Cooldown>,
    clock: Instant,
}

impl Default for LyricsMemory {
    fn default() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            cooldown: Mutex::new(Cooldown::default()),
            clock: Instant::now(),
        }
    }
}

impl LyricsMemory {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.clock.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn remember(&self, key: String, lyrics: &Lyrics) {
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE_MAX {
                cache.clear();
            }
            cache.insert(key, lyrics.clone());
        }
    }
}

/// The lyrics of one song. Blocks on the network: call it off the UI thread.
pub fn lookup(
    state: &AppState,
    key: &str,
    title: &str,
    artist: &str,
    duration_ms: Option<u64>,
) -> LyricsDto {
    let memory = &state.lyrics;
    // A song on this device may have its own lyrics file beside it (`Song.lrc`): that is the listener's own copy, so
    // it comes first, needs no network and is read again each time (it may be edited while Pyxee runs).
    if let Some(pyxee_sources::key::TrackKey::File(path)) = pyxee_sources::key::parse(key)
        && let Some(text) = pyxee_sources::local::read_lyrics_file(std::path::Path::new(&path))
    {
        return pyxee_lyrics::from_text(&text).into();
    }
    if let Some(hit) = memory.cache.lock().ok().and_then(|c| c.get(key).cloned()) {
        return hit.into();
    }
    let kept = &state.audio_cache;
    if kept.enabled()
        && let Some(hit) = kept.lyrics_lookup(key)
    {
        memory.remember(key.to_string(), &hit);
        return hit.into();
    }
    let waiting = memory
        .cooldown
        .lock()
        .ok()
        .and_then(|c| c.remaining_secs(memory.now_ms()));
    if let Some(secs) = waiting {
        return LyricsDto::Error {
            message: format!(
                "the lyrics service asked the app to wait, try again in about {secs} s"
            ),
        };
    }
    match fetch(LRCLIB, &Query::new(title, artist, duration_ms)) {
        Ok(lyrics) => {
            memory.remember(key.to_string(), &lyrics);
            if kept.enabled() {
                kept.lyrics_keep(key, &lyrics);
            }
            lyrics.into()
        }
        Err(e) => {
            log::info!("lyrics lookup failed: {e}");
            if let Ok(mut c) = memory.cooldown.lock() {
                c.record(&e, memory.now_ms());
            }
            LyricsDto::Error {
                message: e.to_string(),
            }
        }
    }
}
