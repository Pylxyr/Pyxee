//! Radio and stations: the songs that follow one, the recording of a song in them, and artist and mood stations.

use super::{
    RADIO_MIN_SONGS, SONG_VIDEO_TYPE, album_in, best_cover, check_playlist_id, clock_ms,
    collect_keys, plain_video_id, post, radio_body, runs_in, segments, station_body,
};
use crate::{SearchItem, SourceError, TrackInfo, UNKNOWN_ARTIST};
use serde_json::Value;
use std::collections::HashSet;
use std::time::SystemTime;

/// Asks `YouTube` Music for the songs that follow the song `id`, up to `count` (the seed itself is left out). Songs
/// only, unless the radio has hardly any: a music video that plays gets songs after it too, and a radio made of
/// uploads is used as it is.
pub fn fetch_radio(endpoint: &str, id: &str, count: usize) -> Result<Vec<TrackInfo>, SourceError> {
    let id =
        plain_video_id(id).ok_or_else(|| SourceError::Failed("that is not a video id".into()))?;
    let body = post(endpoint, &radio_body(id, SystemTime::now()), "radio")?;
    Ok(pick_radio(parse_radio(&body)?, id, count))
}

/// The raw answer of `YouTube` Music's radio for the video `id`.
pub fn post_radio(endpoint: &str, id: &str) -> Result<String, SourceError> {
    let id =
        plain_video_id(id).ok_or_else(|| SourceError::Failed("that is not a video id".into()))?;
    post(endpoint, &radio_body(id, SystemTime::now()), "radio")
}

/// The rows of a radio answer in the order it lists them (it starts with the seed), each with whether it is a song.
pub fn parse_radio(body: &str) -> Result<Vec<(TrackInfo, bool)>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut panels = Vec::new();
    collect_keys(&v, &["playlistPanelRenderer"], &mut panels);
    let mut rows = Vec::new();
    for panel in panels {
        let Some(items) = panel.get("contents").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            // Rows that offer both the song and its video are wrapped; the song is the primary one.
            let renderer = item.get("playlistPanelVideoRenderer").or_else(|| {
                item.pointer(
                    "/playlistPanelVideoWrapperRenderer/primaryRenderer/playlistPanelVideoRenderer",
                )
            });
            if let Some(row) = renderer.and_then(radio_row) {
                rows.push(row);
            }
        }
    }
    if rows.is_empty() {
        return Err(SourceError::Parse(
            "the radio has an unexpected layout".into(),
        ));
    }
    Ok(rows)
}

pub(super) fn radio_row(row: &Value) -> Option<(TrackInfo, bool)> {
    let id = row
        .get("videoId")
        .and_then(Value::as_str)
        .and_then(plain_video_id)?;
    let title = row
        .pointer("/title/runs/0/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())?;
    let details = segments(runs_in(row, "/longBylineText/runs"));
    let artist = details
        .first()
        .map(|(t, _)| t.trim())
        .filter(|t| !t.is_empty() && clock_ms(t).is_none())
        .map_or_else(|| UNKNOWN_ARTIST.to_string(), str::to_string);
    let duration_ms = row
        .pointer("/lengthText/runs/0/text")
        .and_then(Value::as_str)
        .and_then(clock_ms);
    let song = row
        .pointer("/navigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
        .and_then(Value::as_str)
        == Some(SONG_VIDEO_TYPE);
    Some((
        TrackInfo {
            key: crate::key::youtube(id),
            title: title.to_string(),
            artist,
            duration_ms,
            thumbnail: best_cover(row.pointer("/thumbnail/thumbnails")),
            // `Artist • Album • 2021`: the album is the part that opens a release.
            album: album_in(runs_in(row, "/longBylineText/runs")),
        },
        song,
    ))
}

/// The song version of the video `id` in a radio answer (whose first row is the seed): the seed itself when it is a
/// song, or the song `YouTube` Music pairs with it (a music video's row is wrapped together with its song, one as
/// `primaryRenderer` and the other under `counterpart`). `None` when the video has no song in the answer.
pub fn song_in_radio(body: &str, id: &str) -> Result<Option<TrackInfo>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut panels = Vec::new();
    collect_keys(&v, &["playlistPanelRenderer"], &mut panels);
    let seed = crate::key::youtube(id);
    for panel in panels {
        let Some(items) = panel.get("contents").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            let mut renderers: Vec<&Value> = Vec::new();
            renderers.extend(item.get("playlistPanelVideoRenderer"));
            if let Some(wrapper) = item.get("playlistPanelVideoWrapperRenderer") {
                renderers.extend(wrapper.pointer("/primaryRenderer/playlistPanelVideoRenderer"));
                for other in wrapper
                    .get("counterpart")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    renderers
                        .extend(other.pointer("/counterpartRenderer/playlistPanelVideoRenderer"));
                }
            }
            let rows: Vec<(TrackInfo, bool)> =
                renderers.into_iter().filter_map(radio_row).collect();
            if rows.iter().any(|(t, _)| t.key == seed) {
                return Ok(rows.into_iter().find(|(_, song)| *song).map(|(t, _)| t));
            }
        }
    }
    Ok(None)
}

/// Words in a video's title that say what kind of video it is, not which recording: a bracketed part or a trailing
/// "- ..." made only of these is dropped before titles are compared. "Live", "acoustic", "remix", "cover" and the like
/// are not among them, so a live video is never taken for the studio song.
pub(super) const VIDEO_WORDS: &[&str] = &[
    "official",
    "music",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "mv",
    "hd",
    "hq",
    "4k",
    "4k60",
    "remastered",
    "remaster",
    "explicit",
    "clean",
    "version",
    "full",
    "with",
];

/// A bracketed part that only says what kind of video it is ("(Official Video)", "[Lyrics]") or who features ("(feat.
/// X)", "(ft. X)"): dropped from both titles, since song titles carry the featuring in some places and not others.
pub(super) fn is_video_note(inner: &str) -> bool {
    let words = plain_words(inner);
    let mut parts = words.split(' ').filter(|w| !w.is_empty());
    let Some(first) = parts.clone().next() else {
        return true;
    };
    matches!(first, "feat" | "ft" | "featuring") || parts.all(|w| VIDEO_WORDS.contains(&w))
}

/// A title reduced to what names the recording: video notes dropped (see `is_video_note`), then `plain_words`.
pub(super) fn recording_title(title: &str) -> String {
    let mut kept = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let close_char = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(len) = rest[open..].find(close_char) else {
            break;
        };
        kept.push_str(&rest[..open]);
        let inner = &rest[open + 1..open + len];
        if !is_video_note(inner) {
            kept.push(' ');
            kept.push_str(inner);
            kept.push(' ');
        }
        rest = &rest[open + len + 1..];
    }
    kept.push_str(rest);
    // A bracket that is never closed is just a character: what follows it still names the recording.
    let mut title = kept.replace(['(', '['], " ");
    for sep in [" | ", " - "] {
        if let Some(at) = title.rfind(sep)
            && is_video_note(&title[at + sep.len()..])
        {
            title.truncate(at);
        }
    }
    plain_words(&title)
}

/// A title or name reduced to what tells songs apart: lower case, letters and digits, no bracketed additions.
pub(super) fn plain_words(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for c in text.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            }
        }
    }
    out.trim_end().to_string()
}

/// The first song in `items` that is the recording `title` by `artist`: the same title once video notes are dropped,
/// and an artist that names the same person or band. An upload's "Artist - Title" is read both ways (its channel is
/// often not the artist). `None` when no song is that recording.
#[must_use]
pub fn matching_song(items: &[SearchItem], title: &str, artist: &str) -> Option<TrackInfo> {
    let mut wanted: Vec<(String, String)> = Vec::new();
    let artist_words = plain_words(artist);
    if !artist_words.is_empty() && artist_words != plain_words(UNKNOWN_ARTIST) {
        wanted.push((recording_title(title), artist_words));
    }
    if let Some((left, right)) = title.split_once(" - ") {
        wanted.push((recording_title(right), plain_words(left)));
    }
    wanted.retain(|(t, a)| !t.is_empty() && !a.is_empty());
    items.iter().find_map(|item| {
        let SearchItem::Track(t) = item else {
            return None;
        };
        let (theirs_title, theirs_artist) = (recording_title(&t.title), plain_words(&t.artist));
        let same = wanted.iter().any(|(title, artist)| {
            theirs_title == *title
                && !theirs_artist.is_empty()
                && (theirs_artist.contains(artist.as_str())
                    || artist.contains(theirs_artist.as_str()))
        });
        same.then(|| t.clone())
    })
}

/// What a radio gives the queue: not the seed, each song once, songs only when the seed is one or the radio has
/// enough of them, at most `count`.
pub(super) fn pick_radio(
    rows: Vec<(TrackInfo, bool)>,
    seed_id: &str,
    count: usize,
) -> Vec<TrackInfo> {
    let seed = crate::key::youtube(seed_id);
    let seed_is_song = rows.iter().any(|(t, song)| *song && t.key == seed);
    let songs = rows
        .iter()
        .filter(|(t, song)| *song && t.key != seed)
        .count();
    let only_songs = seed_is_song || songs >= RADIO_MIN_SONGS.min(count);
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter(|(t, song)| t.key != seed && (!only_songs || *song))
        .filter(|(t, _)| seen.insert(t.key.clone()))
        .map(|(t, _)| t)
        .take(count)
        .collect()
}

/// A station id as the website hands them out (`RD` and then a playlist id): anything else is refused.
pub fn check_station_id(id: &str) -> Result<(), SourceError> {
    (id.len() > 2 && id.starts_with("RD") && plain_video_id(id).is_some())
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not a station".into()))
}

/// The station that plays like `id`: a station id as it is, a playlist or a release (its playlist id) as the radio the
/// website makes of it (`RDAMPL<id>`).
pub fn station_id(id: &str) -> Result<String, SourceError> {
    let id = id.strip_prefix("VL").unwrap_or(id);
    if id.starts_with("RD") {
        check_station_id(id)?;
        return Ok(id.to_string());
    }
    check_playlist_id(id)?;
    Ok(format!("RDAMPL{id}"))
}

/// Asks `YouTube` Music for up to `count` songs of the station that plays like `id` (see `station_id`). Songs only,
/// unless the station has hardly any.
pub fn fetch_station(
    endpoint: &str,
    id: &str,
    count: usize,
) -> Result<Vec<TrackInfo>, SourceError> {
    let station = station_id(id)?;
    let body = post(
        endpoint,
        &station_body(&station, SystemTime::now()),
        "station",
    )?;
    Ok(pick_station(parse_radio(&body)?, count))
}

/// What a station gives the queue: each song once, songs only unless it has fewer than `RADIO_MIN_SONGS`, at most
/// `count`.
pub(super) fn pick_station(rows: Vec<(TrackInfo, bool)>, count: usize) -> Vec<TrackInfo> {
    let only_songs = rows.iter().filter(|(_, song)| *song).count() >= RADIO_MIN_SONGS.min(count);
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter(|(_, song)| !only_songs || *song)
        .filter(|(t, _)| seen.insert(t.key.clone()))
        .map(|(t, _)| t)
        .take(count)
        .collect()
}
