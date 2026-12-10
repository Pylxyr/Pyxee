//! Search: the Songs tab and the other result kinds (videos, albums, artists, playlists), and the rows they list.

use super::{
    ALBUMS_PARAMS, ARTIST_PAGE_TYPE, ARTISTS_PARAMS, PLAYLISTS_PARAMS, VIDEOS_PARAMS,
    check_artist_id, check_playlist_id, post, request_body, search_body, song_from_row, text_of,
    thumbnail_of,
};
use crate::{SearchFilter, SearchItem, SourceError, TrackAlbum};
use serde_json::Value;
use std::collections::HashSet;
use std::time::SystemTime;

/// Asks `YouTube` Music for the songs matching `query`: at most `limit`, best match first.
pub fn fetch_songs(
    endpoint: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchItem>, SourceError> {
    let body = post(endpoint, &request_body(query, SystemTime::now()), "search")?;
    let mut items = parse_songs(&body)?;
    items.truncate(limit);
    Ok(items)
}

/// Asks `YouTube` Music for the videos, artists or playlists matching `query` (or for everything, with `All`): at
/// most `limit`, best match first. The tab's own answer is used; when it lists none of the wanted kind (the website
/// changed the value of its tab) the same search is asked once more without a filter and the wanted rows are taken
/// from that. `Songs` has `fetch_songs`.
pub fn fetch_search(
    endpoint: &str,
    query: &str,
    filter: SearchFilter,
    limit: usize,
) -> Result<Vec<SearchItem>, SourceError> {
    let query = query.trim();
    let params = match filter {
        SearchFilter::Videos => Some(VIDEOS_PARAMS),
        SearchFilter::Artists => Some(ARTISTS_PARAMS),
        SearchFilter::Playlists => Some(PLAYLISTS_PARAMS),
        SearchFilter::Albums => Some(ALBUMS_PARAMS),
        SearchFilter::All => None,
        SearchFilter::Songs => {
            return Err(SourceError::Unsupported("that search".into()));
        }
    };
    let now = SystemTime::now();
    let body = post(endpoint, &search_body(query, params, now), "search")?;
    let mut items = wanted(parse_search(&body)?, filter);
    if items.is_empty() && params.is_some() {
        let body = post(endpoint, &search_body(query, None, now), "search")?;
        items = wanted(parse_search(&body)?, filter);
    }
    items.truncate(limit);
    Ok(items)
}

/// The rows of `items` that the filter asks for.
pub(super) fn wanted(items: Vec<SearchItem>, filter: SearchFilter) -> Vec<SearchItem> {
    items
        .into_iter()
        .filter(|i| {
            matches!(
                (filter, i),
                (SearchFilter::All, _)
                    | (SearchFilter::Videos, SearchItem::Track(_))
                    | (SearchFilter::Artists, SearchItem::Artist { .. })
                    | (SearchFilter::Playlists, SearchItem::Playlist { .. })
                    | (SearchFilter::Albums, SearchItem::Album { .. })
            )
        })
        .collect()
}

/// The song rows of a `YouTube` Music search answer, in the order it lists them.
pub fn parse_songs(body: &str) -> Result<Vec<SearchItem>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut shelves = Vec::new();
    collect_keys(&v, &["musicShelfRenderer"], &mut shelves);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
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
            if seen.insert(song.key.clone()) {
                out.push(SearchItem::Track(song));
            }
        }
    }
    Ok(out)
}

pub(super) const PLAYLIST_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_PLAYLIST";
pub(super) const ALBUM_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_ALBUM";

/// Every kind of row a `YouTube` Music search answer lists (songs, videos, artists, playlists, albums), in the order it
/// lists them. Podcasts and anything else the answer holds are left out: the app has no tile for them.
pub fn parse_search(body: &str) -> Result<Vec<SearchItem>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut shelves = Vec::new();
    collect_keys(&v, &["musicShelfRenderer"], &mut shelves);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for shelf in shelves {
        let Some(rows) = shelf.get("contents").and_then(Value::as_array) else {
            continue;
        };
        for item in rows
            .iter()
            .filter_map(|r| r.get("musicResponsiveListItemRenderer"))
            .filter_map(item_from_row)
        {
            if seen.insert(item.key().to_string()) {
                out.push(item);
            }
        }
    }
    Ok(out)
}

/// One search row as what it opens: a song or video plays, an artist row opens the artist, a playlist row a playlist,
/// an album row the release (by the playlist its play button plays: a release without one is left out).
pub(super) fn item_from_row(row: &Value) -> Option<SearchItem> {
    if let Some(track) = song_from_row(row) {
        return Some(SearchItem::Track(track));
    }
    let browse = row.pointer("/navigationEndpoint/browseEndpoint")?;
    let id = browse.get("browseId")?.as_str()?;
    let page = browse
        .pointer(
            "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        )?
        .as_str()?;
    let columns = row.get("flexColumns")?.as_array()?;
    let title = text_of(runs_of(columns, 0))?;
    match page {
        ARTIST_PAGE_TYPE if check_artist_id(id).is_ok() => Some(SearchItem::Artist {
            key: format!("yt-channel:{id}"),
            name: title,
            thumbnail: thumbnail_of(row),
        }),
        ALBUM_PAGE_TYPE => {
            let list = row
                .pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchPlaylistEndpoint/playlistId")
                .and_then(Value::as_str)?;
            check_playlist_id(list).ok()?;
            let mut details = segments(runs_of(columns, 1));
            // `Album • Radiohead • 2003`: the linked part is the artist, the rest says what kind of release and when.
            let artist = details
                .iter()
                .position(|(_, linked)| *linked)
                .map_or_else(String::new, |i| details.remove(i).0.trim().to_string());
            Some(SearchItem::Album {
                key: format!("yt-album:{list}"),
                title,
                artist,
                subtitle: details
                    .iter()
                    .map(|(t, _)| t.trim())
                    .collect::<Vec<_>>()
                    .join(" • "),
                thumbnail: thumbnail_of(row),
            })
        }
        PLAYLIST_PAGE_TYPE => {
            let id = id.strip_prefix("VL").unwrap_or(id);
            check_playlist_id(id).ok()?;
            let mut details = segments(runs_of(columns, 1));
            if details.len() > 1 && details[0].0.trim() == "Playlist" && !details[0].1 {
                details.remove(0);
            }
            Some(SearchItem::Playlist {
                key: format!("yt-playlist:{id}"),
                title,
                uploader: details
                    .first()
                    .map_or_else(String::new, |(t, _)| t.trim().to_string()),
                thumbnail: thumbnail_of(row),
            })
        }
        _ => None,
    }
}

/// Every value stored under one of `keys` anywhere in the answer (where it sits among the tabs is not relied on),
/// in the order of the answer's lists. What is found is not searched further.
pub(super) fn collect_keys<'a>(v: &'a Value, keys: &[&str], out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (key, child) in map {
                if keys.contains(&key.as_str()) {
                    out.push(child);
                } else {
                    collect_keys(child, keys, out);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|c| collect_keys(c, keys, out)),
        _ => {}
    }
}

pub(super) fn runs_of(columns: &[Value], index: usize) -> &[Value] {
    columns
        .get(index)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The text of a row's detail line cut at its " • " separators, each piece with whether any part of it links
/// somewhere (artists and albums do; a type label or a length does not).
pub(super) fn segments(runs: &[Value]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = vec![(String::new(), false)];
    for run in runs {
        let text = run.get("text").and_then(Value::as_str).unwrap_or_default();
        if text.trim() == "•" {
            out.push((String::new(), false));
            continue;
        }
        if let Some(last) = out.last_mut() {
            last.0.push_str(text);
            last.1 |= run.get("navigationEndpoint").is_some();
        }
    }
    out.retain(|(t, _)| !t.trim().is_empty());
    out
}

/// The album a row's runs link to: a run that opens a release page (marked as an album, or with a release's
/// `MPREb_` id when the mark is missing). `None` when none does: videos, uploads and podcast rows name no album.
pub(super) fn album_in(runs: &[Value]) -> Option<TrackAlbum> {
    runs.iter().find_map(|run| {
        let browse = run.pointer("/navigationEndpoint/browseEndpoint")?;
        let id = browse.get("browseId")?.as_str()?;
        let page = browse
            .pointer(
                "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
            )
            .and_then(Value::as_str);
        let album = match page {
            Some(p) => p == ALBUM_PAGE_TYPE,
            None => id.starts_with("MPREb_"),
        };
        if !album {
            return None;
        }
        let title = run.get("text")?.as_str()?.trim();
        (!title.is_empty()).then(|| TrackAlbum {
            title: title.to_string(),
            // It is shown and stored, and may go into an address later: only a plain id is kept.
            id: is_release_id(id).then(|| id.to_string()),
        })
    })
}

/// A release page's id as `YouTube` Music writes it: `MPREb_` and letters, digits, `-` and `_`.
pub(super) fn is_release_id(id: &str) -> bool {
    id.len() <= 64
        && id.starts_with("MPREb_")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `3:45` or `1:02:03` as milliseconds.
pub(super) fn clock_ms(text: &str) -> Option<u64> {
    let parts: Vec<u64> = text
        .trim()
        .split(':')
        .map(|p| {
            (p.len() <= 2 && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect::<Option<_>>()?;
    let secs = match parts[..] {
        [m, s] if s < 60 => m * 60 + s,
        [h, m, s] if m < 60 && s < 60 => (h * 60 + m) * 60 + s,
        _ => return None,
    };
    (secs > 0).then_some(secs * 1000)
}
