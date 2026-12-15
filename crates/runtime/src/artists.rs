//! Library -> Artists: the artists of the listener's music, worked out from what is already kept, as albums are
//! (`albums.rs`): the saved songs (liked or in a playlist) and the songs on this device. Nothing is stored for them.
//!
//! Each artist a credit names counts on its own (`pyxee_core::credits`): a song by "Ann & Bob" is one of Ann's and one
//! of Bob's. Case and runs of space do not make another artist; the name shown is the one most songs write. A song
//! with no artist named is in no artist. The demo backend follows the same rules (`ui/src/lib/artist-groups.ts`), and
//! both run the cases in `ui/src/lib/artist-groups.cases.json`.

use crate::albums::{most_common, norm, unknown};
use crate::dto::{ArtistSummaryDto, ArtistsDto};
use pyxee_core::credits::credited_artists;
use pyxee_library::SavedSong;
use pyxee_sources::local::LocalTrack;
use std::collections::{HashMap, HashSet};

/// One song as artists are counted from it.
struct Song<'a> {
    key: String,
    credit: &'a str,
    added_at: i64,
    thumbnail: Option<&'a str>,
    on_device: bool,
}

#[derive(Default)]
struct Artist<'a> {
    names: Vec<&'a str>,
    songs: HashSet<String>,
    added_at: i64,
    /// The covers of its songs, the newest saved song's first.
    covers: Vec<&'a str>,
    on_device: bool,
}

/// Every artist, the one with the most songs first (then by name).
#[must_use]
pub fn artists(saved: &[SavedSong], device: &[LocalTrack]) -> ArtistsDto {
    let mut saved: Vec<&SavedSong> = saved.iter().collect();
    // Newest first, so the cover and the name of a tie come from the song added last.
    saved.sort_by(|a, b| {
        b.added_at
            .cmp(&a.added_at)
            .then_with(|| a.track.key.cmp(&b.track.key))
    });
    let mut device: Vec<&LocalTrack> = device.iter().collect();
    device.sort_by(|a, b| a.path.cmp(&b.path));
    let songs = saved
        .into_iter()
        .map(|s| Song {
            key: s.track.key.clone(),
            credit: &s.track.artist,
            added_at: s.added_at,
            thumbnail: s.track.thumbnail.as_deref(),
            on_device: false,
        })
        .chain(device.into_iter().map(|t| Song {
            key: t.key(),
            credit: &t.artist,
            // Seconds on disk; the library's times are milliseconds.
            added_at: i64::try_from(t.modified).unwrap_or(i64::MAX / 1000) * 1000,
            thumbnail: None,
            on_device: true,
        }));

    let mut order: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, Artist<'_>> = HashMap::new();
    let credits: Vec<(Song<'_>, Vec<String>)> = songs
        .map(|s| {
            let names = credited_artists(s.credit);
            (s, names)
        })
        .collect();
    for (song, names) in &credits {
        for name in names.iter().filter(|n| !unknown(n)) {
            let key = format!("artist:{}", norm(name));
            let a = by_key.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                Artist::default()
            });
            a.names.push(name);
            a.songs.insert(song.key.clone());
            a.added_at = a.added_at.max(song.added_at);
            a.covers.extend(song.thumbnail);
            a.on_device |= song.on_device;
        }
    }

    let mut out: Vec<ArtistSummaryDto> = order
        .into_iter()
        .map(|key| {
            let a = &by_key[&key];
            // A video's still is a cover only when the artist has nothing better.
            let thumbnail = a
                .covers
                .iter()
                .find(|c| !pyxee_core::is_video_still(c))
                .or_else(|| a.covers.first())
                .map(|c| (*c).to_string());
            ArtistSummaryDto {
                name: most_common(a.names.iter().copied())
                    .unwrap_or_default()
                    .to_string(),
                song_count: u32::try_from(a.songs.len()).unwrap_or(u32::MAX),
                added_at: a.added_at,
                thumbnail,
                on_device: a.on_device,
                key,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.song_count
            .cmp(&a.song_count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.key.cmp(&b.key))
    });
    ArtistsDto { artists: out }
}

#[cfg(test)]
mod tests {
    use super::artists;
    use pyxee_core::Track;
    use pyxee_library::SavedSong;
    use pyxee_sources::local::LocalTrack;
    use serde_json::{Value, json};

    #[test]
    fn shared_cases_with_the_demo_backend() {
        let doc: Value =
            serde_json::from_str(include_str!("../../../ui/src/lib/artist-groups.cases.json"))
                .unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() > 2);
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        for c in cases {
            let device: Vec<LocalTrack> = c["device"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| LocalTrack {
                    path: text(&f["path"]),
                    title: text(&f["title"]),
                    artist: text(&f["artist"]),
                    modified: f["modified"].as_u64().unwrap(),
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
                    track.thumbnail = s["thumbnail"].as_str().map(str::to_string);
                    SavedSong {
                        track,
                        added_at: s["addedAt"].as_i64().unwrap(),
                    }
                })
                .collect();
            let got: Vec<Value> = artists(&saved, &device)
                .artists
                .into_iter()
                .map(|a| {
                    json!({
                        "key": a.key, "name": a.name, "songCount": a.song_count, "addedAt": a.added_at,
                        "thumbnail": a.thumbnail, "onDevice": a.on_device,
                    })
                })
                .collect();
            assert_eq!(
                Value::Array(got),
                c["expect"],
                "{}",
                c["name"].as_str().unwrap()
            );
        }
    }
}
