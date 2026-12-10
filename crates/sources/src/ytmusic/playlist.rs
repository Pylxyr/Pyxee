//! Playlists and releases: a playlist's songs and title, and the album playlist (`OLAK5uy_`) of a release page.

use super::{
    PLAYLIST_MAX, artist_body, collect_keys, is_release_id, plain_video_id, playlist_body, post,
    song_from_row, text_of,
};
use crate::{SourceError, TrackInfo};
use serde_json::Value;
use std::time::SystemTime;

/// Asks `YouTube` Music for the songs of a playlist.
pub fn fetch_playlist(endpoint: &str, id: &str) -> Result<Vec<TrackInfo>, SourceError> {
    fetch_named_playlist(endpoint, id).map(|(_, songs)| songs)
}

/// Asks `YouTube` Music for a playlist's name (when its page gives one) and its songs, in one request.
pub fn fetch_named_playlist(
    endpoint: &str,
    id: &str,
) -> Result<(Option<String>, Vec<TrackInfo>), SourceError> {
    let id = plain_video_id(id)
        .ok_or_else(|| SourceError::Failed("that is not a playlist id".into()))?;
    let body = post(endpoint, &playlist_body(id, SystemTime::now()), "playlist")?;
    let songs = parse_playlist(&body)?;
    Ok((parse_playlist_title(&body), songs))
}

/// The name a playlist page shows in its header, if it has one.
#[must_use]
pub fn parse_playlist_title(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let mut headers = Vec::new();
    collect_keys(
        &v,
        &[
            "musicResponsiveHeaderRenderer",
            "musicDetailHeaderRenderer",
            "musicEditablePlaylistDetailHeaderRenderer",
        ],
        &mut headers,
    );
    headers.iter().find_map(|h| {
        h.pointer("/title/runs")
            .and_then(Value::as_array)
            .and_then(|runs| text_of(runs))
    })
}

/// A release page's id (`MPREb_...`, from a song's album): it goes into a request body, so nothing else is let through.
pub fn check_release_id(id: &str) -> Result<(), SourceError> {
    is_release_id(id)
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not an album id".into()))
}

/// Asks `YouTube` Music for the page of the release `id` (`MPREb_...`) and answers the playlist that plays it whole
/// (`OLAK5uy_...`), the id the release page of Pyxee opens. `None` when the page names none.
pub fn fetch_release_playlist(endpoint: &str, id: &str) -> Result<Option<String>, SourceError> {
    check_release_id(id)?;
    let body = post(endpoint, &artist_body(id, SystemTime::now()), "album")?;
    parse_release_playlist(&body)
}

/// The playlist a release page plays: its canonical address (`...playlist?list=OLAK5uy_...`), else its
/// `audioPlaylistId`, else the album playlist its play buttons and song rows name most. Only an album playlist's id is
/// taken.
pub fn parse_release_playlist(body: &str) -> Result<Option<String>, SourceError> {
    let page: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let album_list = |id: &str| {
        (id.starts_with("OLAK5uy_") && plain_video_id(id).is_some()).then(|| id.to_string())
    };
    let canonical = page
        .pointer("/microformat/microformatDataRenderer/urlCanonical")
        .and_then(Value::as_str)
        .and_then(|url| {
            url.split_once("list=")
                .map(|(_, rest)| rest.split('&').next().unwrap_or(rest))
        })
        .and_then(album_list);
    if canonical.is_some() {
        return Ok(canonical);
    }
    // Every song row and play button of the release carries its playlist; a card for another version of it carries
    // another, once. So the one named most often is the release's (keys are not read in page order).
    for key in ["audioPlaylistId", "playlistId"] {
        let mut seen: Vec<(String, usize)> = Vec::new();
        walk(&page, &mut |k, v| {
            if k != key {
                return;
            }
            if let Some(id) = v.as_str().and_then(album_list) {
                match seen.iter_mut().find(|(s, _)| *s == id) {
                    Some((_, n)) => *n += 1,
                    None => seen.push((id, 1)),
                }
            }
        });
        let mut best: Option<(String, usize)> = None;
        for (id, n) in seen {
            if best.as_ref().is_none_or(|(_, m)| n > *m) {
                best = Some((id, n));
            }
        }
        if let Some((id, _)) = best {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Calls `visit` with every key and value of `value`, depth first.
pub(super) fn walk(value: &Value, visit: &mut impl FnMut(&str, &Value)) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                visit(k, v);
                walk(v, visit);
            }
        }
        Value::Array(items) => {
            for v in items {
                walk(v, visit);
            }
        }
        _ => {}
    }
}

/// The songs of a playlist page, in order, each once: the song list sits in a `musicShelfRenderer` (or an older
/// `musicPlaylistShelfRenderer`) whichever way the page is laid out. Rows that cannot be played (removed or
/// unavailable songs carry no video id) are skipped.
pub fn parse_playlist(body: &str) -> Result<Vec<TrackInfo>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut shelves = Vec::new();
    collect_keys(
        &v,
        &["musicPlaylistShelfRenderer", "musicShelfRenderer"],
        &mut shelves,
    );
    if shelves.is_empty() {
        return Err(SourceError::Parse(
            "the playlist page has an unexpected layout".into(),
        ));
    }
    let mut out: Vec<TrackInfo> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for shelf in shelves {
        let Some(rows) = shelf.get("contents").and_then(Value::as_array) else {
            continue;
        };
        for row in rows {
            let Some(song) = row
                .get("musicResponsiveListItemRenderer")
                .and_then(song_from_row)
            else {
                continue;
            };
            if !seen.contains(&song.key) {
                seen.insert(song.key.clone());
                out.push(song);
                if out.len() >= PLAYLIST_MAX {
                    // The first page is all that is used; the rest of a (possibly huge) answer is not even read.
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

/// A playlist id in the shape `YouTube` uses; anything else is refused.
pub fn check_playlist_id(id: &str) -> Result<(), SourceError> {
    plain_video_id(id)
        .map(drop)
        .ok_or_else(|| SourceError::Failed("that is not a playlist id".into()))
}
