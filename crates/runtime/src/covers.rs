//! Refreshing the covers of saved songs (Library -> Refresh covers): each saved `YouTube` song is given the cover of its
//! song version, the artist's own release as `YouTube` Music lists it (`MusicSource::song_version`). A song saved from
//! a compilation, a playlist's copy, a music video or an upload otherwise keeps the picture it was saved with.
//!
//! The same answer names the release the song is on, so the same pass gives each song its album (for Library's
//! Albums): a song saved before albums were kept learns it here, without a request of its own.

use pyxee_core::{Album, Track};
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
    /// The albums that changed, as (song key, album).
    pub albums: Vec<(String, Album)>,
    /// Why it stopped before the end (`YouTube` Music asked Pyxee to slow down, or there is no network).
    pub stopped: Option<String>,
}

/// Looks up the cover of each song in `songs` and hands each new one to `save` (song key, cover; `true` when it
/// changed), and each new album to `save_album` likewise. A song with no song version, or whose song version has no
/// artwork (only a still of a video), keeps its cover; one whose song version names no album keeps its album. A rate
/// limit or no network stops the refresh: the songs not reached keep theirs and can be refreshed later. `progress` hears
/// how many songs have been checked of all: none at the start, then after each song.
pub fn refresh(
    source: &dyn MusicSource,
    songs: &[Track],
    pause: Duration,
    mut save: impl FnMut(&str, &str) -> bool,
    mut save_album: impl FnMut(&str, &Album) -> bool,
    mut progress: impl FnMut(u32, u32),
) -> Refreshed {
    let mut done = Refreshed::default();
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let total = count(songs.len());
    progress(0, total);
    for (i, song) in songs.iter().enumerate() {
        if i > 0 {
            progress(count(done.checked), total);
            std::thread::sleep(pause);
        }
        done.checked += 1;
        match source.song_version(&song.key, &song.title, &song.artist) {
            Ok(Some(version)) => {
                if let Some(album) = version
                    .album
                    .as_ref()
                    .filter(|a| !a.title.trim().is_empty())
                    .map(|a| Album {
                        title: a.title.trim().to_string(),
                        id: a.id.clone(),
                    })
                    && song.album.as_ref() != Some(&album)
                    && save_album(&song.key, &album)
                {
                    done.albums.push((song.key.clone(), album));
                }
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
    if done.stopped.is_none() {
        progress(count(done.checked), total);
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
            album: None,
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
        let mut steps = Vec::new();
        let done = refresh(
            &source,
            &songs,
            Duration::ZERO,
            |k, c| {
                saves.push((k.to_string(), c.to_string()));
                true
            },
            |_, _| false,
            |done, total| steps.push((done, total)),
        );
        assert_eq!(done.checked, 5, "one failure does not stop the rest");
        assert_eq!(
            steps,
            [(0, 5), (1, 5), (2, 5), (3, 5), (4, 5), (5, 5)],
            "the window hears of every song checked, from none to all"
        );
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
        let done = refresh(
            &source,
            &songs,
            Duration::ZERO,
            |_, _| true,
            |_, _| false,
            |_, _| {},
        );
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
            |_, _| false,
            |_, _| {},
        );
        assert_eq!(done.updated, Vec::<(String, String)>::new());
    }

    #[test]
    fn each_song_learns_the_album_its_song_version_names_once() {
        let on = |title: &str, id: &str| pyxee_sources::TrackAlbum {
            title: title.into(),
            id: Some(id.into()),
        };
        let with_album = |key: &str, album: pyxee_sources::TrackAlbum| TrackInfo {
            album: Some(album),
            ..version(key, Some(ART))
        };
        let source = Table {
            answers: HashMap::from([
                (
                    "yt:noalbum0001".into(),
                    Ok(Some(with_album(
                        "yt:noalbum0001",
                        on("Be Not Nobody", "MPREb_bnn"),
                    ))),
                ),
                (
                    "yt:knownalbum1".into(),
                    Ok(Some(with_album(
                        "yt:knownalbum1",
                        on("Be Not Nobody", "MPREb_bnn"),
                    ))),
                ),
                (
                    "yt:videoonly01".into(),
                    Ok(Some(version("yt:videoonly01", Some(ART)))),
                ),
            ]),
            asked: Mutex::new(Vec::new()),
        };
        let mut known = saved("yt:knownalbum1", ART);
        known.album = Some(Album {
            title: "Be Not Nobody".into(),
            id: Some("MPREb_bnn".into()),
        });
        let songs = [
            saved("yt:noalbum0001", ART),
            known,
            saved("yt:videoonly01", ART),
        ];
        let mut stored = Vec::new();
        let done = refresh(
            &source,
            &songs,
            Duration::ZERO,
            |_, _| true,
            |k, a| {
                stored.push((k.to_string(), a.clone()));
                true
            },
            |_, _| {},
        );
        let want = vec![(
            "yt:noalbum0001".to_string(),
            Album {
                title: "Be Not Nobody".into(),
                id: Some("MPREb_bnn".into()),
            },
        )];
        assert_eq!(done.albums, want, "only the song that did not have it");
        assert_eq!(stored, want);
        assert!(done.updated.is_empty(), "the covers were right already");
    }
}
