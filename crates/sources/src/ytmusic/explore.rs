//! Explore and Moods & genres: the shelves of new releases, trends and a mood's or genre's playlists.

use super::{
    GENRE_PAGE, SHELF_MAX, best_cover, collect_keys, explore_body, genre_body, genres_body,
    plain_video_id, post, segments, song_from_row,
};
use crate::{
    AlbumInfo, ExploreShelf, GenreInfo, PlaylistInfo, SourceError, TrackInfo, UNKNOWN_ARTIST,
};
use serde_json::Value;
use std::collections::HashSet;
use std::time::SystemTime;

/// Asks `YouTube` Music for its Explore page.
pub fn fetch_explore(endpoint: &str) -> Result<Vec<ExploreShelf>, SourceError> {
    let body = post(endpoint, &explore_body(SystemTime::now()), "explore")?;
    parse_explore(&body)
}

/// Asks `YouTube` Music for its list of genres and moods.
pub fn fetch_genres(endpoint: &str) -> Result<Vec<GenreInfo>, SourceError> {
    let body = post(endpoint, &genres_body(SystemTime::now()), "genres")?;
    parse_genres(&body)
}

/// Asks `YouTube` Music for the page of one genre (`params` as `parse_genres` found it).
pub fn fetch_genre(endpoint: &str, params: &str) -> Result<Vec<ExploreShelf>, SourceError> {
    if !is_token(params) {
        return Err(SourceError::Failed("that is not a genre token".into()));
    }
    let body = post(endpoint, &genre_body(params, SystemTime::now()), "genre")?;
    parse_genre(&body)
}

pub(super) const EXPLORE_SECTIONS: &str = "/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents";

/// The shelves of the Explore page, top to bottom, under the website's own titles.
///
/// A shelf is recognised by what it holds, not by where it sits or what it is called: rows that play a song (Trending,
/// Top songs) and cards that play a music video make a shelf of songs; cards that open an album or single make a shelf
/// of albums. Anything else (the Moods and genres buttons, podcast episodes) is not shown, and neither is a shelf with
/// nothing usable in it.
pub fn parse_explore(body: &str) -> Result<Vec<ExploreShelf>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let sections = v
        .pointer(EXPLORE_SECTIONS)
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("the Explore page has an unexpected layout".into()))?;
    let mut out = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let Some(shelf) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let Some(title) = shelf
            .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title/runs/0/text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        let Some(items) = shelf.get("contents").and_then(Value::as_array) else {
            continue;
        };
        let mut tracks: Vec<TrackInfo> = Vec::new();
        let mut albums: Vec<AlbumInfo> = Vec::new();
        for item in items {
            let track = if let Some(row) = item.get("musicResponsiveListItemRenderer") {
                song_from_row(row)
            } else if let Some(card) = item.get("musicTwoRowItemRenderer") {
                if let Some(video) = video_from_card(card) {
                    Some(video)
                } else {
                    albums.extend(
                        album_from_card(card).filter(|a| !albums.iter().any(|x| x.id == a.id)),
                    );
                    None
                }
            } else {
                None
            };
            if let Some(t) = track
                && !tracks.iter().any(|x| x.key == t.key)
            {
                tracks.push(t);
            }
        }
        let id = format!("explore-{i}");
        let title = title.to_string();
        if !tracks.is_empty() {
            tracks.truncate(SHELF_MAX);
            out.push(ExploreShelf::Songs { id, title, tracks });
        } else if !albums.is_empty() {
            albums.truncate(SHELF_MAX);
            out.push(ExploreShelf::Albums { id, title, albums });
        }
    }
    Ok(out)
}

/// The genres and moods on the "Moods & genres" page, in the order the page lists them, each once.
///
/// Every button on the page that opens a genre page counts, wherever it sits: the page's first rows are a
/// personalised pick of the same buttons, and a repeat is dropped.
pub fn parse_genres(body: &str) -> Result<Vec<GenreInfo>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let mut buttons = Vec::new();
    collect_keys(&v, &["musicNavigationButtonRenderer"], &mut buttons);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for button in buttons {
        let endpoint = button.pointer("/clickCommand/browseEndpoint");
        let is_genre = endpoint
            .and_then(|e| e.get("browseId"))
            .and_then(Value::as_str)
            == Some(GENRE_PAGE);
        let params = endpoint
            .and_then(|e| e.get("params"))
            .and_then(Value::as_str)
            .filter(|p| is_token(p));
        let title = button
            .pointer("/buttonText/runs/0/text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let (true, Some(params), Some(title)) = (is_genre, params, title) else {
            continue;
        };
        if seen.insert(params.to_string()) {
            out.push(GenreInfo {
                title: title.to_string(),
                params: params.to_string(),
            });
        }
    }
    if out.is_empty() {
        return Err(SourceError::Parse(
            "the genres page has an unexpected layout".into(),
        ));
    }
    Ok(out)
}

/// A `params` token as the website hands it out (base64 text). It only goes back into a request body, but nothing
/// odd is let through.
pub(super) fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 512
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'=' | b'%'))
}

/// The shelves of one genre's page, top to bottom: shelves of playlists (`YouTube` Music's own picks) and of songs.
///
/// Album shelves ("New albums", "New releases") are left out on purpose: they are a feed of whatever distributors
/// uploaded this week, which is where bulk-made releases pile up.
pub fn parse_genre(body: &str) -> Result<Vec<ExploreShelf>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let sections = v
        .pointer(EXPLORE_SECTIONS)
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("the genre page has an unexpected layout".into()))?;
    let mut out = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let (title, items) = if let Some(shelf) = section.get("musicCarouselShelfRenderer") {
            (
                shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title/runs/0/text"),
                shelf.get("contents"),
            )
        } else if let Some(grid) = section.get("gridRenderer") {
            (
                grid.pointer("/header/gridHeaderRenderer/title/runs/0/text"),
                grid.get("items"),
            )
        } else {
            continue;
        };
        let (Some(title), Some(items)) = (
            title
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty()),
            items.and_then(Value::as_array),
        ) else {
            continue;
        };
        let mut playlists: Vec<PlaylistInfo> = Vec::new();
        let mut tracks: Vec<TrackInfo> = Vec::new();
        for item in items {
            if let Some(card) = item.get("musicTwoRowItemRenderer") {
                if let Some(p) = playlist_from_card(card) {
                    if !playlists.iter().any(|x| x.id == p.id) {
                        playlists.push(p);
                    }
                } else if let Some(t) = video_from_card(card)
                    && !tracks.iter().any(|x| x.key == t.key)
                {
                    tracks.push(t);
                }
            } else if let Some(t) = item
                .get("musicResponsiveListItemRenderer")
                .and_then(song_from_row)
                && !tracks.iter().any(|x| x.key == t.key)
            {
                tracks.push(t);
            }
        }
        let id = format!("genre-{i}");
        let title = title.to_string();
        if !playlists.is_empty() {
            playlists.truncate(SHELF_MAX);
            out.push(ExploreShelf::Playlists {
                id,
                title,
                playlists,
            });
        } else if !tracks.is_empty() {
            tracks.truncate(SHELF_MAX);
            out.push(ExploreShelf::Songs { id, title, tracks });
        }
    }
    Ok(out)
}

/// A playlist card: its title links to `VL<playlist id>`, its subtitle reads `Playlist • YouTube Music` or similar.
pub(super) fn playlist_from_card(card: &Value) -> Option<PlaylistInfo> {
    let id = card
        .pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .and_then(|b| b.strip_prefix("VL"))
        .and_then(plain_video_id)?;
    let title = card_title(card)?;
    // The type label ("Playlist") says nothing the cover does not; what is left is who made it or how long it is.
    let subtitle = segments(runs_in(card, "/subtitle/runs"))
        .into_iter()
        .map(|(t, _)| t.trim().to_string())
        .filter(|t| t != "Playlist")
        .collect::<Vec<_>>()
        .join(" • ");
    Some(PlaylistInfo {
        id: id.to_string(),
        title: title.to_string(),
        subtitle,
        thumbnail: best_cover(
            card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        ),
    })
}

pub(super) fn runs_in<'a>(card: &'a Value, pointer: &str) -> &'a [Value] {
    card.pointer(pointer)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

pub(super) fn card_title(card: &Value) -> Option<&str> {
    card.pointer("/title/runs/0/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// A music video card: its title links to the video, its subtitle reads `Artist • 46M views`.
pub(super) fn video_from_card(card: &Value) -> Option<TrackInfo> {
    // Explore links the title to the video; an artist page links the whole card (and the cover's play button) instead.
    let id = [
        "/title/runs/0/navigationEndpoint/watchEndpoint/videoId",
        "/navigationEndpoint/watchEndpoint/videoId",
        "/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
    ]
    .iter()
    .find_map(|p| card.pointer(p).and_then(Value::as_str))
    .and_then(plain_video_id)?;
    let title = card_title(card)?;
    let details = segments(runs_in(card, "/subtitle/runs"));
    let artist = details
        .iter()
        .find(|(_, linked)| *linked)
        .or_else(|| {
            details
                .iter()
                .find(|(t, _)| !t.trim_end().ends_with("views") && !t.trim_end().ends_with("view"))
        })
        .map_or_else(|| UNKNOWN_ARTIST.to_string(), |(t, _)| t.trim().to_string());
    Some(TrackInfo {
        key: crate::key::youtube(id),
        title: title.to_string(),
        artist,
        duration_ms: None,
        thumbnail: best_cover(
            card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        ),
        album: None,
    })
}

/// An album or single card: its title links to the release, its subtitle reads `Single • Artist` or `Album • Artist`.
pub(super) fn album_from_card(card: &Value) -> Option<AlbumInfo> {
    let id = card
        .pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .filter(|id| id.starts_with("MPRE") && id.len() <= 64)?;
    let title = card_title(card)?;
    let details = segments(runs_in(card, "/subtitle/runs"));
    let artist = details
        .iter()
        .find(|(_, linked)| *linked)
        .or_else(|| details.get(1))
        .map_or_else(|| UNKNOWN_ARTIST.to_string(), |(t, _)| t.trim().to_string());
    Some(AlbumInfo {
        id: id.to_string(),
        title: title.to_string(),
        artist,
        thumbnail: best_cover(
            card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        ),
    })
}

/// A genre token (`genre_get`'s argument) in the shape `parse_genres` hands out; anything else is refused.
pub fn check_genre_token(params: &str) -> Result<(), SourceError> {
    is_token(params)
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not a genre token".into()))
}
