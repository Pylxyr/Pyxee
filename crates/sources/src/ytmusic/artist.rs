//! Artist pages: banner, top songs, releases and related artists, and finding an artist's channel by name.

use super::{
    EXPLORE_SECTIONS, SHELF_MAX, artist_body, best_cover, card_title, check_station_id,
    collect_keys, fetch_playlist, plain_video_id, playlist_from_card, post, request_body, runs_in,
    runs_of, song_from_row, video_from_card,
};
use crate::{ArtistInfo, ArtistRef, ExploreShelf, PlaylistInfo, SourceError, TrackInfo};
use serde_json::Value;
use std::time::SystemTime;

/// Asks `YouTube` Music for the page of the artist `id`. The page's top songs come without their lengths, so the playlist
/// its "Top songs" shelf links to (whose rows have them) is read as well, one more request; if that fails the page is
/// shown without them.
pub fn fetch_artist(endpoint: &str, id: &str) -> Result<ArtistInfo, SourceError> {
    check_artist_id(id)?;
    let body = post(endpoint, &artist_body(id, SystemTime::now()), "artist")?;
    let mut page = parse_artist(&body, id)?;
    if page.top.iter().any(|t| t.duration_ms.is_none())
        && let Some(list) = top_songs_list(&body)
    {
        match fetch_playlist(endpoint, &list) {
            Ok(songs) => fill_lengths(&mut page.top, &songs),
            Err(e) => log::info!("artist: no lengths for the top songs ({e})"),
        }
    }
    Ok(page)
}

/// The playlist behind an artist page's "Top songs" shelf (its `VL` dropped), from the shelf's title link or its "See all".
pub fn top_songs_list(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let sections = v.pointer(EXPLORE_SECTIONS)?.as_array()?;
    sections
        .iter()
        .filter_map(|s| s.get("musicShelfRenderer"))
        .find_map(|shelf| {
            [
                "/bottomEndpoint/browseEndpoint/browseId",
                "/title/runs/0/navigationEndpoint/browseEndpoint/browseId",
            ]
            .iter()
            .find_map(|p| shelf.pointer(p).and_then(Value::as_str))
        })
        .map(|id| id.strip_prefix("VL").unwrap_or(id))
        .filter(|id| crate::key::is_video_id(id))
        .map(str::to_string)
}

/// Gives each song in `songs` that has no length the length the same song has in `from`.
pub fn fill_lengths(songs: &mut [TrackInfo], from: &[TrackInfo]) {
    for song in songs.iter_mut().filter(|s| s.duration_ms.is_none()) {
        song.duration_ms = from
            .iter()
            .find(|f| f.key == song.key)
            .and_then(|f| f.duration_ms);
    }
}

/// Looks the artist called `name` up among the artists of the first songs the search finds, so a song's artist
/// (which the app only has as text) can be opened as a page. `None` when no result names that artist.
pub fn fetch_artist_id(endpoint: &str, name: &str) -> Result<Option<String>, SourceError> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let body = post(endpoint, &request_body(name, SystemTime::now()), "search")?;
    Ok(find_artist_id(&body, name))
}

/// An artist's channel id (`UC...`): it goes into a request body, so nothing else is let through.
pub fn check_artist_id(id: &str) -> Result<(), SourceError> {
    (id.starts_with("UC") && plain_video_id(id).is_some())
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not an artist id".into()))
}

pub(super) const ARTIST_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_ARTIST";

/// `(id, name)` of the run if it links to an artist page.
pub(super) fn artist_run(run: &Value) -> Option<(&str, &str)> {
    let endpoint = run.pointer("/navigationEndpoint/browseEndpoint")?;
    let id = endpoint.get("browseId")?.as_str()?;
    let page = endpoint
        .pointer(
            "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        )?
        .as_str()?;
    let name = run.get("text")?.as_str()?.trim();
    (page == ARTIST_PAGE_TYPE && check_artist_id(id).is_ok() && !name.is_empty())
        .then_some((id, name))
}

/// The id of the artist called `name` among the artists the rows of a songs search credit, the name compared
/// without regard to case. Rows credit several artists (`A & B`), each linked on its own.
pub fn find_artist_id(body: &str, name: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let mut shelves = Vec::new();
    collect_keys(&v, &["musicShelfRenderer"], &mut shelves);
    let wanted = name.trim().to_lowercase();
    shelves
        .iter()
        .filter_map(|s| s.get("contents")?.as_array())
        .flatten()
        .filter_map(|c| c.get("musicResponsiveListItemRenderer"))
        .filter_map(|row| row.get("flexColumns")?.as_array())
        .flat_map(|columns| runs_of(columns, 1))
        .filter_map(artist_run)
        .find(|(_, n)| n.to_lowercase() == wanted)
        .map(|(id, _)| id.to_string())
}

/// The widest picture of the page header that is not huge. The header is a wide banner, so it is not squared like a
/// cover.
pub(super) fn banner_of(thumbnails: Option<&Value>) -> Option<String> {
    let list = thumbnails?.as_array()?;
    let width_of = |t: &Value| {
        t.get("width").and_then(Value::as_u64).or_else(|| {
            let url = t.get("url")?.as_str()?;
            let at = url.rfind("=w")? + 2;
            let digits: String = url[at..].chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
    };
    list.iter()
        .filter_map(|t| {
            let url = t.get("url")?.as_str().filter(|u| !u.is_empty())?;
            Some((
                url.replacen("http://", "https://", 1),
                width_of(t).unwrap_or(0),
            ))
        })
        .filter(|(_, w)| *w <= 1440)
        .max_by_key(|(_, w)| *w)
        .map(|(u, _)| uncropped(&u))
        .filter(|u| crate::cover::is_cover_host(u))
}

/// The same picture without the crop `YouTube` asks for: its addresses end in size options (`=w1440-h600-p-l90-rj`), and a
/// height (`h600`) or the crop mode (`p`, `c`) makes the image service cut the picture to 12:5 around the middle, often
/// through the artist's face. Only the width stays, so the picture keeps its own shape. A `dc` option (`-dcGXOQaq0G`,
/// seen on some artists' banners) is dropped too: the image service answers 400 to any address that carries it, with or
/// without the crop, and the page then had an empty box where the picture should be.
pub(super) fn uncropped(url: &str) -> String {
    let Some((base, options)) = url.rsplit_once('=') else {
        return url.to_string();
    };
    if !options.starts_with('w') {
        return url.to_string();
    }
    // `h` and then digits only: `hq` and the like are other options and stay.
    let is_height = |o: &str| {
        o.strip_prefix('h')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    };
    let kept: Vec<&str> = options
        .split('-')
        .filter(|o| !is_height(o) && !matches!(*o, "p" | "c") && !o.starts_with("dc"))
        .collect();
    format!("{base}={}", kept.join("-"))
}

pub(super) fn text_of(runs: &[Value]) -> Option<String> {
    let text: String = runs
        .iter()
        .filter_map(|r| r.get("text").and_then(Value::as_str))
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A release card (album, single, EP): its title links to the release, and its play button plays the whole of it
/// as a playlist. Made into a playlist tile so that it plays like any other.
pub(super) fn release_from_card(card: &Value) -> Option<PlaylistInfo> {
    card.pointer("/title/runs/0/navigationEndpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .filter(|id| id.starts_with("MPRE"))?;
    let id = card
        .pointer("/thumbnailOverlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchPlaylistEndpoint/playlistId")
        .and_then(Value::as_str)
        .and_then(plain_video_id)?;
    let title = card_title(card)?;
    let subtitle = text_of(runs_in(card, "/subtitle/runs")).unwrap_or_default();
    Some(PlaylistInfo {
        id: id.to_string(),
        title: title.to_string(),
        subtitle,
        thumbnail: best_cover(
            card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        ),
    })
}

/// An artist card ("Fans might also like"): its title links to the artist's page.
pub(super) fn artist_from_card(card: &Value) -> Option<ArtistRef> {
    let (id, name) = runs_in(card, "/title/runs").iter().find_map(artist_run)?;
    Some(ArtistRef {
        id: id.to_string(),
        name: name.to_string(),
        subtitle: text_of(runs_in(card, "/subtitle/runs")).unwrap_or_default(),
        thumbnail: best_cover(
            card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        ),
        station: station_in_menu(card),
    })
}

/// The station a row's or card's menu starts ("Start mix", marked with the mix icon), when it has one.
pub(super) fn station_in_menu(item: &Value) -> Option<String> {
    item.pointer("/menu/menuRenderer/items")?
        .as_array()?
        .iter()
        .filter_map(|i| i.get("menuNavigationItemRenderer"))
        .filter(|i| i.pointer("/icon/iconType").and_then(Value::as_str) == Some("MIX"))
        .find_map(|i| {
            i.pointer("/navigationEndpoint/watchPlaylistEndpoint/playlistId")
                .and_then(Value::as_str)
        })
        .filter(|id| check_station_id(id).is_ok())
        .map(str::to_string)
}

/// An artist's page, from the answer to asking for it (`id` is the page that was asked for).
///
/// Like Explore, a shelf is recognised by what its cards are, not by its title: cards that play a music video make
/// a shelf of songs, cards that open a release a shelf of releases, cards that open a playlist a shelf of playlists,
/// and cards that open an artist the "similar artists". The page has a name and nothing else is required: an
/// artist with no biography or no videos simply has fewer parts.
pub fn parse_artist(body: &str, id: &str) -> Result<ArtistInfo, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let header = v
        .pointer("/header/musicImmersiveHeaderRenderer")
        .or_else(|| v.pointer("/header/musicVisualHeaderRenderer"))
        .ok_or_else(|| SourceError::Parse("the artist page has an unexpected layout".into()))?;
    let name = text_of(runs_in(header, "/title/runs"))
        .ok_or_else(|| SourceError::Parse("the artist page has no name".into()))?;
    let sections = v
        .pointer(EXPLORE_SECTIONS)
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("the artist page has an unexpected layout".into()))?;
    let mut page = ArtistInfo {
        id: id.to_string(),
        name,
        banner: banner_of(header.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")),
        audience: text_of(runs_in(header, "/monthlyListenerCount/runs")),
        about: None,
        top: Vec::new(),
        shelves: Vec::new(),
        similar: Vec::new(),
        station: [
            "/startRadioButton/buttonRenderer/navigationEndpoint/watchEndpoint/playlistId",
            "/startRadioButton/buttonRenderer/navigationEndpoint/watchPlaylistEndpoint/playlistId",
        ]
        .iter()
        .find_map(|p| header.pointer(p).and_then(Value::as_str))
        .filter(|id| check_station_id(id).is_ok())
        .map(str::to_string),
    };
    for (i, section) in sections.iter().enumerate() {
        if let Some(shelf) = section.get("musicShelfRenderer") {
            let rows = shelf.get("contents").and_then(Value::as_array);
            for row in rows.into_iter().flatten() {
                if let Some(song) = row
                    .get("musicResponsiveListItemRenderer")
                    .and_then(song_from_row)
                    && !page.top.iter().any(|t| t.key == song.key)
                {
                    page.top.push(song);
                }
            }
        } else if let Some(shelf) = section.get("musicDescriptionShelfRenderer") {
            page.about = text_of(runs_in(shelf, "/description/runs"));
        } else if let Some(shelf) = section.get("musicCarouselShelfRenderer") {
            artist_shelf(shelf, i, &mut page);
        }
    }
    Ok(page)
}

/// One carousel of an artist page, put where its cards belong.
pub(super) fn artist_shelf(shelf: &Value, index: usize, page: &mut ArtistInfo) {
    let Some(title) = shelf
        .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title/runs/0/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
    else {
        return;
    };
    let items = shelf.get("contents").and_then(Value::as_array);
    let mut tracks: Vec<TrackInfo> = Vec::new();
    let mut lists: Vec<PlaylistInfo> = Vec::new();
    for card in items
        .into_iter()
        .flatten()
        .filter_map(|i| i.get("musicTwoRowItemRenderer"))
    {
        if let Some(artist) = artist_from_card(card) {
            if !page.similar.iter().any(|a| a.id == artist.id) {
                page.similar.push(artist);
            }
        } else if let Some(video) = video_from_card(card) {
            if !tracks.iter().any(|t| t.key == video.key) {
                tracks.push(video);
            }
        } else if let Some(list) = release_from_card(card).or_else(|| playlist_from_card(card))
            && !lists.iter().any(|l| l.id == list.id)
        {
            lists.push(list);
        }
    }
    let id = format!("artist-{index}");
    let title = title.to_string();
    if !tracks.is_empty() {
        tracks.truncate(SHELF_MAX);
        page.shelves.push(ExploreShelf::Songs { id, title, tracks });
    } else if !lists.is_empty() {
        lists.truncate(SHELF_MAX);
        page.shelves.push(ExploreShelf::Playlists {
            id,
            title,
            playlists: lists,
        });
    }
}
