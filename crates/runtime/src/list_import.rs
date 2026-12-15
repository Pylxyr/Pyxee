//! Import of a song list (a CSV export, an M3U, a text list): every listed song is searched on `YouTube` Music and the
//! result that is clearly that song is kept (see `pyxee_sources::songlist`). Nothing but the search words leaves the
//! app: one songs search per listed song, a short pause apart.

use crate::dto::TrackDto;
use pyxee_sources::songlist::{self, SongList};
use pyxee_sources::{MusicSource, SearchFilter, SearchItem, SourceError};
use std::collections::HashSet;
use std::time::Duration;

/// The event that tells the window how far the matching is.
pub const IMPORT_PROGRESS_EVENT: &str = "import-progress";

/// How long the matching waits between two searches: a long list is many requests, and they are not made in a burst.
pub const PAUSE: Duration = Duration::from_millis(150);

/// What the matching of a list found.
#[derive(Debug, Default, PartialEq)]
pub struct Matched {
    pub songs: Vec<TrackDto>,
    /// Listed songs with no clear match (or whose search failed), as `Artist - Title`.
    pub missed: Vec<String>,
    pub retry: Vec<songlist::Listed>,
    /// Why the matching ended before the end of the list (`YouTube` limited the requests, or could not be reached).
    pub stopped: Option<String>,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn shown(song: &songlist::Listed) -> String {
    if song.artist.is_empty() {
        song.title.clone()
    } else {
        format!("{} - {}", song.artist, song.title)
    }
}

/// Looks every song of `list` up, in order. A song several listed entries match is kept once. A search that fails for
/// one song only misses that song; one that says `YouTube` is limiting requests or unreachable ends the matching, since
/// the rest would only fail the same way (what was matched so far is kept). `progress(done, total)` is called after
/// each song.
pub fn match_songs(
    source: &dyn MusicSource,
    list: &SongList,
    pause: Duration,
    progress: impl FnMut(u32, u32),
) -> Matched {
    match_until(source, list, pause, progress, || false)
}

pub fn match_until(
    source: &dyn MusicSource,
    list: &SongList,
    pause: Duration,
    mut progress: impl FnMut(u32, u32),
    cancelled: impl Fn() -> bool,
) -> Matched {
    let total = count(list.songs.len());
    let mut out = Matched::default();
    let mut kept = HashSet::new();
    for (i, song) in list.songs.iter().enumerate() {
        if i > 0 && !pause.is_zero() {
            std::thread::sleep(pause);
        }
        if cancelled() {
            out.stopped = Some("Cancelled".into());
            out.retry.extend_from_slice(&list.songs[i..]);
            break;
        }
        match source.search(&songlist::query(song), SearchFilter::Songs) {
            Ok(items) => {
                let tracks: Vec<_> = items
                    .into_iter()
                    .filter_map(|item| match item {
                        SearchItem::Track(t) => Some(t),
                        _ => None,
                    })
                    .collect();
                if let Some(t) = songlist::best_match(song, &tracks) {
                    if kept.insert(t.key.clone()) {
                        out.songs.push(TrackDto::from(t));
                    }
                } else {
                    out.retry.push(song.clone());
                    out.missed.push(shown(song));
                }
            }
            Err(e @ (SourceError::RateLimited | SourceError::Offline | SourceError::Forbidden)) => {
                out.retry.extend_from_slice(&list.songs[i..]);
                out.stopped = Some(e.to_string());
                progress(count(i), total);
                break;
            }
            Err(e) => {
                out.retry.push(song.clone());
                log::info!("list import: no search for one song ({e})");
                out.missed.push(shown(song));
            }
        }
        progress(count(i + 1), total);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyxee_sources::songlist::Listed;
    use pyxee_sources::{StreamInfo, TrackInfo};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Answers each query with what was prepared for it, and fails the rest the way `fail` says.
    struct Fake {
        answers: HashMap<String, Vec<TrackInfo>>,
        asked: Mutex<Vec<String>>,
        fail_at: Option<(usize, SourceError)>,
    }

    impl MusicSource for Fake {
        fn search(&self, q: &str, f: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
            assert_eq!(f, SearchFilter::Songs);
            let mut asked = self.asked.lock().unwrap();
            let n = asked.len();
            asked.push(q.to_string());
            drop(asked);
            if let Some((at, e)) = &self.fail_at
                && *at == n
            {
                return Err(e.clone());
            }
            Ok(self
                .answers
                .get(q)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(SearchItem::Track)
                .collect())
        }
        fn resolve_stream(&self, _key: &str) -> Result<StreamInfo, SourceError> {
            Err(SourceError::Unsupported("x".into()))
        }
        fn related(&self, _k: &str, _c: usize) -> Result<Vec<TrackInfo>, SourceError> {
            Ok(Vec::new())
        }
        fn suggest(&self, _p: &str) -> Result<Vec<String>, SourceError> {
            Ok(Vec::new())
        }
        fn supported_filters(&self) -> Vec<SearchFilter> {
            Vec::new()
        }
    }

    fn track(key: &str, artist: &str, title: &str) -> TrackInfo {
        TrackInfo {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            duration_ms: None,
            thumbnail: None,
            album: None,
        }
    }

    fn list(songs: &[(&str, &str)]) -> SongList {
        SongList {
            songs: songs
                .iter()
                .map(|(a, t)| Listed {
                    title: (*t).into(),
                    artist: (*a).into(),
                    duration_ms: None,
                })
                .collect(),
            ..SongList::default()
        }
    }

    fn fake(answers: Vec<(&str, Vec<TrackInfo>)>, fail_at: Option<(usize, SourceError)>) -> Fake {
        Fake {
            answers: answers
                .into_iter()
                .map(|(q, a)| (q.to_string(), a))
                .collect(),
            asked: Mutex::new(Vec::new()),
            fail_at,
        }
    }

    #[test]
    fn matched_songs_are_kept_in_order_and_the_rest_is_named() {
        let src = fake(
            vec![
                (
                    "Lowtide Neon Harbor",
                    vec![track("yt:a", "Lowtide", "Neon Harbor")],
                ),
                (
                    "Night Shift Dusk",
                    vec![track("yt:x", "Other Band", "Dusk")],
                ),
                (
                    "Paper Planes",
                    vec![track("yt:c", "M.I.A.", "Paper Planes")],
                ),
            ],
            None,
        );
        let l = list(&[
            ("Lowtide", "Neon Harbor"),
            ("Night Shift", "Dusk"),
            ("", "Paper Planes"),
        ]);
        let mut seen = Vec::new();
        let m = match_songs(&src, &l, Duration::ZERO, |d, t| seen.push((d, t)));
        let keys: Vec<_> = m.songs.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["yt:a", "yt:c"]);
        assert_eq!(m.missed, ["Night Shift - Dusk"]);
        assert_eq!(m.stopped, None);
        assert_eq!(seen, [(1, 3), (2, 3), (3, 3)]);
    }

    #[test]
    fn two_entries_that_are_the_same_song_make_it_once() {
        let r = vec![track("yt:a", "Lowtide", "Neon Harbor")];
        let src = fake(
            vec![
                ("Lowtide Neon Harbor", r.clone()),
                ("Lowtide Neon Harbor (live)", r),
            ],
            None,
        );
        let l = list(&[
            ("Lowtide", "Neon Harbor"),
            ("Lowtide", "Neon Harbor (live)"),
        ]);
        let m = match_songs(&src, &l, Duration::ZERO, |_, _| {});
        assert_eq!(m.songs.len(), 1);
        assert_eq!(m.missed.len(), 0);
    }

    #[test]
    fn cancelling_keeps_matches_and_retry_searches_only_the_remaining_rows() {
        let src = fake(
            vec![("Alpha One", vec![track("yt:1", "Alpha", "One")])],
            None,
        );
        let l = list(&[("Alpha", "One"), ("Beta", "Two")]);
        let stopped = std::cell::Cell::new(false);
        let m = match_until(
            &src,
            &l,
            Duration::ZERO,
            |_, _| stopped.set(true),
            || stopped.get(),
        );
        assert_eq!(m.songs.len(), 1);
        assert_eq!(src.asked.lock().unwrap().len(), 1);
        assert_eq!(m.retry, l.songs[1..]);
        let retry = SongList {
            songs: m.retry,
            ..SongList::default()
        };
        let _ = match_songs(&src, &retry, Duration::ZERO, |_, _| {});
        assert_eq!(
            src.asked.lock().unwrap().as_slice(),
            ["Alpha One", "Beta Two"]
        );
    }

    #[test]
    fn a_limit_ends_the_matching_and_keeps_what_was_found() {
        let src = fake(
            vec![("Alpha One", vec![track("yt:1", "Alpha", "One")])],
            Some((1, SourceError::RateLimited)),
        );
        let l = list(&[("Alpha", "One"), ("Beta", "Two"), ("Gamma", "Three")]);
        let mut seen = Vec::new();
        let m = match_songs(&src, &l, Duration::ZERO, |d, t| seen.push((d, t)));
        assert_eq!(m.songs.len(), 1);
        assert!(m.stopped.as_deref().unwrap().contains("limiting"));
        assert_eq!(
            src.asked.lock().unwrap().len(),
            2,
            "the third song was not asked"
        );
        assert_eq!(seen, [(1, 3), (1, 3)]);
    }

    #[test]
    fn a_failure_for_one_song_only_misses_that_song() {
        let src = fake(
            vec![("Gamma Three", vec![track("yt:3", "Gamma", "Three")])],
            Some((0, SourceError::Failed("boom".into()))),
        );
        let l = list(&[("Alpha", "One"), ("Gamma", "Three")]);
        let m = match_songs(&src, &l, Duration::ZERO, |_, _| {});
        assert_eq!(m.missed, ["Alpha - One"]);
        assert_eq!(m.songs.len(), 1);
        assert_eq!(m.stopped, None);
    }
}
