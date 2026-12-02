//! Synced lyrics: LRC parsing, "which line is current" lookup, search-term cleanup and an LRCLIB client.
//! Everything except `fetch` is pure.

mod client;
mod lrc;
mod store;

pub use client::{
    Candidate, Cooldown, LRCLIB, LyricsError, Query, fetch, from_lrclib, pick_best,
    retry_after_secs,
};
pub use lrc::{clean_artist, clean_title, current_index, current_word, from_text, parse_lrc};
pub use store::{MAX_ENTRIES, Store};

use serde::{Deserialize, Serialize};

/// One line of a synced lyric: shown from `time_ms` until the next line starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub time_ms: u64,
    /// Empty for an instrumental gap; the UI draws a note.
    pub text: String,
    /// The same text split into words with the moment each one starts, when the lyrics carry word timing
    /// (enhanced LRC, `<mm:ss.xx>` before each word). Empty otherwise. Joined, the words make `text` (spaces included).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
}

/// One word (or syllable) of a line that carries word timing, shown from `time_ms`. Its `text` keeps the space that
/// follows it, so the words joined are the line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub time_ms: u64,
    pub text: String,
}

impl Line {
    /// A line without word timing.
    #[must_use]
    pub fn plain(time_ms: u64, text: &str) -> Self {
        Self {
            time_ms,
            text: text.to_string(),
            words: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lyrics {
    /// Time-stamped lines, sorted by time.
    Synced(Vec<Line>),
    /// Words only; shown as text without following the song.
    Plain(String),
    /// The service says there are no words.
    Instrumental,
    /// Nothing found.
    None,
}
