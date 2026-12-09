//! Refreshing the covers of saved songs (Library -> Refresh covers): each saved `YouTube` song is given the cover of its
//! song version, the artist's own release as `YouTube` Music lists it (`MusicSource::song_version`). A song saved from
//! a compilation, a playlist's copy, a music video or an upload otherwise keeps the picture it was saved with.

use pyxee_core::Track;
use pyxee_sources::{MusicSource, SourceError};
use std::time::Duration;

/// The pause between two songs: one question at a time, spread out, so a large library does not look like a flood.
pub const PAUSE: Duration = Duration::from_millis(250);

/// What a refresh did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Refreshed {
    /// Songs asked about.
    pub checked: usize,
    /// The covers that changed, as (song key, new cover).
    pub updated: Vec<(String, String)>,
    /// Why it stopped before the end (`YouTube` Music asked Pyxee to slow down, or there is no network).
    pub stopped: Option<String>,
}

/// Looks up the cover of each song in `songs` and hands each new one to `save` (song key, cover; `true` when it
/// changed). A song with no song version, or whose song version has no artwork (only a still of a video), keeps its
/// cover. A rate limit or no network stops the refresh: the songs not reached keep theirs and can be refreshed later.
pub fn refresh(
    source: &dyn MusicSource,
    songs: &[Track],
    pause: Duration,
    mut save: impl FnMut(&str, &str) -> bool,
) -> Refreshed {
    let mut done = Refreshed::default();
    for (i, song) in songs.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(pause);
        }
        done.checked += 1;
        match source.song_version(&song.key, &song.title, &song.artist) {
            Ok(Some(version)) => {
                let Some(cover) = version
                    .thumbnail
                    .filter(|c| !c.is_empty() && !pyxee_core::is_video_still(c))
                else {
                    continue;
                };
                if song.thumbnail.as_deref() != Some(cover.as_str()) && save(&song.key, &cover) {
                    done.updated.push((song.key.clone(), cover));
                }
            }
            Ok(None) => {}
            Err(e @ (SourceError::RateLimited | SourceError::Offline)) => {
                done.stopped = Some(e.to_string());
                break;
            }
            Err(e) => log::info!("cover of {} not refreshed: {e}", song.key),
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyxee_sources::{SearchFilter, SearchItem, StreamInfo, TrackInfo};
    use std::collections::HashMap;
    use std::sync::Mutex;

    const ART: &str = "https://lh3.googleusercontent.com/benotnobody=w544-h544";
    const COMPILATION: &str = "https://lh3.googleusercontent.com/2000s-chill=w544-h544";

    /// Answers `song_version` from a table of key -> result, and records the keys asked.
    struct Table {
        answers: HashMap<String, Result<Option<TrackInfo>, SourceError>>,
        asked: Mutex<Vec<String>>,
    }

    impl MusicSource for Table {
        fn search(&self, _: &str, _: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
            Ok(Vec::new())
        }
        fn resolve_stream(&self, _: &str) -> Result<StreamInfo, SourceError> {
            Err(SourceError::Unsupported("test".into()))
        }
        fn related(&self, _: &str, _: usize) -> Result<Vec<TrackInfo>, SourceError> {
            Ok(Vec::new())
        }
        fn suggest(&self, _: &str) -> Result<Vec<String>, SourceError> {
            Ok(Vec::new())
        }
        fn supported_filters(&self) -> Vec<SearchFilter> {
            Vec::new()
        }
        fn song_version(
            &self,
            key: &str,
            _: &str,
            _: &str,
        ) -> Result<Option<TrackInfo>, SourceError> {
            self.asked.lock().unwrap().push(key.to_string());
            self.answers.get(key).cloned().unwrap_or(Ok(None))
        }
    }

    fn version(key: &str, cover: Option<&str>) -> TrackInfo {
        TrackInfo {
            key: key.into(),
            title: "A Thousand Miles".into(),
            artist: "Vanessa Carlton".into(),
            duration_ms: None,
            thumbnail: cover.map(str::to_string),
        }
    }

    fn saved(key: &str, cover: &str) -> Track {
        let mut t = Track::new(key, "A Thousand Miles", "Vanessa Carlton");
        t.thumbnail = Some(cover.into());
        t
    }

    #[test]
    fn each_song_gets_its_artists_cover_and_only_changes_are_saved() {
        let source = Table {
            answers: HashMap::from([
                (
                    "yt:compilation".into(),
                    Ok(Some(version("yt:album00001", Some(ART)))),
                ),
                (
                    "yt:alreadyok1".into(),
                    Ok(Some(version("yt:alreadyok1", Some(ART)))),
                ),
                ("yt:liveonly01".into(), Ok(None)),
                (
                    "yt:stillonly1".into(),
                    Ok(Some(version(
                        "yt:stillonly1",
                        Some("https://i.ytimg.com/vi/x/hqdefault.jpg"),
                    ))),
                ),
                (
                    "yt:broken0001".into(),
                    Err(SourceError::Parse("odd answer".into())),
                ),
            ]),
            asked: Mutex::new(Vec::new()),
        };
        let songs = [
            saved("yt:compilation", COMPILATION),
            saved("yt:alreadyok1", ART),
            saved("yt:liveonly01", COMPILATION),
            saved("yt:stillonly1", COMPILATION),
            saved("yt:broken0001", COMPILATION),
        ];
        let mut saves = Vec::new();
        let done = refresh(&source, &songs, Duration::ZERO, |k, c| {
            saves.push((k.to_string(), c.to_string()));
            true
        });
        assert_eq!(done.checked, 5, "one failure does not stop the rest");
        assert_eq!(
            done.updated,
            [("yt:compilation".to_string(), ART.to_string())]
        );
        assert_eq!(saves, done.updated);
        assert_eq!(done.stopped, None);
    }

    #[test]
    fn a_rate_limit_stops_the_refresh_and_the_rest_keep_their_covers() {
        let source = Table {
            answers: HashMap::from([
                (
                    "yt:first00001".into(),
                    Ok(Some(version("yt:first00001", Some(ART)))),
                ),
                ("yt:limited001".into(), Err(SourceError::RateLimited)),
            ]),
            asked: Mutex::new(Vec::new()),
        };
        let songs = [
            saved("yt:first00001", COMPILATION),
            saved("yt:limited001", COMPILATION),
            saved("yt:notreached", COMPILATION),
        ];
        let done = refresh(&source, &songs, Duration::ZERO, |_, _| true);
        assert_eq!(done.checked, 2);
        assert_eq!(done.updated.len(), 1);
        assert!(done.stopped.is_some());
        assert_eq!(
            *source.asked.lock().unwrap(),
            ["yt:first00001", "yt:limited001"]
        );
    }

    #[test]
    fn a_cover_the_library_did_not_take_is_not_reported() {
        let source = Table {
            answers: HashMap::from([(
                "yt:gone000001".into(),
                Ok(Some(version("yt:x", Some(ART)))),
            )]),
            asked: Mutex::new(Vec::new()),
        };
        let done = refresh(
            &source,
            &[saved("yt:gone000001", COMPILATION)],
            Duration::ZERO,
            |_, _| false,
        );
        assert_eq!(done.updated, Vec::<(String, String)>::new());
    }
}
