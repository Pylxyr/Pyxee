//! Library -> Albums: the albums of the listener's music, worked out from what is already kept. Nothing is stored for
//! them, so they can never disagree with the songs:
//!
//! - **On this device**: the songs of the chosen folders (on Android, the phone's), grouped by their tags the way music
//!   collections are read. The album artist decides when the tags name one; otherwise an album whose songs share one
//!   artist is that artist's (its discs may sit in folders of their own), and an album title shared by several artists
//!   is told apart by folder, a folder of many artists being a compilation ("Various artists"). Songs play in disc and
//!   track order.
//! - **Saved**: the songs kept in the library (liked or in a playlist; a song only played does not make its album
//!   yours), grouped by the release `YouTube` Music links each to. A song that knows only its album's title (a file no
//!   longer in a folder, a release link without an id) joins the release of that title by the same artist, or stands
//!   with the others of its title and artist.
//!
//! Songs with no album (videos, uploads, files without the tag) are in no album; how many saved ones that leaves is
//! said, since Refresh covers can find most of theirs.

use crate::dto::{AlbumPageDto, AlbumSourceDto, AlbumSummaryDto, AlbumsDto, TrackDto};
use pyxee_library::SavedSong;
use pyxee_sources::local::LocalTrack;
use std::collections::{HashMap, HashSet};

/// What an album is called when its songs' artists differ and the tags name no album artist.
pub const VARIOUS_ARTISTS: &str = "Various artists";

/// Parts of a key are joined with this: it is in no title, artist or path.
const SEP: char = '\u{1f}';

/// Case, surrounding space and runs of space do not make another album ("Kid A" is "kid  a ").
pub(crate) fn norm(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// An artist the tags or the listing did not really name.
pub(crate) fn unknown(artist: &str) -> bool {
    let a = artist.trim();
    a.is_empty() || a.eq_ignore_ascii_case(pyxee_core::UNKNOWN_ARTIST)
}

/// Songs put under keys, the keys in the order they first came.
struct Buckets<'a, T> {
    list: Vec<(String, Vec<&'a T>)>,
    at: HashMap<String, usize>,
}

impl<'a, T> Buckets<'a, T> {
    fn new() -> Self {
        Self {
            list: Vec::new(),
            at: HashMap::new(),
        }
    }

    fn put(&mut self, key: String, item: &'a T) {
        let i = if let Some(i) = self.at.get(&key) {
            *i
        } else {
            self.at.insert(key.clone(), self.list.len());
            self.list.push((key, Vec::new()));
            self.list.len() - 1
        };
        self.list[i].1.push(item);
    }
}

/// One album with its songs in playing order.
struct Group {
    summary: AlbumSummaryDto,
    tracks: Vec<TrackDto>,
}

/// The text most of `values` agree on (the first of the most frequent), for an album's title and artist as shown.
pub(crate) fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for v in values.filter(|v| !v.trim().is_empty()) {
        match counts.iter_mut().find(|(seen, _)| *seen == v) {
            Some((_, n)) => *n += 1,
            None => counts.push((v, 1)),
        }
    }
    let best = counts.iter().map(|(_, n)| *n).max()?;
    counts.into_iter().find(|(_, n)| *n == best).map(|(v, _)| v)
}

/// The folder a song's file is in (a `content://` song: everything before its last `/`).
fn folder_of(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or("", |i| &path[..i])
}

// ---------------------------------------------------------------- on this device

fn device_groups(songs: &[LocalTrack]) -> Vec<Group> {
    let mut keyed: Buckets<'_, LocalTrack> = Buckets::new();
    // Album title -> the songs that name no album artist, to be told apart below.
    let mut untagged: Buckets<'_, LocalTrack> = Buckets::new();
    for t in songs.iter().filter(|t| !t.album.trim().is_empty()) {
        let title = norm(&t.album);
        if t.album_artist.trim().is_empty() {
            untagged.put(title, t);
        } else {
            keyed.put(
                format!("device:aa{SEP}{}{SEP}{title}", norm(&t.album_artist)),
                t,
            );
        }
    }
    for (title, list) in untagged.list {
        let artists: HashSet<String> = list
            .iter()
            .filter(|t| !unknown(&t.artist))
            .map(|t| norm(&t.artist))
            .collect();
        if artists.len() <= 1 {
            // One artist (or none known): one album, wherever its discs are.
            let artist = artists.into_iter().next().unwrap_or_default();
            for t in list {
                keyed.put(format!("device:a{SEP}{artist}{SEP}{title}"), t);
            }
        } else {
            for t in list {
                keyed.put(
                    format!("device:dir{SEP}{}{SEP}{title}", folder_of(&t.path)),
                    t,
                );
            }
        }
    }
    keyed
        .list
        .into_iter()
        .map(|(key, mut list)| {
            list.sort_by_cached_key(|t| {
                (
                    t.disc_no.unwrap_or(1),
                    t.track_no.unwrap_or(u32::MAX),
                    t.title.to_lowercase(),
                    t.path.to_lowercase(),
                )
            });
            let title = most_common(list.iter().map(|t| t.album.trim())).unwrap_or_default();
            let artist = most_common(list.iter().map(|t| t.album_artist.trim())).map_or_else(
                || {
                    let named: HashSet<String> = list
                        .iter()
                        .filter(|t| !unknown(&t.artist))
                        .map(|t| norm(&t.artist))
                        .collect();
                    match named.len() {
                        0 => pyxee_core::UNKNOWN_ARTIST.to_string(),
                        1 => most_common(
                            list.iter().map(|t| t.artist.trim()).filter(|a| !unknown(a)),
                        )
                        .unwrap_or_default()
                        .to_string(),
                        _ => VARIOUS_ARTISTS.to_string(),
                    }
                },
                str::to_string,
            );
            let tracks: Vec<TrackDto> = list.iter().map(|t| TrackDto::from(&t.to_info())).collect();
            Group {
                summary: AlbumSummaryDto {
                    key,
                    title: title.to_string(),
                    artist,
                    year: list.iter().filter_map(|t| t.year).min(),
                    thumbnail: tracks.first().and_then(|t| t.thumbnail.clone()),
                    song_count: u32::try_from(list.len()).unwrap_or(u32::MAX),
                    duration_ms: list.iter().filter_map(|t| t.duration_ms).sum(),
                    // Seconds on disk; the library's times are milliseconds.
                    added_at: list
                        .iter()
                        .map(|t| i64::try_from(t.modified).unwrap_or(i64::MAX / 1000) * 1000)
                        .max()
                        .unwrap_or(0),
                    source: AlbumSourceDto::Device,
                    release_id: None,
                },
                tracks,
            }
        })
        .collect()
}

// ---------------------------------------------------------------- saved

fn saved_groups<'a>(saved: &[&'a SavedSong]) -> Vec<Group> {
    let mut keyed: Buckets<'a, SavedSong> = Buckets::new();
    let mut title_only: Vec<&'a SavedSong> = Vec::new();
    for &s in saved {
        let Some(album) = s
            .track
            .album
            .as_ref()
            .filter(|a| !a.title.trim().is_empty())
        else {
            continue;
        };
        match &album.id {
            Some(id) => keyed.put(format!("saved:id{SEP}{id}"), s),
            None => title_only.push(s),
        }
    }
    // Title (normalized) -> the releases of that title and the artists of their songs, to place the title-only songs.
    let mut releases: HashMap<String, Vec<(String, HashSet<String>)>> = HashMap::new();
    for (key, list) in &keyed.list {
        let title = list
            .first()
            .and_then(|s| s.track.album.as_ref())
            .map_or_default(|a| norm(&a.title));
        let artists = list.iter().map(|s| norm(&s.track.artist)).collect();
        releases
            .entry(title)
            .or_default()
            .push((key.clone(), artists));
    }
    for s in title_only {
        let title = s.track.album.as_ref().map_or_default(|a| norm(&a.title));
        let artist = norm(&s.track.artist);
        let release = releases
            .get(&title)
            .and_then(|r| r.iter().find(|(_, artists)| artists.contains(&artist)))
            .map(|(key, _)| key.clone());
        keyed.put(
            release.unwrap_or_else(|| format!("saved:t{SEP}{artist}{SEP}{title}")),
            s,
        );
    }
    keyed
        .list
        .into_iter()
        .map(|(key, mut list)| {
            // The order they came in: the album as the listener collected it.
            list.sort_by_key(|s| s.added_at);
            let album = |s: &&SavedSong| {
                s.track.album.clone().unwrap_or_else(|| pyxee_core::Album {
                    title: String::new(),
                    id: None,
                })
            };
            let albums: Vec<pyxee_core::Album> = list.iter().map(album).collect();
            let title = most_common(albums.iter().map(|a| a.title.trim())).unwrap_or_default();
            let artist = most_common(
                list.iter()
                    .map(|s| s.track.artist.trim())
                    .filter(|a| !unknown(a)),
            )
            .unwrap_or(pyxee_core::UNKNOWN_ARTIST);
            let tracks: Vec<TrackDto> = list.iter().map(|s| TrackDto::from(&s.track)).collect();
            // A song's own cover is its release's, unless it is a still of a video.
            let thumbnail = tracks
                .iter()
                .filter_map(|t| t.thumbnail.as_deref())
                .find(|c| !pyxee_core::is_video_still(c))
                .or_else(|| tracks.iter().find_map(|t| t.thumbnail.as_deref()))
                .map(str::to_string);
            Group {
                summary: AlbumSummaryDto {
                    key,
                    title: title.to_string(),
                    artist: artist.to_string(),
                    year: None,
                    thumbnail,
                    song_count: u32::try_from(list.len()).unwrap_or(u32::MAX),
                    duration_ms: list.iter().filter_map(|s| s.track.duration_ms).sum(),
                    added_at: list.iter().map(|s| s.added_at).max().unwrap_or(0),
                    source: AlbumSourceDto::Saved,
                    release_id: albums.iter().find_map(|a| a.id.clone()),
                },
                tracks,
            }
        })
        .collect()
}

// ---------------------------------------------------------------- both

fn groups(saved: &[SavedSong], device: &[LocalTrack]) -> (Vec<Group>, u32) {
    // A liked file that is in the folders is the folder's song (its tags say more); one no longer there is a saved song.
    let on_device: HashSet<String> = device.iter().map(LocalTrack::key).collect();
    let kept: Vec<&SavedSong> = saved
        .iter()
        .filter(|s| !on_device.contains(&s.track.key))
        .collect();
    let without = kept
        .iter()
        .filter(|s| {
            s.track
                .album
                .as_ref()
                .is_none_or(|a| a.title.trim().is_empty())
        })
        .count();
    let mut all = device_groups(device);
    all.extend(saved_groups(&kept));
    // Newest first; then by title, so the order never jumps between two reads.
    all.sort_by(|a, b| {
        b.summary
            .added_at
            .cmp(&a.summary.added_at)
            .then_with(|| {
                a.summary
                    .title
                    .to_lowercase()
                    .cmp(&b.summary.title.to_lowercase())
            })
            .then_with(|| a.summary.key.cmp(&b.summary.key))
    });
    (all, u32::try_from(without).unwrap_or(u32::MAX))
}

/// Every album, the most recently added first, and how many saved songs are in none.
#[must_use]
pub fn albums(saved: &[SavedSong], device: &[LocalTrack]) -> AlbumsDto {
    let (all, without_album) = groups(saved, device);
    AlbumsDto {
        albums: all.into_iter().map(|g| g.summary).collect(),
        without_album,
    }
}

/// The album `key` (as [`albums`] listed it) with its songs in playing order; `None` when no album has that key (any
/// more: its songs were unliked, its folder removed).
#[must_use]
pub fn album(key: &str, saved: &[SavedSong], device: &[LocalTrack]) -> Option<AlbumPageDto> {
    let (all, _) = groups(saved, device);
    all.into_iter()
        .find(|g| g.summary.key == key)
        .map(|g| AlbumPageDto {
            album: g.summary,
            tracks: g.tracks,
        })
}

/// The release among `found` (an albums search) that is the album `title` by `artist`: the same title, by an artist
/// the album's names or is named in (a song's "A & B" against the release's "A"). Failing that, the one release of that
/// title if the search gave only one. `None` rather than a guess: the wrong album is worse than none.
#[must_use]
pub fn pick_release<'a>(
    found: &'a [pyxee_sources::SearchItem],
    title: &str,
    artist: &str,
) -> Option<&'a pyxee_sources::SearchItem> {
    use pyxee_sources::SearchItem;
    let want = norm(title);
    let who = norm(artist);
    let same_title: Vec<&SearchItem> = found
        .iter()
        .filter(|i| matches!(i, SearchItem::Album { title, .. } if norm(title) == want))
        .collect();
    let by_artist = same_title.iter().copied().find(|i| match i {
        SearchItem::Album { artist, .. } => {
            let theirs = norm(artist);
            !who.is_empty()
                && !theirs.is_empty()
                && (theirs.contains(&who) || who.contains(&theirs))
        }
        _ => false,
    });
    by_artist.or_else(|| (same_title.len() == 1).then(|| same_title[0]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyxee_core::{Album, Track};

    fn file(
        path: &str,
        artist: &str,
        album: &str,
        album_artist: &str,
        track: Option<u32>,
    ) -> LocalTrack {
        LocalTrack {
            path: path.into(),
            title: format!("Song {}", path.rsplit('/').next().unwrap()),
            artist: artist.into(),
            album: album.into(),
            album_artist: album_artist.into(),
            track_no: track,
            duration_ms: Some(60_000),
            modified: 100,
            size: 1,
            ..LocalTrack::default()
        }
    }

    fn song(
        key: &str,
        artist: &str,
        album: Option<(&str, Option<&str>)>,
        added_at: i64,
    ) -> SavedSong {
        let mut track = Track::new(key, &format!("Title {key}"), artist);
        track.duration_ms = Some(1_000);
        track.album = album.map(|(title, id)| Album {
            title: title.into(),
            id: id.map(str::to_string),
        });
        SavedSong { track, added_at }
    }

    fn by_title(a: &AlbumsDto) -> Vec<(String, String, u32)> {
        let mut v: Vec<_> = a
            .albums
            .iter()
            .map(|a| (a.title.clone(), a.artist.clone(), a.song_count))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn files_group_by_album_artist_then_artist_and_compilations_by_folder() {
        let device = [
            // Tagged album artist: one album, though the song artists differ.
            file(
                "/m/ok/1.flac",
                "Radiohead",
                "OK Computer",
                "Radiohead",
                Some(1),
            ),
            file(
                "/m/ok/2.flac",
                "Radiohead feat. X",
                "ok  computer",
                "radiohead",
                Some(2),
            ),
            // No album artist, one artist, two disc folders: one album.
            file(
                "/m/mezz/cd1/1.mp3",
                "Massive Attack",
                "Mezzanine",
                "",
                Some(1),
            ),
            file(
                "/m/mezz/cd2/1.mp3",
                "Massive Attack",
                "Mezzanine",
                "",
                Some(1),
            ),
            // The same title by different artists in different folders: two albums.
            file("/m/a/gh/1.mp3", "ABBA", "Greatest Hits", "", Some(1)),
            file("/m/q/gh/1.mp3", "Queen", "Greatest Hits", "", Some(1)),
            // A folder of many artists under one title, no album artist: a compilation.
            file("/m/now/1.mp3", "A", "Now 99", "", Some(1)),
            file("/m/now/2.mp3", "B", "Now 99", "", Some(2)),
            file("/m/now/3.mp3", "Unknown artist", "Now 99", "", Some(3)),
            // No album tag: in no album.
            file("/m/loose.mp3", "C", "", "", None),
        ];
        let got = albums(&[], &device);
        assert_eq!(
            by_title(&got),
            [
                ("Greatest Hits".into(), "ABBA".into(), 1),
                ("Greatest Hits".into(), "Queen".into(), 1),
                ("Mezzanine".into(), "Massive Attack".into(), 2),
                ("Now 99".into(), VARIOUS_ARTISTS.into(), 3),
                ("OK Computer".into(), "Radiohead".into(), 2),
            ]
        );
        assert!(
            got.albums
                .iter()
                .all(|a| a.source == AlbumSourceDto::Device && a.release_id.is_none())
        );
        assert_eq!(
            got.without_album, 0,
            "files without an album are not counted: only saved songs can be refreshed"
        );
    }

    #[test]
    fn an_albums_songs_play_in_disc_and_track_order() {
        let mut device = vec![
            file("/m/x/b.flac", "X", "Set", "X", Some(1)),
            file("/m/x/a.flac", "X", "Set", "X", Some(2)),
            file("/m/x/c.flac", "X", "Set", "X", None),
            file("/m/x/d.flac", "X", "Set", "X", Some(1)),
        ];
        device[0].disc_no = Some(2);
        device[1].year = Some(2001);
        device[3].year = Some(1999);
        let list = albums(&[], &device);
        let page = album(&list.albums[0].key, &[], &device).unwrap();
        let order: Vec<&str> = page.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            order,
            ["Song d.flac", "Song a.flac", "Song c.flac", "Song b.flac"]
        );
        assert_eq!(
            page.album.year,
            Some(1999),
            "the earliest year the songs give"
        );
        assert_eq!(page.album.duration_ms, 240_000);
        assert_eq!(
            page.tracks[0].album.as_ref().map(|a| a.title.as_str()),
            Some("Set")
        );
        assert!(album("device:nothing", &[], &device).is_none());
    }

    #[test]
    fn saved_songs_group_by_release_and_title_only_songs_join_theirs() {
        let saved = [
            song("yt:a", "Radiohead", Some(("Kid A", Some("MPREb_kida"))), 30),
            song("yt:b", "Radiohead", Some(("Kid A", Some("MPREb_kida"))), 10),
            // Knows only the title: joins the release of that title with the same artist.
            song("yt:c", "radiohead", Some(("KID A", None)), 20),
            // The same title by someone else: an album of its own.
            song("yt:d", "Cover Band", Some(("Kid A", None)), 40),
            // No album: counted, in none.
            song("yt:e", "Someone", None, 50),
            song("yt:f", "Someone", Some(("  ", None)), 60),
        ];
        let got = albums(&saved, &[]);
        assert_eq!(
            by_title(&got),
            [
                ("Kid A".into(), "Cover Band".into(), 1),
                ("Kid A".into(), "Radiohead".into(), 3)
            ]
        );
        assert_eq!(got.without_album, 2);
        // Newest first: the cover band's song came in last.
        assert_eq!(got.albums[0].artist, "Cover Band");
        let kid_a = got.albums.iter().find(|a| a.artist == "Radiohead").unwrap();
        assert_eq!(kid_a.release_id.as_deref(), Some("MPREb_kida"));
        assert_eq!(kid_a.added_at, 30);
        assert_eq!(kid_a.source, AlbumSourceDto::Saved);
        let page = album(&kid_a.key, &saved, &[]).unwrap();
        let keys: Vec<&str> = page.tracks.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["yt:b", "yt:c", "yt:a"], "in the order they came in");
    }

    #[test]
    fn a_saved_file_in_the_folders_counts_once_as_the_folders_song() {
        let device = [file(
            "/m/ok/1.flac",
            "Radiohead",
            "OK Computer",
            "",
            Some(1),
        )];
        let key = device[0].key();
        let saved = [
            song(&key, "Radiohead", Some(("OK Computer", None)), 5),
            // A liked file whose folder was removed: still a saved song with its album.
            song(
                "file:/gone/2.flac",
                "Radiohead",
                Some(("OK Computer", None)),
                6,
            ),
        ];
        let got = albums(&saved, &device);
        let counts: Vec<(AlbumSourceDto, u32)> = got
            .albums
            .iter()
            .map(|a| (a.source, a.song_count))
            .collect();
        assert_eq!(counts.len(), 2);
        assert!(counts.contains(&(AlbumSourceDto::Device, 1)));
        assert!(counts.contains(&(AlbumSourceDto::Saved, 1)));
    }

    #[test]
    fn a_video_still_is_the_cover_only_when_nothing_better_is_there() {
        let mut first = song("yt:a", "X", Some(("Y", Some("MPREb_y"))), 1);
        first.track.thumbnail = Some("https://i.ytimg.com/vi/aaaaaaaaaaa/hqdefault.jpg".into());
        let mut second = song("yt:b", "X", Some(("Y", Some("MPREb_y"))), 2);
        second.track.thumbnail = Some("https://lh3.googleusercontent.com/y=w544-h544".into());
        let got = albums(&[first, second], &[]);
        assert_eq!(
            got.albums[0].thumbnail.as_deref(),
            Some("https://lh3.googleusercontent.com/y=w544-h544")
        );
    }

    #[test]
    fn the_full_album_is_the_release_of_that_title_by_that_artist_or_none() {
        use pyxee_sources::SearchItem;
        let release = |key: &str, title: &str, artist: &str| SearchItem::Album {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            subtitle: "Album • 2000".into(),
            thumbnail: None,
        };
        let found = [
            release("yt-album:cover", "Kid A", "Cover Band"),
            release("yt-album:real", "kid a", "Radiohead"),
            release("yt-album:deluxe", "Kid A Mnesia", "Radiohead"),
        ];
        let key = |i: Option<&SearchItem>| i.map(|i| i.key().to_string());
        assert_eq!(
            key(pick_release(&found, "Kid A", "Radiohead")),
            Some("yt-album:real".into())
        );
        assert_eq!(
            key(pick_release(&found, "Kid A", "Radiohead & Someone")),
            Some("yt-album:real".into()),
            "a song's several artists name the album's"
        );
        assert_eq!(
            key(pick_release(&found, "Kid A", "Nobody")),
            None,
            "two of that title, neither theirs"
        );
        assert_eq!(
            key(pick_release(&found, "Kid A Mnesia", "Nobody")),
            Some("yt-album:deluxe".into()),
            "the only one of that title"
        );
        assert_eq!(key(pick_release(&found, "Amnesiac", "Radiohead")), None);
    }

    /// The cases `ui/src/lib/album-groups.test.ts` runs too, so the demo backend groups albums as the app does.
    #[test]
    fn shared_cases_with_the_demo_backend() {
        use serde_json::{Value, json};
        let doc: Value =
            serde_json::from_str(include_str!("../../../ui/src/lib/album-groups.cases.json"))
                .unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() > 2);
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let num = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        for c in cases {
            let device: Vec<LocalTrack> = c["device"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| LocalTrack {
                    path: text(&f["path"]),
                    title: text(&f["title"]),
                    artist: text(&f["artist"]),
                    album: text(&f["album"]),
                    album_artist: text(&f["albumArtist"]),
                    disc_no: num(&f["discNo"]),
                    track_no: num(&f["trackNo"]),
                    year: num(&f["year"]),
                    modified: f["modified"].as_u64().unwrap(),
                    duration_ms: f["durationMs"].as_u64(),
                    ..LocalTrack::default()
                })
                .collect();
            let saved: Vec<SavedSong> = c["saved"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    let mut track =
                        Track::new(&text(&s["key"]), &text(&s["title"]), &text(&s["artist"]));
                    track.duration_ms = s["durationMs"].as_u64();
                    track.thumbnail = s["thumbnail"].as_str().map(str::to_string);
                    track.album = s["album"].as_str().map(|title| Album {
                        title: title.into(),
                        id: s["albumId"].as_str().map(str::to_string),
                    });
                    SavedSong {
                        track,
                        added_at: s["addedAt"].as_i64().unwrap(),
                    }
                })
                .collect();
            let (got, without) = groups(&saved, &device);
            let name = &c["name"];
            assert_eq!(Value::from(without), c["expect"]["withoutAlbum"], "{name}");
            let got: Vec<Value> = got
                .iter()
                .map(|g| {
                    let a = &g.summary;
                    let saved = matches!(a.source, AlbumSourceDto::Saved);
                    let mut v = json!({
                        "key": a.key,
                        "title": a.title,
                        "artist": a.artist,
                        "songs": g.tracks.iter().map(|t| t.key.clone()).collect::<Vec<_>>(),
                        "addedAt": a.added_at,
                        "durationMs": a.duration_ms,
                        "source": if saved { "saved" } else { "device" },
                        "releaseId": a.release_id,
                        "year": a.year,
                    });
                    // A file's cover is served by the app; only the cover of an album of online songs is compared.
                    if saved && g.tracks.iter().any(|t| !t.key.starts_with("file:")) {
                        v["thumbnail"] = json!(a.thumbnail);
                    }
                    v
                })
                .collect();
            assert_eq!(Value::from(got), c["expect"]["albums"], "{name}");
        }
    }
}
