//! Charts: top songs, videos and artists of a country or the world, and the countries offered.

use super::{
    ARTIST_PAGE_TYPE, EXPLORE_SECTIONS, SHELF_MAX, charts_body, check_artist_id, collect_keys,
    playlist_from_card, post, runs_in, runs_of, station_in_menu, text_of, thumbnail_of,
};
use crate::{ArtistRef, ChartCountry, Charts, ExploreShelf, PlaylistInfo, SourceError};
use serde_json::Value;
use std::time::SystemTime;

/// Asks `YouTube` Music for its charts (`country` as `ChartCountry::code`; `None`: the website's pick).
pub fn fetch_charts(endpoint: &str, country: Option<&str>) -> Result<Charts, SourceError> {
    if let Some(c) = country {
        check_country(c)?;
    }
    let body = post(endpoint, &charts_body(country, SystemTime::now()), "charts")?;
    parse_charts(&body)
}

/// A country code as the charts take it: two capital letters (`ZZ` is the world).
pub fn check_country(code: &str) -> Result<(), SourceError> {
    (code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()))
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not a country".into()))
}

/// The charts page: the countries of its picker (the one without a command to pick it is the one shown), then its
/// shelves top to bottom. Cards that open a playlist make a shelf of playlists (the video charts, the genre charts);
/// rows that open an artist make a ranked shelf of artists. Podcast shows and anything else are not shown.
pub fn parse_charts(body: &str) -> Result<Charts, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let sections = v
        .pointer(EXPLORE_SECTIONS)
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("the charts page has an unexpected layout".into()))?;
    let mut options = Vec::new();
    collect_keys(&v, &["musicMultiSelectMenuItemRenderer"], &mut options);
    let mut country = None;
    let mut countries: Vec<ChartCountry> = Vec::new();
    for option in options {
        let (Some(name), Some(code)) = (
            text_of(runs_in(option, "/title/runs")),
            option
                .get("formItemEntityKey")
                .and_then(Value::as_str)
                .and_then(country_of_key),
        ) else {
            continue;
        };
        if countries.iter().any(|c| c.code == code) {
            continue;
        }
        let c = ChartCountry { code, name };
        if option.get("selectedCommand").is_none() && country.is_none() {
            country = Some(c.clone());
        }
        countries.push(c);
    }
    let mut shelves = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let Some(shelf) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let Some(title) = text_of(runs_in(
            shelf,
            "/header/musicCarouselShelfBasicHeaderRenderer/title/runs",
        )) else {
            continue;
        };
        let items = shelf.get("contents").and_then(Value::as_array);
        let mut playlists: Vec<PlaylistInfo> = Vec::new();
        let mut artists: Vec<ArtistRef> = Vec::new();
        for item in items.into_iter().flatten() {
            if let Some(p) = item
                .get("musicTwoRowItemRenderer")
                .and_then(playlist_from_card)
            {
                if !playlists.iter().any(|x| x.id == p.id) {
                    playlists.push(p);
                }
            } else if let Some(a) = item
                .get("musicResponsiveListItemRenderer")
                .and_then(artist_from_row)
                && !artists.iter().any(|x| x.id == a.id)
            {
                artists.push(a);
            }
        }
        let id = format!("charts-{i}");
        if !playlists.is_empty() {
            playlists.truncate(SHELF_MAX);
            shelves.push(ExploreShelf::Playlists {
                id,
                title,
                playlists,
            });
        } else if !artists.is_empty() {
            artists.truncate(CHART_ARTISTS_MAX);
            shelves.push(ExploreShelf::Artists { id, title, artists });
        }
    }
    if shelves.is_empty() {
        return Err(SourceError::Parse("the charts page lists nothing".into()));
    }
    Ok(Charts {
        country,
        countries,
        shelves,
    })
}

/// The charts rank this many artists; all are kept.
pub(super) const CHART_ARTISTS_MAX: usize = 50;

/// A ranked artist row: it opens the artist's page; its second line is the audience ("254K subscribers").
pub(super) fn artist_from_row(row: &Value) -> Option<ArtistRef> {
    let browse = row.pointer("/navigationEndpoint/browseEndpoint")?;
    let id = browse.get("browseId")?.as_str()?;
    let page = browse
        .pointer(
            "/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType",
        )?
        .as_str()?;
    if page != ARTIST_PAGE_TYPE || check_artist_id(id).is_err() {
        return None;
    }
    let columns = row.get("flexColumns")?.as_array()?;
    Some(ArtistRef {
        id: id.to_string(),
        name: text_of(runs_of(columns, 0))?,
        subtitle: text_of(runs_of(columns, 1)).unwrap_or_default(),
        thumbnail: thumbnail_of(row),
        station: station_in_menu(row),
    })
}

/// The country code inside a picker option's key. The key is base64 of a small protobuf message whose text reads
/// `explore_charts_country_menu_<digits><code>`; the two capital letters after the digits are the code.
pub(super) fn country_of_key(key: &str) -> Option<String> {
    const MARK: &[u8] = b"explore_charts_country_menu_";
    let bytes = base64_decode(&key.replace("%3D", "="))?;
    let at = bytes.windows(MARK.len()).position(|w| w == MARK)? + MARK.len();
    let rest = &bytes[at..];
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let code = rest.get(digits..digits + 2)?;
    let code = std::str::from_utf8(code).ok()?;
    check_country(code).ok()?;
    Some(code.to_string())
}

/// Standard or URL-safe base64, padded or not; `None` for anything else.
pub(super) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
    let text = text.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| STANDARD_NO_PAD.decode(text))
        .ok()
}
