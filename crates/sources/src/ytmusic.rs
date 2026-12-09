//! Songs search straight from `YouTube` Music: the same request its website makes for the "Songs" tab.
//!
//! Why not yt-dlp for this: yt-dlp's `YouTube` Music search page lists only a bare title per row (no artist, no
//! length), so Pyxee used to throw that list away and show the ordinary `YouTube` *video* search instead: lyric
//! videos, live clips and covers under "Songs". This asks `YouTube` Music itself for its Songs section, whose rows
//! carry the artist, album and length.
//!
//! Nothing here is required: any failure but a rate limit makes the caller fall back to the yt-dlp flow.
//!
//! The same website request, pointed at its `browse` endpoint, also gives the Explore page: trending songs, new
//! albums and singles, new music videos. The shapes read here follow what the website sends (and what the
//! open-source `ytmusicapi` reads from it). Every piece is optional, so a shelf the website reshapes is left out
//! rather than failing the page.

use crate::{
    AlbumInfo, ArtistInfo, ArtistRef, ChartCountry, Charts, ExploreShelf, GenreInfo, PlaylistInfo,
    SearchFilter, SearchItem, SourceError, TrackAlbum, TrackInfo, UNKNOWN_ARTIST,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ureq::http::header::{CONTENT_TYPE, COOKIE, ORIGIN, USER_AGENT as USER_AGENT_HEADER};

pub const ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
/// The environment variable (developer builds only) that turns the direct requests of this module off.
pub const ENV_VAR: &str = "PYXEE_YTMUSIC_DIRECT";

/// Reads the on/off switch: `1`, `on`, `true` or `yes` is on, `0`, `off`, `false` or `no` is off (any case).
pub fn parse_switch(value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Ok(true),
        "0" | "off" | "false" | "no" => Ok(false),
        other => Err(format!("use 0 or 1 (or off or on), not \"{other}\"")),
    }
}

/// Whether Pyxee may make the direct requests of this module (songs search and Explore). On unless the setting
/// says off; an empty or unreadable value keeps the default, which is on.
pub fn direct_requests_allowed(setting: Option<&str>) -> bool {
    match setting.map(str::trim).filter(|v| !v.is_empty()) {
        None => true,
        Some(v) => parse_switch(v).unwrap_or_else(|e| {
            log::warn!("{ENV_VAR}: {e}; leaving the direct YouTube Music requests on");
            true
        }),
    }
}

/// [`direct_requests_allowed`] for the environment.
#[must_use]
pub fn direct_requests_allowed_from_env() -> bool {
    direct_requests_allowed(std::env::var(ENV_VAR).ok().as_deref())
}

/// The setting that turns the search-box suggestions on (they ask Google for completions of what is being typed, so they
/// are off unless asked for: nothing the listener types leaves the app before a search is submitted).
pub const SUGGESTIONS_ENV_VAR: &str = "PYXEE_SUGGESTIONS";

/// Whether the search box may ask for suggestions: off unless the setting says on (an empty or unreadable value keeps
/// the default, which is off).
pub fn suggestions_allowed(setting: Option<&str>) -> bool {
    match setting.map(str::trim).filter(|v| !v.is_empty()) {
        None => false,
        Some(v) => parse_switch(v).unwrap_or_else(|e| {
            log::warn!("{SUGGESTIONS_ENV_VAR}: {e}; leaving the suggestions off");
            false
        }),
    }
}

/// [`suggestions_allowed`] for the environment.
#[must_use]
pub fn suggestions_allowed_from_env() -> bool {
    suggestions_allowed(std::env::var(SUGGESTIONS_ENV_VAR).ok().as_deref())
}

/// The website's request for a page (Explore here).
pub const BROWSE_ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/browse?prettyPrint=false";
/// The page behind the website's Explore tab.
const EXPLORE_PAGE: &str = "FEmusic_explore";
/// The page behind the website's "Moods & genres" button, and the page of one of its genres (asked for with the
/// `params` token from the first).
const GENRES_PAGE: &str = "FEmusic_moods_and_genres";
const GENRE_PAGE: &str = "FEmusic_moods_and_genres_category";
/// The page behind the website's Charts button; a country is picked with `formData.selectedValues`.
const CHARTS_PAGE: &str = "FEmusic_charts";
/// How the website names the whole world among the charts' countries.
pub const WORLD: &str = "ZZ";
/// The website's `next` endpoint, which answers with the songs that follow a song (its radio).
pub const NEXT_ENDPOINT: &str = "https://music.youtube.com/youtubei/v1/next?prettyPrint=false";
/// What the website asks for to get a radio rather than the plain queue of one song (what `ytmusicapi` calls radio).
const RADIO_PARAMS: &str = "wAEB";
/// A radio with fewer songs than this (an obscure upload) is used as it is, videos included, so autoplay does not dry up.
const RADIO_MIN_SONGS: usize = 3;
/// How the website marks a row that is an audio track (a song, as opposed to a music video or an upload).
const SONG_VIDEO_TYPE: &str = "MUSIC_VIDEO_TYPE_ATV";
/// The prefix of the id of the radio `YouTube` Music makes for a song (`RDAMVM<video id>`).
const AUTOMIX: &str = "AMVM";

/// Shelves longer than this are cut: a row on a page, not a catalogue.
const SHELF_MAX: usize = 20;
/// A playlist's first page holds about this many songs; that is what is played.
pub const PLAYLIST_MAX: usize = 100;

/// The website's own filter value for its "Songs" tab.
const SONGS_PARAMS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
/// The values of its other tabs, as the open-source `ytmusicapi` writes them (the part after `EgWKAQ` names the tab).
/// None of them is relied on: a tab that answers with nothing is asked again without a filter (see `fetch_search`).
const VIDEOS_PARAMS: &str = "EgWKAQIQAWoMEA4QChADEAQQCRAF";
const ARTISTS_PARAMS: &str = "EgWKAQIgAWoMEA4QChADEAQQCRAF";
const PLAYLISTS_PARAMS: &str = "Eg-KAQwIABAAGAAgACgBMABqChAEEAMQCRAFEAo%3D";
const ALBUMS_PARAMS: &str = "EgWKAQIYAWoMEA4QChADEAQQCRAF";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const TIMEOUT: Duration = Duration::from_secs(10);

/// What the `YouTube` Music web client reports as its version: `1.<yesterday as YYYYMMDD>.01.00`. A recent date is
/// what it accepts; a stale one is what gets a client turned away.
fn client_version(now: SystemTime) -> String {
    let days = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400);
    let (y, m, d) = civil_from_days(days as i64 - 1);
    format!("1.{y:04}{m:02}{d:02}.01.00")
}

/// Calendar date (UTC) of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn context(now: SystemTime) -> Value {
    json!({
        "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": client_version(now),
            "hl": "en",
        }
    })
}

#[must_use]
pub fn request_body(query: &str, now: SystemTime) -> String {
    search_body(query, Some(SONGS_PARAMS), now)
}

/// A search request: with `params` one of the website's tabs, without the page that mixes every kind of result.
fn search_body(query: &str, params: Option<&str>, now: SystemTime) -> String {
    let mut body = json!({
        "context": context(now),
        "query": query,
    });
    if let (Some(params), Some(map)) = (params, body.as_object_mut()) {
        map.insert("params".into(), Value::from(params));
    }
    body.to_string()
}

#[must_use]
pub fn explore_body(now: SystemTime) -> String {
    json!({
        "context": context(now),
        "browseId": EXPLORE_PAGE,
    })
    .to_string()
}

#[must_use]
pub fn genres_body(now: SystemTime) -> String {
    json!({
        "context": context(now),
        "browseId": GENRES_PAGE,
    })
    .to_string()
}

#[must_use]
pub fn genre_body(params: &str, now: SystemTime) -> String {
    json!({
        "context": context(now),
        "browseId": GENRE_PAGE,
        "params": params,
    })
    .to_string()
}

#[must_use]
pub fn playlist_body(id: &str, now: SystemTime) -> String {
    json!({
        "context": context(now),
        "browseId": format!("VL{id}"),
    })
    .to_string()
}

#[must_use]
pub fn radio_body(id: &str, now: SystemTime) -> String {
    json!({
        "context": context(now),
        "videoId": id,
        "playlistId": format!("RD{AUTOMIX}{id}"),
        "params": RADIO_PARAMS,
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
        "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
    })
    .to_string()
}

/// The songs of a station: an artist's (`RDEM...`) or a playlist's radio (`RDAMPL<playlist id>`), asked of `next` with
/// no song to start from.
#[must_use]
pub fn station_body(id: &str, now: SystemTime) -> String {
    json!({
        "context": context(now),
        "playlistId": id,
        "params": RADIO_PARAMS,
        "enablePersistentPlaylistPanel": true,
        "isAudioOnly": true,
    })
    .to_string()
}

/// The charts page, for `country` when one is given (else the website picks one from the network).
#[must_use]
pub fn charts_body(country: Option<&str>, now: SystemTime) -> String {
    let mut body = json!({
        "context": context(now),
        "browseId": CHARTS_PAGE,
    });
    if let (Some(country), Some(map)) = (country, body.as_object_mut()) {
        map.insert("formData".into(), json!({ "selectedValues": [country] }));
    }
    body.to_string()
}

#[must_use]
pub fn artist_body(id: &str, now: SystemTime) -> String {
    json!({
        "context": context(now),
        "browseId": id,
    })
    .to_string()
}

/// One POST to the website's own API, answered with the body text. `what` names the request in an error.
fn post(endpoint: &str, body: &str, what: &str) -> Result<String, SourceError> {
    // Every one of these is a question (search, browse, next): asking twice changes nothing, so a connection that
    // the server closed while it sat idle is simply tried again (ureq 3 does not do that by itself).
    let agent = crate::net::agent();
    let answer = pyxee_net::retry_stale(|| {
        agent
            .post(endpoint)
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .header(USER_AGENT_HEADER, USER_AGENT)
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, "https://music.youtube.com")
            // The consent cookie the website sets once its banner is answered; without it some regions get a page.
            .header(COOKIE, "SOCS=CAI")
            .send(body)
    });
    match answer {
        Ok(mut r) => r
            .body_mut()
            .with_config()
            .limit(crate::net::MAX_ANSWER_BYTES)
            .read_to_string()
            .map_err(|e| SourceError::Failed(e.to_string())),
        // Only a real "slow down" is allowed to stop the other ways of searching; a 403 here may be this
        // endpoint alone.
        Err(ureq::Error::StatusCode(429)) => Err(SourceError::RateLimited),
        Err(ureq::Error::StatusCode(c)) => Err(SourceError::Failed(format!(
            "YouTube Music {what} failed (HTTP {c})"
        ))),
        Err(_) => Err(SourceError::Offline),
    }
}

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
fn wanted(items: Vec<SearchItem>, filter: SearchFilter) -> Vec<SearchItem> {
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
fn walk(value: &Value, visit: &mut impl FnMut(&str, &Value)) {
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

/// An artist's channel id (`UC...`): it goes into a request body, so nothing else is let through.
pub fn check_artist_id(id: &str) -> Result<(), SourceError> {
    (id.starts_with("UC") && plain_video_id(id).is_some())
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not an artist id".into()))
}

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

fn radio_row(row: &Value) -> Option<(TrackInfo, bool)> {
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
const VIDEO_WORDS: &[&str] = &[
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
fn is_video_note(inner: &str) -> bool {
    let words = plain_words(inner);
    let mut parts = words.split(' ').filter(|w| !w.is_empty());
    let Some(first) = parts.clone().next() else {
        return true;
    };
    matches!(first, "feat" | "ft" | "featuring") || parts.all(|w| VIDEO_WORDS.contains(&w))
}

/// A title reduced to what names the recording: video notes dropped (see `is_video_note`), then `plain_words`.
fn recording_title(title: &str) -> String {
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
fn plain_words(text: &str) -> String {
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
fn pick_radio(rows: Vec<(TrackInfo, bool)>, seed_id: &str, count: usize) -> Vec<TrackInfo> {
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

const PLAYLIST_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_PLAYLIST";
const ALBUM_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_ALBUM";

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
fn item_from_row(row: &Value) -> Option<SearchItem> {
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
fn collect_keys<'a>(v: &'a Value, keys: &[&str], out: &mut Vec<&'a Value>) {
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

fn runs_of(columns: &[Value], index: usize) -> &[Value] {
    columns
        .get(index)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The text of a row's detail line cut at its " • " separators, each piece with whether any part of it links
/// somewhere (artists and albums do; a type label or a length does not).
fn segments(runs: &[Value]) -> Vec<(String, bool)> {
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
fn album_in(runs: &[Value]) -> Option<TrackAlbum> {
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
fn is_release_id(id: &str) -> bool {
    id.len() <= 64
        && id.starts_with("MPREb_")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `3:45` or `1:02:03` as milliseconds.
fn clock_ms(text: &str) -> Option<u64> {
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

// ------------------------------------------------------------------ Explore

const EXPLORE_SECTIONS: &str = "/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents";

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

// ------------------------------------------------------------------ genres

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
fn is_token(text: &str) -> bool {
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
fn playlist_from_card(card: &Value) -> Option<PlaylistInfo> {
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

fn runs_in<'a>(card: &'a Value, pointer: &str) -> &'a [Value] {
    card.pointer(pointer)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn card_title(card: &Value) -> Option<&str> {
    card.pointer("/title/runs/0/text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// A music video card: its title links to the video, its subtitle reads `Artist • 46M views`.
fn video_from_card(card: &Value) -> Option<TrackInfo> {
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
fn album_from_card(card: &Value) -> Option<AlbumInfo> {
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

// ------------------------------------------------------------------ artists

const ARTIST_PAGE_TYPE: &str = "MUSIC_PAGE_TYPE_ARTIST";

/// `(id, name)` of the run if it links to an artist page.
fn artist_run(run: &Value) -> Option<(&str, &str)> {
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
fn banner_of(thumbnails: Option<&Value>) -> Option<String> {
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
fn uncropped(url: &str) -> String {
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

fn text_of(runs: &[Value]) -> Option<String> {
    let text: String = runs
        .iter()
        .filter_map(|r| r.get("text").and_then(Value::as_str))
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A release card (album, single, EP): its title links to the release, and its play button plays the whole of it
/// as a playlist. Made into a playlist tile so that it plays like any other.
fn release_from_card(card: &Value) -> Option<PlaylistInfo> {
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
fn artist_from_card(card: &Value) -> Option<ArtistRef> {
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
fn station_in_menu(item: &Value) -> Option<String> {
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
fn pick_station(rows: Vec<(TrackInfo, bool)>, count: usize) -> Vec<TrackInfo> {
    let only_songs = rows.iter().filter(|(_, song)| *song).count() >= RADIO_MIN_SONGS.min(count);
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter(|(_, song)| !only_songs || *song)
        .filter(|(t, _)| seen.insert(t.key.clone()))
        .map(|(t, _)| t)
        .take(count)
        .collect()
}

// ------------------------------------------------------------------ charts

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
const CHART_ARTISTS_MAX: usize = 50;

/// A ranked artist row: it opens the artist's page; its second line is the audience ("254K subscribers").
fn artist_from_row(row: &Value) -> Option<ArtistRef> {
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
fn country_of_key(key: &str) -> Option<String> {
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
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
    let text = text.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(text)
        .or_else(|_| STANDARD_NO_PAD.decode(text))
        .ok()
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
fn artist_shelf(shelf: &Value, index: usize, page: &mut ArtistInfo) {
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

/// A genre token (`genre_get`'s argument) in the shape `parse_genres` hands out; anything else is refused.
pub fn check_genre_token(params: &str) -> Result<(), SourceError> {
    is_token(params)
        .then_some(())
        .ok_or_else(|| SourceError::Failed("that is not a genre token".into()))
}

/// A playlist id in the shape `YouTube` uses; anything else is refused.
pub fn check_playlist_id(id: &str) -> Result<(), SourceError> {
    plain_video_id(id)
        .map(drop)
        .ok_or_else(|| SourceError::Failed("that is not a playlist id".into()))
}

/// A plain video id (see `key::is_video_id`): it goes into a URL later, so nothing else is let through.
fn plain_video_id(id: &str) -> Option<&str> {
    crate::key::is_video_id(id).then_some(id)
}

/// Where a list row keeps the song it plays. Search rows say it in `playlistItemData`; rows on a page (Explore) link
/// their title to the song or carry it on the cover's play button.
fn row_video_id(row: &Value) -> Option<&str> {
    [
        "/playlistItemData/videoId",
        "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId",
        "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
    ]
    .iter()
    .find_map(|p| row.pointer(p).and_then(Value::as_str))
    .and_then(plain_video_id)
}

const PODCAST_EPISODE: &str = "MUSIC_VIDEO_TYPE_PODCAST_EPISODE";

/// Podcast episodes sit among the songs on some pages; they are not music.
fn is_podcast_episode(row: &Value) -> bool {
    row.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/watchEndpointMusicSupportedConfigs/watchEndpointMusicConfig/musicVideoType")
        .and_then(Value::as_str)
        == Some(PODCAST_EPISODE)
}

fn song_from_row(row: &Value) -> Option<TrackInfo> {
    let id = row_video_id(row)?;
    if is_podcast_episode(row) {
        return None;
    }
    let columns = row.get("flexColumns")?.as_array()?;
    let title = runs_of(columns, 0)
        .first()?
        .get("text")?
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())?;
    let mut details = segments(runs_of(columns, 1));
    // Rows listed under "Top result" lead with their type; the Songs tab does not, but this is cheap to allow.
    if details.len() > 1 && matches!(details[0].0.trim(), "Song" | "Video") && !details[0].1 {
        details.remove(0);
    }
    let duration_ms = details.last().and_then(|(t, _)| clock_ms(t)).or_else(|| {
        row.pointer("/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text")
            .and_then(Value::as_str)
            .and_then(clock_ms)
    });
    let artist = details
        .first()
        .map(|(t, _)| t.trim())
        .filter(|t| !t.is_empty() && clock_ms(t).is_none())
        .map_or_else(|| UNKNOWN_ARTIST.to_string(), str::to_string);
    Some(TrackInfo {
        key: crate::key::youtube(id),
        title: title.to_string(),
        artist,
        duration_ms,
        thumbnail: thumbnail_of(row),
        // Search rows name the album in the detail line (`Artist • Album • 3:45`), playlist and artist-page rows in a
        // column of its own: whichever column links to a release.
        album: (1..columns.len()).find_map(|i| album_in(runs_of(columns, i))),
    })
}

/// The largest cover offered, asked for at a size that does not look soft in a list.
fn thumbnail_of(row: &Value) -> Option<String> {
    best_cover(row.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails"))
}

fn best_cover(thumbnails: Option<&Value>) -> Option<String> {
    thumbnails?
        .as_array()?
        .iter()
        .filter_map(|t| {
            let url = t.get("url")?.as_str().filter(|u| !u.is_empty())?;
            Some((url, t.get("width").and_then(Value::as_u64).unwrap_or(0)))
        })
        .max_by_key(|(_, w)| *w)
        .map(|(u, _)| enlarge(&u.replacen("http://", "https://", 1)))
        .filter(|u| crate::cover::is_cover_host(u))
}

/// The host of an `http(s)` address, lower-cased, without user info or port.
fn host_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Google's image hosts take the size from the URL (`...=w60-h60-l90-rj`): ask for a larger square. Anything
/// else is returned unchanged.
fn enlarge(url: &str) -> String {
    const SIZE: u32 = 544;
    let hosted = host_of(url).is_some_and(|h| {
        ["googleusercontent.com", "ggpht.com"]
            .iter()
            .any(|d| h == *d || h.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
    });
    let Some(at) = url.rfind("=w").filter(|_| hosted) else {
        return url.to_string();
    };
    let rest = &url[at + 2..];
    let width_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let Some(after_width) = rest[width_len..]
        .strip_prefix("-h")
        .filter(|_| width_len > 0)
    else {
        return url.to_string();
    };
    let height_len = after_width.bytes().take_while(u8::is_ascii_digit).count();
    if height_len == 0 {
        return url.to_string();
    }
    format!(
        "{}=w{SIZE}-h{SIZE}{}",
        &url[..at],
        &after_width[height_len..]
    )
}

#[cfg(test)]
pub(crate) mod testserver {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    /// A one-request local HTTP server: answers with `status` and `body`, and reports the request it got
    /// (head and body as one string). Returns the URL to call.
    pub fn once(status: u16, body: &str) -> (String, Receiver<String>) {
        many(&[(status, body)])
    }

    /// A local HTTP server that answers the requests it gets one after the other with the given `(status, body)`
    /// pairs, and reports each request (head and body as one string). Returns the URL to call.
    pub fn many(answers: &[(u16, &str)]) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/youtubei/v1/search",
            listener.local_addr().unwrap()
        );
        let (tx, rx) = channel();
        let answers: Vec<(u16, String)> = answers
            .iter()
            .map(|(s, b)| (*s, (*b).to_string()))
            .collect();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let Ok((mut conn, _)) = listener.accept() else {
                    return;
                };
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                let (head_end, length) = loop {
                    let n = conn.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break (got.len(), 0);
                    }
                    got.extend_from_slice(&buf[..n]);
                    if let Some(pos) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&got[..pos]).to_lowercase();
                        let length = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (pos + 4, length);
                    }
                };
                while got.len() < head_end + length {
                    let n = conn.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                }
                let _ = tx.send(String::from_utf8_lossy(&got).to_string());
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = conn.write_all(reply.as_bytes());
            }
        });
        (url, rx)
    }
}

#[cfg(test)]
// The JSON fixtures take their rows by value so that the call sites read like the literals they build.
#[allow(clippy::needless_pass_by_value)]
mod tests {
    use super::*;

    fn text_run(t: &str) -> Value {
        json!({ "text": t })
    }

    fn link_run(t: &str) -> Value {
        json!({ "text": t, "navigationEndpoint": { "browseEndpoint": { "browseId": "UC1" } } })
    }

    /// A run that opens a release page, as song rows link their album.
    fn album_run(t: &str, id: &str) -> Value {
        json!({ "text": t, "navigationEndpoint": { "browseEndpoint": {
            "browseId": id,
            "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": {
                "pageType": "MUSIC_PAGE_TYPE_ALBUM"
            } }
        } } })
    }

    fn row(id: Option<&str>, title: &str, details: Vec<Value>) -> Value {
        let mut item = json!({
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ text_run(title) ] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": details } } },
            ],
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", "width": 60 },
                { "url": "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj", "width": 120 },
            ] } } },
        });
        if let Some(id) = id {
            item["playlistItemData"] = json!({ "videoId": id });
        }
        json!({ "musicResponsiveListItemRenderer": item })
    }

    fn answer(rows: Vec<Value>) -> String {
        json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows } } ] }
        } } } ] } } })
        .to_string()
    }

    fn tracks(body: &str) -> Vec<TrackInfo> {
        parse_songs(body)
            .unwrap()
            .into_iter()
            .map(|i| match i {
                SearchItem::Track(t) => t,
                other => panic!("not a track: {other:?}"),
            })
            .collect()
    }

    fn song(id: &str, title: &str, artist: &str, album: &str, length: &str) -> Value {
        row(
            Some(id),
            title,
            vec![
                link_run(artist),
                text_run(" • "),
                album_run(album, "MPREb_album"),
                text_run(" • "),
                text_run(length),
            ],
        )
    }

    #[test]
    fn a_song_row_gives_title_artist_length_and_a_large_cover() {
        let t = tracks(&answer(vec![song(
            "abc12345678",
            "Neon Harbor",
            "Lowtide",
            "Night Shift",
            "3:45",
        )]));
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].key, "yt:abc12345678");
        assert_eq!(t[0].title, "Neon Harbor");
        assert_eq!(t[0].artist, "Lowtide");
        assert_eq!(t[0].duration_ms, Some(225_000));
        assert_eq!(
            t[0].thumbnail.as_deref(),
            Some("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj")
        );
        assert_eq!(
            t[0].album,
            Some(TrackAlbum {
                title: "Night Shift".into(),
                id: Some("MPREb_album".into())
            })
        );
    }

    #[test]
    fn a_song_rows_album_is_the_run_that_opens_a_release_in_any_column() {
        // A playlist or artist-page row: title, artist, then the album in a column of its own.
        let mut in_column = row(
            Some("abc12345678"),
            "Neon Harbor",
            vec![link_run("Lowtide")],
        );
        in_column["musicResponsiveListItemRenderer"]["flexColumns"].as_array_mut().unwrap().push(json!({
            "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ album_run("Night Shift", "MPREb_ns") ] } }
        }));
        // A video row links only its channel: no album.
        let video = row(
            Some("vid12345678"),
            "Live at the pier",
            vec![
                link_run("Lowtide"),
                text_run(" • "),
                text_run("2.1M views"),
                text_run(" • "),
                text_run("4:01"),
            ],
        );
        // A release link without the album mark still counts by its id; an id that is not plain is not kept.
        let unmarked = row(
            Some("unm12345678"),
            "B-side",
            vec![
                link_run("Lowtide"),
                text_run(" • "),
                json!({ "text": "Rarities", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_r" } } }),
            ],
        );
        let odd = row(
            Some("odd12345678"),
            "Odd",
            vec![
                link_run("Lowtide"),
                text_run(" • "),
                album_run("Strange", "MPREb_../x"),
            ],
        );
        let t = tracks(&answer(vec![in_column, video, unmarked, odd]));
        let albums: Vec<Option<(&str, Option<&str>)>> = t
            .iter()
            .map(|t| {
                t.album
                    .as_ref()
                    .map(|a| (a.title.as_str(), a.id.as_deref()))
            })
            .collect();
        assert_eq!(
            albums,
            [
                Some(("Night Shift", Some("MPREb_ns"))),
                None,
                Some(("Rarities", Some("MPREb_r"))),
                Some(("Strange", None)),
            ]
        );
    }

    #[test]
    fn several_artists_are_kept_as_the_website_writes_them() {
        let details = vec![
            link_run("Ana"),
            text_run(", "),
            link_run("Ben"),
            text_run(" & "),
            link_run("Cy"),
            text_run(" • "),
            link_run("Album"),
            text_run(" • "),
            text_run("1:02:03"),
        ];
        let t = tracks(&answer(vec![row(Some("duet0000001"), "Duet", details)]));
        assert_eq!(t[0].artist, "Ana, Ben & Cy");
        assert_eq!(t[0].duration_ms, Some(3_723_000));
    }

    #[test]
    fn a_leading_type_label_is_not_taken_for_the_artist() {
        let details = vec![
            text_run("Song"),
            text_run(" • "),
            link_run("Lowtide"),
            text_run(" • "),
            link_run("Album"),
            text_run(" • "),
            text_run("2:10"),
        ];
        let t = tracks(&answer(vec![row(Some("lab00000001"), "Label", details)]));
        assert_eq!(t[0].artist, "Lowtide");
        assert_eq!(t[0].duration_ms, Some(130_000));
    }

    #[test]
    fn rows_without_a_playable_id_or_title_are_skipped_and_repeats_are_dropped() {
        let t = tracks(&answer(vec![
            song("one00000001", "One", "A", "X", "1:00"),
            row(None, "No id", vec![link_run("A")]),
            song("bad id/..", "Bad id", "A", "X", "1:00"),
            song("one00000001", "One again", "A", "X", "1:00"),
            row(Some("notitle0001"), "  ", vec![link_run("A")]),
            song("two00000002", "Two", "B", "Y", "2:00"),
        ]));
        let keys: Vec<&str> = t.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["yt:one00000001", "yt:two00000002"]);
    }

    #[test]
    fn a_row_with_no_artist_or_length_still_lists_with_what_it_has() {
        let t = tracks(&answer(vec![row(Some("bare0000001"), "Bare", vec![])]));
        assert_eq!(t[0].artist, UNKNOWN_ARTIST);
        assert_eq!(t[0].duration_ms, None);
        let t = tracks(&answer(vec![row(
            Some("len00000001"),
            "Only a length",
            vec![text_run("4:00")],
        )]));
        assert_eq!(t[0].artist, UNKNOWN_ARTIST);
        assert_eq!(t[0].duration_ms, Some(240_000));
    }

    #[test]
    fn other_shelves_and_unexpected_answers_do_not_break_parsing() {
        assert_eq!(tracks("{}"), [] as [TrackInfo; 0]);
        assert_eq!(
            tracks(r#"{"contents":{"x":[{"musicShelfRenderer":{}}]}}"#),
            [] as [TrackInfo; 0]
        );
        assert!(matches!(parse_songs("<html>"), Err(SourceError::Parse(_))));
    }

    #[test]
    fn clock_text_is_read_strictly() {
        assert_eq!(clock_ms("0:59"), Some(59_000));
        assert_eq!(clock_ms(" 12:05 "), Some(725_000));
        for bad in ["", "3", "3:7x", "3:60", "1:2:3:4", "0:00", "Album", "1:002"] {
            assert_eq!(clock_ms(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn covers_are_enlarged_only_on_googles_image_hosts_in_the_known_shape() {
        assert_eq!(
            enlarge("https://lh3.googleusercontent.com/x=w226-h226-l90-rj"),
            "https://lh3.googleusercontent.com/x=w544-h544-l90-rj"
        );
        assert_eq!(
            enlarge("https://yt3.ggpht.com/y=w60-h60"),
            "https://yt3.ggpht.com/y=w544-h544"
        );
        for same in [
            "https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=-oaymw=w60-h60",
            "https://lh3.googleusercontent.com/x=s120",
            "https://lh3.googleusercontent.com/x=w60",
            "https://lh3.googleusercontent.com/x=w-h60",
            "https://lh3.googleusercontent.com/x=w60-h",
        ] {
            assert_eq!(enlarge(same), same);
        }
    }

    #[test]
    #[expect(
        clippy::duration_suboptimal_units,
        reason = "Unix timestamps are read in seconds"
    )]
    fn the_client_version_is_yesterdays_date() {
        // 2026-10-21 15:30 UTC
        let now = UNIX_EPOCH + Duration::from_secs(1_792_596_600);
        assert_eq!(client_version(now), "1.20261020.01.00");
        // The first day of a year and a leap day.
        let jan1 = UNIX_EPOCH + Duration::from_secs(1_767_225_600 + 3600); // 2026-01-01 01:00
        assert_eq!(client_version(jan1), "1.20251231.01.00");
        let mar1 = UNIX_EPOCH + Duration::from_secs(1_709_251_200 + 3600); // 2024-03-01 01:00
        assert_eq!(client_version(mar1), "1.20240229.01.00");
        assert_eq!(client_version(UNIX_EPOCH), "1.19691231.01.00");
    }

    #[test]
    fn the_request_asks_for_the_songs_tab_with_the_query() {
        let body: Value = serde_json::from_str(&request_body("low tide", UNIX_EPOCH)).unwrap();
        assert_eq!(body["query"], "low tide");
        assert_eq!(body["params"], SONGS_PARAMS);
        assert_eq!(body["context"]["client"]["clientName"], "WEB_REMIX");
    }

    #[test]
    fn fetching_posts_the_query_and_returns_the_songs_up_to_the_limit() {
        let rows = (0..5)
            .map(|i| {
                song(
                    &format!("id{i:09}"),
                    &format!("Song {i}"),
                    "Lowtide",
                    "LP",
                    "3:00",
                )
            })
            .collect();
        let (url, request) = testserver::once(200, &answer(rows));
        let items = fetch_songs(&url, "low tide", 3).unwrap();
        assert_eq!(items.len(), 3);
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sent.starts_with("POST /youtubei/v1/search"), "{sent}");
        assert!(
            sent.contains(SONGS_PARAMS) && sent.contains("low tide"),
            "{sent}"
        );
        assert!(sent.to_lowercase().contains("socs=cai"), "{sent}");
    }

    #[test]
    fn http_failures_are_told_apart() {
        let (url, _) = testserver::once(429, "{}");
        assert_eq!(fetch_songs(&url, "x", 5), Err(SourceError::RateLimited));
        let (url, _) = testserver::once(403, "{}");
        assert!(matches!(
            fetch_songs(&url, "x", 5),
            Err(SourceError::Failed(_))
        ));
        let (url, _) = testserver::once(200, "<html>");
        assert!(matches!(
            fetch_songs(&url, "x", 5),
            Err(SourceError::Parse(_))
        ));
        // Nothing is listening on a port that was just released.
        let gone = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/", l.local_addr().unwrap())
        };
        assert_eq!(fetch_songs(&gone, "x", 5), Err(SourceError::Offline));
    }

    // ------------------------------------------------------------- Explore

    fn carousel(title: &str, items: Vec<Value>) -> Value {
        json!({ "musicCarouselShelfRenderer": {
            "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [
                { "text": title, "navigationEndpoint": { "browseEndpoint": { "browseId": "VLOLAK5uy_x" } } }
            ] } } },
            "contents": items
        } })
    }

    fn explore_answer(sections: Vec<Value>) -> String {
        json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": sections }
        } } } ] } } })
        .to_string()
    }

    /// A row as the Explore page lists it: no `playlistItemData`, the title links to the song.
    fn page_row(id: &str, title: &str, artist: &str, views: &str) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }
                ] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    link_run(artist), text_run(" • "), text_run(views)
                ] } } },
            ],
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://lh3.googleusercontent.com/t=w120-h120-l90-rj", "width": 120 },
            ] } } },
        } })
    }

    fn album_card(browse_id: &str, title: &str, subtitle: Vec<Value>) -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [
                { "text": title, "navigationEndpoint": { "browseEndpoint": { "browseId": browse_id } } }
            ] },
            "subtitle": { "runs": subtitle },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://lh3.googleusercontent.com/a=w226-h226-l90-rj", "width": 226 },
            ] } } },
        } })
    }

    fn video_card(id: &str, title: &str, subtitle: Vec<Value>) -> Value {
        json!({ "musicTwoRowItemRenderer": {
            "title": { "runs": [
                { "text": title, "navigationEndpoint": { "watchEndpoint": { "videoId": id } } }
            ] },
            "subtitle": { "runs": subtitle },
            "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://i.ytimg.com/vi/abc/hq720.jpg", "width": 480 },
            ] } } },
        } })
    }

    #[test]
    fn explore_gives_songs_albums_and_videos_shelves_under_the_websites_titles() {
        let body = explore_answer(vec![
            carousel(
                "New albums & singles",
                vec![
                    album_card(
                        "MPREb_one",
                        "Night Shift",
                        vec![text_run("Single"), text_run(" • "), link_run("Lowtide")],
                    ),
                    album_card(
                        "MPREb_one",
                        "Night Shift (again)",
                        vec![text_run("Single"), text_run(" • "), link_run("Lowtide")],
                    ),
                    album_card(
                        "MPREb_two",
                        "Tidal",
                        vec![
                            text_run("Album"),
                            text_run(" • "),
                            link_run("Ana"),
                            text_run(" & "),
                            link_run("Ben"),
                        ],
                    ),
                ],
            ),
            carousel(
                "Trending",
                vec![
                    page_row("trend000001", "Neon Harbor", "Lowtide", "108M views"),
                    page_row("trend000002", "Slow Orbit", "Kite", "2.1M views"),
                ],
            ),
            carousel(
                "New music videos",
                vec![video_card(
                    "video000001",
                    "Paper Planes (Official Video)",
                    vec![link_run("Kite"), text_run(" • "), text_run("46M views")],
                )],
            ),
        ]);
        let shelves = parse_explore(&body).unwrap();
        assert_eq!(shelves.len(), 3);
        match &shelves[0] {
            ExploreShelf::Albums { title, albums, .. } => {
                assert_eq!(title, "New albums & singles");
                assert_eq!(albums.len(), 2);
                assert_eq!(albums[0].title, "Night Shift");
                assert_eq!(albums[0].artist, "Lowtide");
                assert_eq!(albums[0].id, "MPREb_one");
                assert_eq!(
                    albums[0].thumbnail.as_deref(),
                    Some("https://lh3.googleusercontent.com/a=w544-h544-l90-rj")
                );
                assert_eq!(albums[1].artist, "Ana & Ben");
            }
            other => panic!("not an albums shelf: {other:?}"),
        }
        match &shelves[1] {
            ExploreShelf::Songs { title, tracks, .. } => {
                assert_eq!(title, "Trending");
                assert_eq!(tracks[0].key, "yt:trend000001");
                assert_eq!(tracks[0].title, "Neon Harbor");
                assert_eq!(tracks[0].artist, "Lowtide");
                assert_eq!(tracks[0].duration_ms, None);
                assert!(
                    tracks[0]
                        .thumbnail
                        .as_deref()
                        .unwrap()
                        .contains("w544-h544")
                );
            }
            other => panic!("not a songs shelf: {other:?}"),
        }
        match &shelves[2] {
            ExploreShelf::Songs { title, tracks, .. } => {
                assert_eq!(title, "New music videos");
                assert_eq!(tracks[0].key, "yt:video000001");
                assert_eq!(tracks[0].artist, "Kite", "the views are not the artist");
            }
            other => panic!("not a songs shelf: {other:?}"),
        }
        let ids: HashSet<String> = shelves
            .iter()
            .map(|s| match s {
                ExploreShelf::Songs { id, .. }
                | ExploreShelf::Albums { id, .. }
                | ExploreShelf::Artists { id, .. }
                | ExploreShelf::Playlists { id, .. } => id.clone(),
            })
            .collect();
        assert_eq!(ids.len(), 3, "every shelf has its own id");
    }

    #[test]
    fn explore_leaves_out_moods_podcasts_and_shelves_with_nothing_usable() {
        let podcast = json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [
                    { "text": "Episode 1", "navigationEndpoint": { "watchEndpoint": { "videoId": "pod00000001" } } }
                ] } } },
            ],
            "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                "playNavigationEndpoint": { "watchEndpoint": { "videoId": "pod00000001", "watchEndpointMusicSupportedConfigs": {
                    "watchEndpointMusicConfig": { "musicVideoType": "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" }
                } } }
            } } } },
        } });
        let body = explore_answer(vec![
            carousel(
                "Moods & genres",
                vec![
                    json!({ "musicNavigationButtonRenderer": { "buttonText": { "runs": [ { "text": "Chill" } ] } } }),
                ],
            ),
            carousel(
                "Top episodes",
                vec![
                    json!({ "musicMultiRowListItemRenderer": { "title": { "runs": [ { "text": "Ep" } ] } } }),
                ],
            ),
            carousel("Mixed", vec![podcast]),
            carousel("Empty", vec![]),
            json!({ "musicShelfRenderer": { "contents": [] } }),
            json!({ "musicCarouselShelfRenderer": { "contents": [ page_row("noheader0001", "No title", "A", "1 views") ] } }),
            carousel(
                "Bad ids",
                vec![
                    page_row("bad id/..", "Bad", "A", "1 views"),
                    album_card("UCnotanalbum", "Not an album", vec![link_run("A")]),
                ],
            ),
        ]);
        assert_eq!(parse_explore(&body).unwrap(), [] as [ExploreShelf; 0]);
    }

    #[test]
    fn explore_repeats_are_dropped_and_long_shelves_are_cut() {
        let rows: Vec<Value> = (0..30)
            .map(|i| page_row(&format!("id{i:09}"), &format!("Song {i}"), "A", "1 views"))
            .chain([page_row("id000000000", "Song 0 again", "A", "1 views")])
            .collect();
        let shelves = parse_explore(&explore_answer(vec![carousel("Trending", rows)])).unwrap();
        let ExploreShelf::Songs { tracks, .. } = &shelves[0] else {
            panic!("not songs")
        };
        assert_eq!(tracks.len(), SHELF_MAX);
        assert_eq!(tracks[0].title, "Song 0");
    }

    #[test]
    fn an_explore_answer_in_an_unexpected_shape_is_a_parse_error_but_an_empty_page_is_not() {
        assert!(matches!(
            parse_explore("<html>"),
            Err(SourceError::Parse(_))
        ));
        assert!(matches!(parse_explore("{}"), Err(SourceError::Parse(_))));
        assert_eq!(parse_explore(&explore_answer(vec![])).unwrap(), vec![]);
    }

    #[test]
    fn the_explore_request_asks_for_the_explore_page() {
        let body: Value = serde_json::from_str(&explore_body(UNIX_EPOCH)).unwrap();
        assert_eq!(body["browseId"], "FEmusic_explore");
        assert_eq!(body["context"]["client"]["clientName"], "WEB_REMIX");
        assert!(body.get("query").is_none());
    }

    #[test]
    fn fetching_explore_posts_the_page_and_tells_http_failures_apart() {
        let answer = explore_answer(vec![carousel(
            "Trending",
            vec![page_row(
                "trend000001",
                "Neon Harbor",
                "Lowtide",
                "1M views",
            )],
        )]);
        let (url, request) = testserver::once(200, &answer);
        let shelves = fetch_explore(&url).unwrap();
        assert_eq!(shelves.len(), 1);
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sent.starts_with("POST "), "{sent}");
        assert!(sent.contains("FEmusic_explore"), "{sent}");
        assert!(sent.to_lowercase().contains("socs=cai"), "{sent}");

        let (url, _) = testserver::once(429, "{}");
        assert_eq!(fetch_explore(&url), Err(SourceError::RateLimited));
        let (url, _) = testserver::once(500, "{}");
        assert!(matches!(fetch_explore(&url), Err(SourceError::Failed(_))));
        let (url, _) = testserver::once(200, "<html>");
        assert!(matches!(fetch_explore(&url), Err(SourceError::Parse(_))));
    }

    #[test]
    fn a_song_on_a_page_is_found_by_its_title_link_or_its_play_button() {
        let by_button = json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ text_run("Button") ] } } },
                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [ link_run("A") ] } } },
            ],
            "overlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                "playNavigationEndpoint": { "watchEndpoint": { "videoId": "button00001" } }
            } } } },
        } });
        let body = explore_answer(vec![carousel(
            "Trending",
            vec![by_button, page_row("link0000001", "Link", "B", "1 views")],
        )]);
        let shelves = parse_explore(&body).unwrap();
        let ExploreShelf::Songs { tracks, .. } = &shelves[0] else {
            panic!("not songs")
        };
        let keys: Vec<&str> = tracks.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["yt:button00001", "yt:link0000001"]);
    }

    #[test]
    fn the_direct_requests_switch_is_on_unless_it_says_off() {
        for on in [
            None,
            Some(""),
            Some("  "),
            Some("1"),
            Some("ON"),
            Some("true"),
            Some("yes"),
            Some("maybe"),
        ] {
            assert!(direct_requests_allowed(on), "{on:?}");
        }
        for off in ["0", "off", "OFF", "false", " No "] {
            assert!(!direct_requests_allowed(Some(off)), "{off}");
        }
        assert!(parse_switch("maybe").is_err());
    }

    // ------------------------------------------------------------- Genres and playlists

    fn genre_button(title: &str, params: &str) -> Value {
        json!({ "musicNavigationButtonRenderer": {
            "buttonText": { "runs": [ text_run(title) ] },
            "clickCommand": { "browseEndpoint": { "browseId": GENRE_PAGE, "params": params } },
        } })
    }

    fn grid(items: Vec<Value>) -> Value {
        json!({ "gridRenderer": { "items": items } })
    }

    #[test]
    fn genres_are_the_buttons_that_open_a_genre_page_each_once_in_the_pages_order() {
        let other = json!({ "musicNavigationButtonRenderer": {
            "buttonText": { "runs": [ text_run("Charts") ] },
            "clickCommand": { "browseEndpoint": { "browseId": "FEmusic_charts", "params": "xyz" } },
        } });
        let body = explore_answer(vec![
            // The personalised pick at the top repeats buttons that come again below.
            grid(vec![genre_button("K-Pop", "ggMPkpop")]),
            grid(vec![genre_button("Chill", "ggMPchill"), other]),
            grid(vec![
                genre_button("K-Pop", "ggMPkpop"),
                genre_button("J-Pop", "ggMPjpop"),
                genre_button("Anime", "ggMPanime"),
                json!({ "musicNavigationButtonRenderer": { "buttonText": { "runs": [ text_run("No link") ] } } }),
                genre_button("Bad token", "has space"),
                genre_button("  ", "ggMPblank"),
            ]),
        ]);
        let genres = parse_genres(&body).unwrap();
        let seen: Vec<(&str, &str)> = genres
            .iter()
            .map(|g| (g.title.as_str(), g.params.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("K-Pop", "ggMPkpop"),
                ("Chill", "ggMPchill"),
                ("J-Pop", "ggMPjpop"),
                ("Anime", "ggMPanime"),
            ]
        );
    }

    #[test]
    fn a_genres_page_without_genre_buttons_is_a_parse_error() {
        assert!(matches!(
            parse_genres(&explore_answer(vec![grid(vec![])])),
            Err(SourceError::Parse(_))
        ));
        assert!(matches!(parse_genres("<html>"), Err(SourceError::Parse(_))));
    }

    #[test]
    fn a_genre_page_gives_playlist_and_song_shelves_and_no_albums() {
        let body = explore_answer(vec![
            carousel(
                "Featured playlists",
                vec![
                    album_card(
                        "VLRDCLAK5uy_a",
                        "J-Pop Rising",
                        vec![
                            text_run("Playlist"),
                            text_run(" • "),
                            text_run("YouTube Music"),
                        ],
                    ),
                    album_card(
                        "VLRDCLAK5uy_a",
                        "J-Pop Rising (again)",
                        vec![text_run("Playlist")],
                    ),
                    album_card("VLPLabc123", "Anime Openings", vec![text_run("Playlist")]),
                    // Not a playlist: a release. Genre pages do not list those.
                    album_card("MPREb_x", "Some Album", vec![text_run("Album")]),
                ],
            ),
            carousel(
                "New albums",
                vec![album_card("MPREb_y", "Fresh", vec![text_run("Album")])],
            ),
            carousel(
                "Top songs",
                vec![page_row("song0000001", "Idol", "YOASOBI", "1M views")],
            ),
            json!({ "musicCarouselShelfRenderer": { "contents": [] } }),
            json!({ "gridRenderer": {
                "header": { "gridHeaderRenderer": { "title": { "runs": [ text_run("More picks") ] } } },
                "items": [ album_card("VLPLdef456", "City Pop Nights", vec![link_run("Someone")]) ],
            } }),
        ]);
        let shelves = parse_genre(&body).unwrap();
        assert_eq!(shelves.len(), 3, "{shelves:?}");
        let ExploreShelf::Playlists {
            title, playlists, ..
        } = &shelves[0]
        else {
            panic!("not playlists: {:?}", shelves[0])
        };
        assert_eq!(title, "Featured playlists");
        let ids: Vec<&str> = playlists.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            ["RDCLAK5uy_a", "PLabc123"],
            "VL is cut off, repeats and releases dropped"
        );
        assert_eq!(
            playlists[0].subtitle, "YouTube Music",
            "the type label is not repeated"
        );
        assert_eq!(playlists[1].subtitle, "");
        assert!(
            playlists[0]
                .thumbnail
                .as_deref()
                .is_some_and(|t| t.contains("w544"))
        );
        assert!(
            matches!(&shelves[1], ExploreShelf::Songs { title, tracks, .. } if title == "Top songs" && tracks.len() == 1)
        );
        let ExploreShelf::Playlists {
            title, playlists, ..
        } = &shelves[2]
        else {
            panic!("not playlists: {:?}", shelves[2])
        };
        assert_eq!(title, "More picks");
        assert_eq!(playlists[0].subtitle, "Someone");
    }

    #[test]
    fn a_genre_page_with_an_unexpected_layout_is_a_parse_error() {
        assert!(matches!(parse_genre("{}"), Err(SourceError::Parse(_))));
    }

    fn playlist_row(id: Option<&str>, title: &str, artist: &str, length: &str) -> Value {
        let mut r = row(id, title, vec![link_run(artist)]);
        r["musicResponsiveListItemRenderer"]["fixedColumns"] = json!([
            { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [ text_run(length) ] } } }
        ]);
        r
    }

    #[test]
    fn a_playlist_gives_its_playable_songs_in_order_in_either_page_layout() {
        let rows = vec![
            playlist_row(Some("song0000001"), "Idol", "YOASOBI", "3:33"),
            playlist_row(None, "Removed song", "Nobody", "1:00"),
            playlist_row(Some("song0000002"), "Gurenge", "LiSA", "3:57"),
            playlist_row(Some("song0000001"), "Idol (again)", "YOASOBI", "3:33"),
        ];
        // Two-column layout: the list is in the secondary column.
        let two = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [ { "musicResponsiveHeaderRenderer": {} } ] } } } } ],
            "secondaryContents": { "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows.clone() } } ] } }
        } } })
        .to_string();
        // Older layout: one column, a playlist shelf.
        let one = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [ { "musicPlaylistShelfRenderer": { "contents": rows } } ] }
        } } } ] } } })
        .to_string();
        for body in [two, one] {
            let tracks = parse_playlist(&body).unwrap();
            let seen: Vec<(&str, &str, Option<u64>)> = tracks
                .iter()
                .map(|t| (t.key.as_str(), t.artist.as_str(), t.duration_ms))
                .collect();
            assert_eq!(
                seen,
                [
                    ("yt:song0000001", "YOASOBI", Some(213_000)),
                    ("yt:song0000002", "LiSA", Some(237_000)),
                ]
            );
        }
    }

    #[test]
    fn a_playlist_page_names_itself_in_its_header() {
        let body = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "musicResponsiveHeaderRenderer": { "title": { "runs": [ text_run("Top 100 Songs Global") ] } } }
            ] } } } } ]
        } } })
        .to_string();
        assert_eq!(
            parse_playlist_title(&body).as_deref(),
            Some("Top 100 Songs Global")
        );
        assert_eq!(parse_playlist_title("{}"), None);
    }

    #[test]
    fn a_playlist_is_cut_at_its_first_page_and_a_page_without_a_list_is_an_error() {
        let rows: Vec<Value> = (0..150)
            .map(|i| playlist_row(Some(&format!("song{i:07}")), "T", "A", "1:00"))
            .collect();
        let body = answer(rows);
        assert_eq!(parse_playlist(&body).unwrap().len(), PLAYLIST_MAX);
        assert!(matches!(parse_playlist("{}"), Err(SourceError::Parse(_))));
    }

    // ------------------------------------------------------------- hostile answers

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// Every place in `v` (as a path of keys/indices), so one can be picked at random.
    fn paths(v: &Value, here: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        out.push(here.clone());
        match v {
            Value::Object(m) => {
                for (k, c) in m {
                    here.push(k.clone());
                    paths(c, here, out);
                    here.pop();
                }
            }
            Value::Array(a) => {
                for (i, c) in a.iter().enumerate() {
                    here.push(i.to_string());
                    paths(c, here, out);
                    here.pop();
                }
            }
            _ => {}
        }
    }

    fn replace_at(v: &mut Value, path: &[String], with: Value) {
        let Some((first, rest)) = path.split_first() else {
            *v = with;
            return;
        };
        let child = match v {
            Value::Object(m) => m.get_mut(first),
            Value::Array(a) => first.parse::<usize>().ok().and_then(|i| a.get_mut(i)),
            _ => None,
        };
        if let Some(c) = child {
            replace_at(c, rest, with);
        }
    }

    #[test]
    fn suggestions_are_off_unless_the_setting_says_on() {
        assert!(!suggestions_allowed(None));
        assert!(!suggestions_allowed(Some("")));
        assert!(suggestions_allowed(Some(" 1 ")));
        assert!(suggestions_allowed(Some("On")));
        assert!(!suggestions_allowed(Some("0")));
        assert!(
            !suggestions_allowed(Some("maybe")),
            "an unreadable value keeps the default"
        );
    }

    #[test]
    fn no_parser_panics_on_answers_with_wrong_types_or_odd_values() {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let songs = answer(vec![
            song("song0000001", "Idol", "YOASOBI", "THE BOOK", "3:33"),
            row(Some("song0000002"), "No artist", vec![]),
        ]);
        let explore = explore_answer(vec![
            carousel(
                "Trending",
                vec![
                    page_row("song0000003", "Page song", "Artist", "1M views"),
                    album_card(
                        "MPREb_x",
                        "Album",
                        vec![text_run("Album"), text_run(" • "), link_run("A")],
                    ),
                    video_card(
                        "vid00000001",
                        "Video",
                        vec![link_run("A"), text_run(" • "), text_run("2M views")],
                    ),
                    album_card("VLPLabc123", "A playlist", vec![text_run("Playlist")]),
                ],
            ),
            json!({ "musicShelfRenderer": { "contents": [ song("song0000004", "Shelf", "B", "C", "1:02:03") ] } }),
        ]);
        let genres = explore_answer(vec![grid(vec![
            genre_button("Pop", "ggMPOg"),
            genre_button("Rock", "ggMPOh"),
        ])]);
        let rows = vec![playlist_row(Some("song0000005"), "Row", "Artist", "3:57")];
        let playlist = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "tabs": [ { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [ { "musicResponsiveHeaderRenderer": {} } ] } } } } ],
            "secondaryContents": { "sectionListRenderer": { "contents": [ { "musicShelfRenderer": { "contents": rows } } ] } }
        } } })
        .to_string();

        let odd = || -> Vec<Value> {
            vec![
                Value::Null,
                json!(0),
                json!(-1),
                json!(u64::MAX),
                json!(1.0e308),
                json!(""),
                json!("x"),
                json!(" • "),
                json!("9".repeat(5_000)),
                json!("é\u{0}\u{10FFFF}=w1-h1"),
                json!("https://lh3.googleusercontent.com/=w=h-h=w9999999999999999999-h1"),
                json!([]),
                json!({}),
                json!([null, [], {}]),
                json!({ "text": null, "runs": [null], "url": 5, "width": "wide" }),
            ]
        };

        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut worst = Vec::new();
        for (name, body) in [
            ("songs", &songs),
            ("explore", &explore),
            ("genres", &genres),
            ("playlist", &playlist),
        ] {
            let original: Value = serde_json::from_str(body).unwrap();
            let mut all = Vec::new();
            paths(&original, &mut Vec::new(), &mut all);
            for round in 0..1_500 {
                let mut v = original.clone();
                for _ in 0..=rng.below(3) {
                    let at = &all[rng.below(all.len())];
                    let options = odd();
                    let pick = options[rng.below(options.len())].clone();
                    replace_at(&mut v, at, pick);
                }
                let text = v.to_string();
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let _ = parse_songs(&text);
                    let _ = parse_explore(&text);
                    let _ = parse_genres(&text);
                    let _ = parse_genre(&text);
                    let _ = parse_playlist(&text);
                }));
                if outcome.is_err() {
                    worst.push(format!("{name} round {round}: {text}"));
                    if worst.len() >= 3 {
                        break;
                    }
                }
            }
        }
        assert!(worst.is_empty(), "a parser panicked on: {worst:#?}");
    }

    #[test]
    fn genre_and_playlist_requests_name_the_page_and_refuse_an_odd_id() {
        let (url, request) = testserver::once(200, &explore_answer(vec![]));
        assert_eq!(fetch_genre(&url, "ggMPkpop"), Ok(vec![]));
        let sent = request.recv().unwrap();
        assert!(sent.contains("FEmusic_moods_and_genres_category"), "{sent}");
        assert!(sent.contains("ggMPkpop"), "{sent}");

        let (url, request) = testserver::once(200, &answer(vec![]));
        assert_eq!(fetch_playlist(&url, "RDCLAK5uy_a"), Ok(vec![]));
        assert!(request.recv().unwrap().contains("VLRDCLAK5uy_a"));

        let (url, request) = testserver::once(200, "{}");
        assert!(matches!(
            fetch_playlist(&url, "a\"b"),
            Err(SourceError::Failed(_))
        ));
        assert!(request.try_recv().is_err(), "nothing was sent");
    }

    #[test]
    fn a_genre_token_that_is_not_a_plain_token_is_refused_before_any_request() {
        // The playlist id is checked the same way (see the test above); the token comes from the page, but it also
        // arrives from the webview (`genre_get`), so it is held to the same shape `parse_genres` accepts.
        let (url, request) = testserver::once(200, &explore_answer(vec![]));
        for bad in ["", "a b", "x\"y", "{}", &"a".repeat(513)] {
            assert!(
                matches!(fetch_genre(&url, bad), Err(SourceError::Failed(_))),
                "{bad:?}"
            );
        }
        assert!(request.try_recv().is_err(), "nothing was sent");
    }

    #[test]
    fn covers_are_enlarged_by_host_not_by_a_piece_of_the_address() {
        for same in [
            "https://example.com/p?u=googleusercontent.com=w60-h60",
            "https://example.com/ggpht.com=w60-h60",
            "https://evil-googleusercontent.com/x=w60-h60",
            "https://googleusercontent.com.evil.example/x=w60-h60",
        ] {
            assert_eq!(enlarge(same), same);
        }
        assert_eq!(
            enlarge("https://lh3.googleusercontent.com:443/x=w60-h60"),
            "https://lh3.googleusercontent.com:443/x=w544-h544"
        );
    }

    #[test]
    fn a_playlist_keeps_the_first_hundred_distinct_songs_in_order_however_long_the_answer_is() {
        // Every song twice in a row, over 300 distinct ones: the first 100 distinct, once each, in order.
        let rows: Vec<Value> = (0..300)
            .flat_map(|i| {
                let id = format!("v{i:010}");
                [
                    song(&id, &format!("T{i}"), "A", "Al", "3:20"),
                    song(&id, &format!("T{i}"), "A", "Al", "3:20"),
                ]
            })
            .collect();
        let body = answer(rows).replace("musicShelfRenderer", "musicPlaylistShelfRenderer");
        let kept = parse_playlist(&body).unwrap();
        let keys: Vec<&str> = kept.iter().map(|t| t.key.as_str()).collect();
        let want: Vec<String> = (0..100).map(|i| format!("yt:v{i:010}")).collect();
        assert_eq!(keys, want);
    }
    // ----------------------------------------------------------------- radio

    fn radio_item(id: &str, title: &str, artist: &str, length: &str, video_type: &str) -> Value {
        json!({ "playlistPanelVideoRenderer": {
            "videoId": id,
            "title": { "runs": [{ "text": title }] },
            "longBylineText": { "runs": [
                { "text": artist, "navigationEndpoint": { "browseEndpoint": { "browseId": "UCx" } } },
                { "text": " \u{2022} " },
                { "text": "Some Album", "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_x" } } },
                { "text": " \u{2022} " },
                { "text": "2021" },
            ] },
            "lengthText": { "runs": [{ "text": length }] },
            "thumbnail": { "thumbnails": [
                { "url": "https://lh3.googleusercontent.com/small=w60-h60", "width": 60, "height": 60 },
                { "url": "https://lh3.googleusercontent.com/big=w544-h544", "width": 544, "height": 544 },
            ] },
            "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                "watchEndpointMusicConfig": { "musicVideoType": video_type }
            } } },
        } })
    }

    fn radio_answer(items: &[Value]) -> String {
        json!({ "contents": { "singleColumnMusicWatchNextResultsRenderer": { "tabbedRenderer": {
            "watchNextTabbedResultsRenderer": { "tabs": [{ "tabRenderer": { "content": {
                "musicQueueRenderer": { "content": { "playlistPanelRenderer": { "contents": items } } }
            } } }] }
        } } } })
        .to_string()
    }

    const SONG: &str = "MUSIC_VIDEO_TYPE_ATV";
    const VIDEO: &str = "MUSIC_VIDEO_TYPE_OMV";

    #[test]
    fn a_radio_row_carries_the_artist_length_cover_and_whether_it_is_a_song() {
        let body = radio_answer(&[radio_item(
            "aaaaaaaaaaa",
            "Neon Harbor",
            "Lowtide",
            "3:45",
            SONG,
        )]);
        let rows = parse_radio(&body).unwrap();
        assert_eq!(rows.len(), 1);
        let (t, song) = &rows[0];
        assert!(*song);
        assert_eq!(
            (t.key.as_str(), t.title.as_str(), t.artist.as_str()),
            ("yt:aaaaaaaaaaa", "Neon Harbor", "Lowtide")
        );
        assert_eq!(t.duration_ms, Some(225_000));
        assert_eq!(
            t.thumbnail.as_deref(),
            Some("https://lh3.googleusercontent.com/big=w544-h544")
        );
        assert_eq!(
            t.album,
            Some(TrackAlbum {
                title: "Some Album".into(),
                id: Some("MPREb_x".into())
            }),
            "the byline's release link"
        );
    }

    #[test]
    fn the_radio_skips_the_seed_and_duplicates_and_keeps_songs_only() {
        let items = [
            radio_item("seedseedsee", "Seed", "A", "3:00", SONG),
            radio_item("bbbbbbbbbbb", "One", "B", "3:01", SONG),
            radio_item("ccccccccccc", "A video", "C", "3:02", VIDEO),
            radio_item("ddddddddddd", "Two", "D", "3:03", SONG),
            radio_item("bbbbbbbbbbb", "One again", "B", "3:01", SONG),
            radio_item("eeeeeeeeeee", "Three", "E", "3:04", SONG),
            radio_item("fffffffffff", "Four", "F", "3:05", SONG),
        ];
        let picked = pick_radio(
            parse_radio(&radio_answer(&items)).unwrap(),
            "seedseedsee",
            3,
        );
        let keys: Vec<&str> = picked.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, ["yt:bbbbbbbbbbb", "yt:ddddddddddd", "yt:eeeeeeeeeee"]);
    }

    #[test]
    fn a_radio_with_hardly_any_songs_is_used_as_it_is() {
        let items = [
            radio_item("seedseedsee", "Seed", "A", "3:00", VIDEO),
            radio_item("bbbbbbbbbbb", "One", "B", "3:01", VIDEO),
            radio_item("ccccccccccc", "Two", "C", "3:02", SONG),
        ];
        let picked = pick_radio(
            parse_radio(&radio_answer(&items)).unwrap(),
            "seedseedsee",
            5,
        );
        assert_eq!(
            picked.len(),
            2,
            "the video stays: there are fewer than three songs"
        );
    }

    #[test]
    fn a_wrapped_row_is_read_and_rows_without_an_id_or_title_are_left_out() {
        // The real shape: the wrapper holds the row as `primaryRenderer.playlistPanelVideoRenderer`.
        let wrapped = json!({ "playlistPanelVideoWrapperRenderer": { "primaryRenderer":
            radio_item("bbbbbbbbbbb", "Wrapped", "B", "2:00", SONG)
        } });
        let no_id =
            json!({ "playlistPanelVideoRenderer": { "title": { "runs": [{ "text": "x" }] } } });
        let no_title = json!({ "playlistPanelVideoRenderer": { "videoId": "ccccccccccc" } });
        let rows = parse_radio(&radio_answer(&[wrapped, no_id, no_title, json!("junk")])).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0.title, "Wrapped");
    }

    #[test]
    fn a_radio_answer_in_an_unexpected_shape_is_an_error_and_never_a_panic() {
        let empty = radio_answer(&[]);
        for body in ["<html>", "{}", "[]", "null", empty.as_str()] {
            assert!(parse_radio(body).is_err(), "{body}");
        }
    }

    #[test]
    fn asking_for_a_radio_sends_the_radio_request_and_tells_failures_apart() {
        let (url, request) = testserver::once(
            200,
            &radio_answer(&[
                radio_item("seedseedsee", "Seed", "A", "3:00", SONG),
                radio_item("bbbbbbbbbbb", "One", "B", "3:01", SONG),
            ]),
        );
        let found = fetch_radio(&url, "seedseedsee", 5).unwrap();
        assert_eq!(found.len(), 1);
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(sent.contains("RDAMVMseedseedsee"), "{sent}");
        assert!(sent.contains("\"params\":\"wAEB\""), "{sent}");
        assert!(sent.contains("WEB_REMIX"), "{sent}");

        let (url, _) = testserver::once(429, "{}");
        assert_eq!(
            fetch_radio(&url, "seedseedsee", 5),
            Err(SourceError::RateLimited)
        );
        let (url, _) = testserver::once(500, "{}");
        assert!(matches!(
            fetch_radio(&url, "seedseedsee", 5),
            Err(SourceError::Failed(_))
        ));
        assert!(matches!(
            fetch_radio("http://127.0.0.1:9/x", "not an id", 5),
            Err(SourceError::Failed(_))
        ));
    }

    #[test]
    fn the_banner_is_asked_for_without_a_height_or_a_crop() {
        let base = "https://lh3.googleusercontent.com/abc";
        assert_eq!(
            uncropped(&format!("{base}=w1440-h600-p-l90-rj")),
            format!("{base}=w1440-l90-rj")
        );
        assert_eq!(
            uncropped(&format!("{base}=w540-h225-c-k-no")),
            format!("{base}=w540-k-no")
        );
        assert_eq!(uncropped(&format!("{base}=w1440")), format!("{base}=w1440"));
        // Hiiragi Magnetite's banner: with `dc…` the image service refuses the address (400).
        assert_eq!(
            uncropped(&format!("{base}=w1200-h500-p-l90-rj-dcGXOQaq0G")),
            format!("{base}=w1200-l90-rj")
        );
        // Not a size option list: left alone. A name that merely starts with h is kept.
        assert_eq!(uncropped(&format!("{base}=s900")), format!("{base}=s900"));
        assert_eq!(
            uncropped(&format!("{base}=w1440-hq-l90")),
            format!("{base}=w1440-hq-l90")
        );
        assert_eq!(
            uncropped("https://lh3.googleusercontent.com/plain"),
            "https://lh3.googleusercontent.com/plain"
        );
    }

    const RADIOHEAD: &str = include_str!("testdata/artist-radiohead.json");
    const KIKUO: &str = include_str!("testdata/artist-kikuo.json");
    const RADIOHEAD_ID: &str = "UCr_iyUANcn9OX_yy9piYoLw";

    #[test]
    fn an_artist_page_reads_its_top_songs_playlist_for_their_lengths() {
        let list = json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [ { "musicPlaylistShelfRenderer": { "contents": [
                playlist_row(Some("zFYEYRcjK2g"), "Creep", "Radiohead", "3:58")
            ] } } ] }
        } } } ] } } })
        .to_string();
        let (url, request) = testserver::many(&[(200, RADIOHEAD), (200, &list)]);
        let page = fetch_artist(&url, RADIOHEAD_ID).unwrap();
        assert_eq!(page.top[0].key, "yt:zFYEYRcjK2g");
        assert_eq!(page.top[0].duration_ms, Some(238_000));
        assert_eq!(
            page.top[1].duration_ms, None,
            "not in the list: still unknown"
        );
        assert!(request.recv().unwrap().contains(RADIOHEAD_ID));
        assert!(
            request
                .recv()
                .unwrap()
                .contains("OLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08QdG8")
        );
    }

    #[test]
    fn top_songs_take_their_lengths_from_the_top_songs_playlist_by_key() {
        let song = |key: &str, ms: Option<u64>| TrackInfo {
            key: key.into(),
            title: key.into(),
            artist: "A".into(),
            duration_ms: ms,
            thumbnail: None,
            album: None,
        };
        let mut top = vec![
            song("yt:a", None),
            song("yt:b", Some(1_000)),
            song("yt:c", None),
        ];
        fill_lengths(
            &mut top,
            &[
                song("yt:c", Some(200_000)),
                song("yt:b", Some(9)),
                song("yt:a", Some(180_000)),
            ],
        );
        assert_eq!(
            top.iter().map(|t| t.duration_ms).collect::<Vec<_>>(),
            [Some(180_000), Some(1_000), Some(200_000)]
        );
        let mut missing = vec![song("yt:z", None)];
        fill_lengths(&mut missing, &[song("yt:a", Some(1))]);
        assert_eq!(missing[0].duration_ms, None);
        assert_eq!(top_songs_list("{}"), None);
    }

    #[test]
    fn a_real_artist_page_gives_its_header_top_songs_and_shelves() {
        let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
        assert_eq!(page.id, RADIOHEAD_ID);
        assert_eq!(page.name, "Radiohead");
        assert_eq!(page.audience.as_deref(), Some("206M monthly audience"));
        let banner = page.banner.unwrap();
        assert!(banner.ends_with("=w1440-l90-rj"), "{banner}");
        assert!(
            page.about
                .unwrap()
                .starts_with("Radiohead are an English rock band")
        );

        assert_eq!(page.top.len(), 3);
        assert_eq!(
            page.top[0].duration_ms, None,
            "the artist page itself gives no lengths"
        );
        assert_eq!(
            top_songs_list(RADIOHEAD).as_deref(),
            Some("OLAK5uy_mk1BEhFnj4bSlQ2UOpykWxi5amu08QdG8")
        );
        assert_eq!(page.top[0].title, "Creep");
        assert_eq!(page.top[0].artist, "Radiohead");
        assert_eq!(page.top[0].key, "yt:zFYEYRcjK2g");

        let titles: Vec<&str> = page
            .shelves
            .iter()
            .map(|s| match s {
                ExploreShelf::Songs { title, .. }
                | ExploreShelf::Albums { title, .. }
                | ExploreShelf::Artists { title, .. }
                | ExploreShelf::Playlists { title, .. } => title.as_str(),
            })
            .collect();
        assert_eq!(
            titles,
            [
                "Albums",
                "Singles & EPs",
                "Videos",
                "Live performances",
                "Featured on",
                "Playlists by Radiohead"
            ]
        );
    }

    #[test]
    fn a_release_page_plays_through_its_album_playlist() {
        // The canonical address names it first.
        let page = json!({
            "microformat": { "microformatDataRenderer": {
                "urlCanonical": "https://music.youtube.com/playlist?list=OLAK5uy_canonical1&feature=x"
            } },
            "header": { "playlistId": "OLAK5uy_elsewhere1" }
        });
        assert_eq!(
            parse_release_playlist(&page.to_string())
                .unwrap()
                .as_deref(),
            Some("OLAK5uy_canonical1")
        );
        // Without it, the page's audio playlist, then a play button's; another kind of playlist is not taken.
        let page = json!({
            "contents": [
                { "watchPlaylistEndpoint": { "playlistId": "RDAMPLsomething" } },
                { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_button001" } }
            ],
            "background": { "audioPlaylistId": "OLAK5uy_audio0001" }
        });
        assert_eq!(
            parse_release_playlist(&page.to_string())
                .unwrap()
                .as_deref(),
            Some("OLAK5uy_audio0001")
        );
        // A card for another version comes first in key order ("a..." before "z..."), but the release's own songs name
        // its playlist more often.
        let page = json!({
            "a_other_versions": [ { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_deluxe001" } } ],
            "z_songs": [
                { "watchPlaylistEndpoint": { "playlistId": "RDAMPLsomething" } },
                { "watchEndpoint": { "playlistId": "OLAK5uy_button001" } },
                { "watchEndpoint": { "playlistId": "OLAK5uy_button001" } }
            ]
        });
        assert_eq!(
            parse_release_playlist(&page.to_string())
                .unwrap()
                .as_deref(),
            Some("OLAK5uy_button001")
        );
        // Nothing usable, or something that is not a plain id: none.
        let page =
            json!({ "playlistId": "OLAK5uy_bad/../x", "x": { "playlistId": "PLnotanalbum" } });
        assert_eq!(parse_release_playlist(&page.to_string()).unwrap(), None);
        assert!(parse_release_playlist("not json").is_err());
        assert!(check_release_id("MPREb_abc-_1").is_ok());
        assert!(check_release_id("OLAK5uy_abc").is_err());
        assert!(check_release_id("MPREb_a b").is_err());
    }

    #[test]
    fn releases_play_through_their_playlist_and_videos_are_songs() {
        let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
        let ExploreShelf::Playlists { playlists, .. } = &page.shelves[0] else {
            panic!("albums are a shelf of playlists");
        };
        assert_eq!(playlists[0].title, "KID A MNESIA");
        assert!(
            playlists[0].id.starts_with("OLAK5uy_"),
            "{}",
            playlists[0].id
        );
        assert_eq!(playlists[0].subtitle, "2021");
        let ExploreShelf::Playlists { playlists, .. } = &page.shelves[1] else {
            panic!();
        };
        assert!(
            playlists[0].subtitle.starts_with("Single"),
            "{}",
            playlists[0].subtitle
        );
        let ExploreShelf::Songs { tracks, .. } = &page.shelves[2] else {
            panic!("videos are a shelf of songs");
        };
        assert_eq!(tracks.len(), 3);
        assert!(tracks.iter().all(|t| t.key.starts_with("yt:")));
        let ExploreShelf::Playlists { playlists, .. } = &page.shelves[4] else {
            panic!();
        };
        assert!(playlists.iter().all(|p| !p.id.starts_with("VL")));
    }

    #[test]
    fn similar_artists_open_by_channel_id() {
        let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
        assert_eq!(page.similar.len(), 3);
        assert_eq!(page.similar[0].name, "Beck");
        assert_eq!(page.similar[0].id, "UC8fxkahdLdfHk8pF1fRYD-w");
        assert_eq!(page.similar[0].subtitle, "2.8M monthly audience");
        assert!(page.similar[0].thumbnail.is_some());
        // Artist cards are not a shelf of their own.
        assert!(
            page.shelves
                .iter()
                .all(|s| !matches!(s, ExploreShelf::Albums { .. }))
        );
    }

    #[test]
    fn a_page_missing_shelves_is_still_a_page() {
        let page = parse_artist(KIKUO, "UCsrf178D7cjgbhrxfcIWcXg").unwrap();
        assert_eq!(page.name, "KIKUO");
        assert_eq!(page.top.len(), 3);
        assert!(page.shelves.iter().all(|s| !matches!(
            s,
            ExploreShelf::Songs { title, .. } if title == "Live performances"
        )));
    }

    #[test]
    fn an_artist_page_in_an_unexpected_shape_is_a_parse_error() {
        assert!(matches!(
            parse_artist("{}", RADIOHEAD_ID),
            Err(SourceError::Parse(_))
        ));
        assert!(matches!(
            parse_artist("not json", RADIOHEAD_ID),
            Err(SourceError::Parse(_))
        ));
        let nameless = json!({ "header": { "musicImmersiveHeaderRenderer": {} } });
        assert!(parse_artist(&nameless.to_string(), RADIOHEAD_ID).is_err());
    }

    #[test]
    fn the_artist_request_browses_the_channel_and_only_channel_ids_are_let_through() {
        let body: Value =
            serde_json::from_str(&artist_body(RADIOHEAD_ID, SystemTime::now())).unwrap();
        assert_eq!(body["browseId"], RADIOHEAD_ID);
        assert!(check_artist_id(RADIOHEAD_ID).is_ok());
        for bad in ["", "VLPL1", "MPREb_x", "UC\"x", "UC a", "../UC1"] {
            assert!(check_artist_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_artist_is_found_by_name_among_the_artists_a_songs_search_credits() {
        let radiohead = include_str!("testdata/search-radiohead.json");
        assert_eq!(
            find_artist_id(radiohead, "radiohead").as_deref(),
            Some(RADIOHEAD_ID)
        );
        assert_eq!(
            find_artist_id(radiohead, "  Radiohead ").as_deref(),
            Some(RADIOHEAD_ID)
        );
        assert_eq!(find_artist_id(radiohead, "Radio"), None);
        // A song by two artists credits both, each linked.
        let kikuo = include_str!("testdata/search-kikuo.json");
        assert_eq!(
            find_artist_id(kikuo, "Hatsune Miku").as_deref(),
            Some("UCR29q3hGlpPRDrR1bk_8XqQ")
        );
        assert_eq!(find_artist_id("{}", "x"), None);
        assert_eq!(find_artist_id("nope", "x"), None);
    }

    // ---- searching videos, artists and playlists

    fn text_col(runs: Value) -> Value {
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
    }

    fn browse_row(id: &str, page: &str, title: &str, details: Value) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "navigationEndpoint": { "browseEndpoint": { "browseId": id,
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": page } } } },
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://lh3.googleusercontent.com/x=w60-h60", "width": 60, "height": 60 } ] } } },
            "flexColumns": [ text_col(json!([{ "text": title }])), text_col(details) ]
        } })
    }

    fn video_row(id: &str, title: &str, details: Value) -> Value {
        json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": id },
            "flexColumns": [ text_col(json!([{ "text": title }])), text_col(details) ]
        } })
    }

    fn mixed_answer() -> String {
        let dot = json!({ "text": " \u{2022} " });
        json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [ { "tabRenderer": { "content": {
            "sectionListRenderer": { "contents": [
                { "musicShelfRenderer": { "contents": [
                    browse_row("UCartist000000000000001", "MUSIC_PAGE_TYPE_ARTIST", "Lowtide",
                        json!([{ "text": "Artist" }, dot, { "text": "1.2M subscribers" }])),
                    browse_row("MPREb_album", "MUSIC_PAGE_TYPE_ALBUM", "Night Shift",
                        json!([{ "text": "Album" }, dot, { "text": "Lowtide" }])),
                    browse_row("VLPLplaylist0001", "MUSIC_PAGE_TYPE_PLAYLIST", "Lowtide essentials",
                        json!([{ "text": "Playlist" }, dot, { "text": "Some User" }, dot, { "text": "25 songs" }])),
                ] } },
                { "musicShelfRenderer": { "contents": [
                    video_row("video000001", "Neon Harbor (official video)",
                        json!([{ "text": "Video" }, dot, { "text": "Lowtide", "navigationEndpoint": {} }, dot,
                               { "text": "3M views" }, dot, { "text": "3:45" }])),
                    video_row("video000001", "Neon Harbor (official video)", json!([{ "text": "Lowtide" }, dot, { "text": "3:45" }])),
                ] } },
            ] }
        } } } ] } } })
        .to_string()
    }

    #[test]
    fn a_search_answer_gives_songs_videos_artists_and_playlists_but_not_albums() {
        let items = parse_search(&mixed_answer()).unwrap();
        assert_eq!(items.len(), 3, "{items:?}");
        assert!(
            matches!(&items[0], SearchItem::Artist { key, name, thumbnail }
            if key == "yt-channel:UCartist000000000000001" && name == "Lowtide" && thumbnail.is_some())
        );
        assert!(
            matches!(&items[1], SearchItem::Playlist { key, title, uploader, .. }
            if key == "yt-playlist:PLplaylist0001" && title == "Lowtide essentials" && uploader == "Some User")
        );
        assert!(matches!(&items[2], SearchItem::Track(t)
            if t.key == "yt:video000001" && t.title.starts_with("Neon Harbor")
                && t.artist == "Lowtide" && t.duration_ms == Some(225_000)));
    }

    #[test]
    fn rows_with_ids_that_are_not_ids_are_left_out() {
        let dot = json!({ "text": " \u{2022} " });
        let body = json!({ "contents": [ { "musicShelfRenderer": { "contents": [
            browse_row("UC bad id", "MUSIC_PAGE_TYPE_ARTIST", "x", json!([{ "text": "Artist" }])),
            browse_row("VLPL a&b", "MUSIC_PAGE_TYPE_PLAYLIST", "y", json!([{ "text": "Playlist" }, dot])),
            browse_row("UCartist000000000000001", "MUSIC_PAGE_TYPE_ARTIST", "", json!([])),
        ] } } ] })
        .to_string();
        assert_eq!(parse_search(&body).unwrap(), vec![]);
        assert!(parse_search("nope").is_err());
        assert_eq!(parse_search("{}").unwrap(), vec![]);
    }

    #[test]
    fn each_tab_is_asked_with_its_own_value_and_all_with_none() {
        let tabs = [
            (SearchFilter::Videos, Some(VIDEOS_PARAMS)),
            (SearchFilter::Artists, Some(ARTISTS_PARAMS)),
            (SearchFilter::Playlists, Some(PLAYLISTS_PARAMS)),
            (SearchFilter::All, None),
        ];
        for (filter, params) in tabs {
            let (url, request) = testserver::once(200, &mixed_answer());
            let items = fetch_search(&url, "  lowtide ", filter, 20).unwrap();
            assert!(!items.is_empty(), "{filter:?}");
            let sent = request.recv().unwrap();
            let body: Value = serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            assert_eq!(body["query"], "lowtide");
            assert_eq!(
                body.get("params").and_then(Value::as_str),
                params,
                "{filter:?}"
            );
        }
    }

    #[test]
    fn only_the_wanted_kind_is_kept_and_at_most_the_limit() {
        let kinds = |filter, limit| -> Vec<&'static str> {
            let (url, _) = testserver::once(200, &mixed_answer());
            fetch_search(&url, "q", filter, limit)
                .unwrap()
                .iter()
                .map(|i| match i {
                    SearchItem::Track(_) => "track",
                    SearchItem::Artist { .. } => "artist",
                    SearchItem::Playlist { .. } => "playlist",
                    SearchItem::Album { .. } => "album",
                })
                .collect()
        };
        assert_eq!(kinds(SearchFilter::Videos, 20), ["track"]);
        assert_eq!(kinds(SearchFilter::Artists, 20), ["artist"]);
        assert_eq!(kinds(SearchFilter::Playlists, 20), ["playlist"]);
        assert_eq!(
            kinds(SearchFilter::All, 20),
            ["artist", "playlist", "track"]
        );
        assert_eq!(kinds(SearchFilter::All, 2), ["artist", "playlist"]);
    }

    #[test]
    fn a_tab_that_lists_nothing_is_asked_again_without_a_filter() {
        // The tab's value is no longer the website's: it answers with something else (here nothing at all).
        let (url, request) = testserver::many(&[(200, "{}"), (200, &mixed_answer())]);
        let items = fetch_search(&url, "lowtide", SearchFilter::Artists, 20).unwrap();
        assert_eq!(items.len(), 1);
        assert!(request.recv().unwrap().contains(ARTISTS_PARAMS));
        assert!(!request.recv().unwrap().contains("\"params\""));
        // `All` is already unfiltered: no second request.
        let (url, request) = testserver::many(&[(200, "{}"), (200, &mixed_answer())]);
        assert_eq!(
            fetch_search(&url, "x", SearchFilter::All, 20).unwrap(),
            vec![]
        );
        assert!(request.recv().is_ok());
        assert!(request.try_recv().is_err());
    }

    #[test]
    fn songs_are_not_searched_here() {
        assert!(matches!(
            fetch_search("http://127.0.0.1:9/x", "q", SearchFilter::Songs, 5),
            Err(SourceError::Unsupported(_))
        ));
    }

    const ALBUMS: &str = include_str!("testdata/search-albums-radiohead.json");
    const CHARTS: &str = include_str!("testdata/charts-us.json");
    const STATION: &str = include_str!("testdata/station-radiohead.json");

    #[test]
    fn a_real_album_search_gives_releases_that_play_as_their_own_playlist() {
        let items = parse_search(ALBUMS).unwrap();
        assert_eq!(items.len(), 4);
        let SearchItem::Album {
            key,
            title,
            artist,
            subtitle,
            thumbnail,
        } = &items[0]
        else {
            panic!("{:?}", items[0]);
        };
        assert_eq!(key, "yt-album:OLAK5uy_mRDhp5c2KZe2Penu4PLevXa7z5cBk4DXY");
        assert_eq!(title, "Hail To the Thief");
        assert_eq!(artist, "Radiohead");
        assert_eq!(subtitle, "Album • 2003");
        assert!(
            thumbnail
                .as_deref()
                .is_some_and(|t| t.starts_with("https://"))
        );
        assert!(
            matches!(&items[1], SearchItem::Album { subtitle, .. } if subtitle == "Single • 1996")
        );
        assert_eq!(wanted(items.clone(), SearchFilter::Albums), items);
        assert_eq!(wanted(items, SearchFilter::Artists), [] as [SearchItem; 0]);
    }

    #[test]
    fn an_album_search_asks_for_the_websites_albums_tab() {
        let (url, request) = testserver::once(200, ALBUMS);
        let items = fetch_search(&url, " radiohead ", SearchFilter::Albums, 2).unwrap();
        assert_eq!(items.len(), 2);
        let sent = request.recv().unwrap();
        assert!(
            sent.contains(ALBUMS_PARAMS) && sent.contains("\"query\":\"radiohead\""),
            "{sent}"
        );
    }

    #[test]
    fn an_album_row_without_a_playlist_to_play_is_left_out() {
        let mut v: Value = serde_json::from_str(ALBUMS).unwrap();
        let mut shelves = Vec::new();
        collect_keys(&v, &["musicShelfRenderer"], &mut shelves);
        assert_ne!(shelves, [] as [&serde_json::Value; 0]);
        let row = v
            .pointer_mut("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents/0/musicShelfRenderer/contents/0/musicResponsiveListItemRenderer")
            .unwrap();
        row.as_object_mut().unwrap().remove("overlay");
        let items = parse_search(&v.to_string()).unwrap();
        assert_eq!(items.len(), 3);
        assert!(
            items
                .iter()
                .all(|i| i.key() != "yt-album:OLAK5uy_mRDhp5c2KZe2Penu4PLevXa7z5cBk4DXY")
        );
    }

    #[test]
    fn real_charts_give_their_country_the_countries_playlists_and_ranked_artists() {
        let charts = parse_charts(CHARTS).unwrap();
        assert_eq!(
            charts.country,
            Some(ChartCountry {
                code: "US".into(),
                name: "United States".into()
            })
        );
        let codes: Vec<_> = charts.countries.iter().map(|c| c.code.as_str()).collect();
        assert_eq!(codes, ["ZZ", "AR", "AU", "AT", "US"]);
        assert_eq!(charts.countries[0].name, "Global");
        let titles: Vec<_> = charts
            .shelves
            .iter()
            .map(|s| match s {
                ExploreShelf::Playlists {
                    title, playlists, ..
                } => {
                    assert_eq!(playlists.len(), 4);
                    title.as_str()
                }
                ExploreShelf::Artists { title, artists, .. } => {
                    assert_eq!(artists.len(), 4);
                    title.as_str()
                }
                other => panic!("{other:?}"),
            })
            .collect();
        // The podcast shows are not shown.
        assert_eq!(titles, ["Video charts", "Genres", "Top artists"]);
        let ExploreShelf::Playlists { playlists, .. } = &charts.shelves[0] else {
            unreachable!()
        };
        assert_eq!(playlists[0].id, "PL4fGSI1pDJn4yCNzulPkUbxgr4pl0gmI-");
        assert_eq!(
            playlists[0].title,
            "Top 100 Live Performances - United States"
        );
        let ExploreShelf::Artists { artists, .. } = &charts.shelves[2] else {
            unreachable!()
        };
        assert_eq!(artists[1].name, "Drake");
        assert_eq!(artists[1].id, "UCU6cE7pdJPc6DU2jSrKEsdQ");
        assert!(
            artists[1].subtitle.ends_with("subscribers"),
            "{}",
            artists[1].subtitle
        );
        assert!(
            artists
                .iter()
                .all(|a| a.station.as_deref().is_some_and(|s| s.starts_with("RDEM")))
        );
    }

    #[test]
    fn charts_are_asked_for_a_country_and_a_bad_code_is_refused_before_any_request() {
        let (url, request) = testserver::once(200, CHARTS);
        assert!(fetch_charts(&url, Some("US")).is_ok());
        let sent = request.recv().unwrap();
        assert!(
            sent.contains("FEmusic_charts") && sent.contains("\"selectedValues\":[\"US\"]"),
            "{sent}"
        );
        let (url, request) = testserver::once(200, CHARTS);
        assert!(fetch_charts(&url, None).is_ok());
        assert!(!request.recv().unwrap().contains("formData"));
        for bad in ["us", "USA", "U", "\"}", ""] {
            assert!(
                fetch_charts("http://127.0.0.1:9/x", Some(bad)).is_err(),
                "{bad}"
            );
        }
        assert!(matches!(parse_charts("{}"), Err(SourceError::Parse(_))));
    }

    #[test]
    fn a_country_is_read_from_the_key_of_its_option() {
        assert_eq!(
            country_of_key("EidleHBsb3JlX2NoYXJ0c19jb3VudHJ5X21lbnVfMzE2NzY2NTY3WlogkQEoAQ%3D%3D")
                .as_deref(),
            Some("ZZ")
        );
        assert_eq!(country_of_key("bm90IGEgY291bnRyeQ=="), None);
        assert_eq!(country_of_key("***"), None);
        assert_eq!(base64_decode("aGk_-w").unwrap(), b"hi?\xfb");
        assert_eq!(base64_decode("aGk/+w==").unwrap(), b"hi?\xfb");
    }

    #[test]
    fn an_artist_page_names_the_artists_own_station() {
        let page = parse_artist(RADIOHEAD, RADIOHEAD_ID).unwrap();
        assert_eq!(page.station.as_deref(), Some("RDEMk8jEIzOyB2trfXZrSEVz_Q"));
    }

    #[test]
    fn a_station_plays_its_songs_in_order_and_a_playlist_is_played_as_its_radio() {
        let (url, request) = testserver::once(200, STATION);
        let songs = fetch_station(&url, "RDEMk8jEIzOyB2trfXZrSEVz_Q", 4).unwrap();
        let titles: Vec<_> = songs.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Creep", "One Last Breath", "Yellow", "Kiss Me"]);
        assert_eq!(songs[0].key, "yt:zFYEYRcjK2g");
        let sent = request.recv().unwrap();
        assert!(
            sent.contains("\"playlistId\":\"RDEMk8jEIzOyB2trfXZrSEVz_Q\"")
                && !sent.contains("videoId"),
            "{sent}"
        );

        assert_eq!(station_id("OLAK5uy_abc").unwrap(), "RDAMPLOLAK5uy_abc");
        assert_eq!(
            station_id("VLPL4fGSI1pDJn4").unwrap(),
            "RDAMPLPL4fGSI1pDJn4"
        );
        assert_eq!(station_id("RDEMx").unwrap(), "RDEMx");
        for bad in ["", "RD", "a b", "x\"y"] {
            assert!(station_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_station_of_mostly_videos_is_kept_as_it_is() {
        let t = |id: &str| TrackInfo {
            key: format!("yt:{id}"),
            title: id.into(),
            artist: "a".into(),
            duration_ms: None,
            thumbnail: None,
            album: None,
        };
        let rows = vec![
            (t("v1"), false),
            (t("s1"), true),
            (t("v2"), false),
            (t("s1"), true),
        ];
        let all: Vec<_> = pick_station(rows.clone(), 10)
            .into_iter()
            .map(|t| t.title)
            .collect();
        assert_eq!(all, ["v1", "s1", "v2"]);
        let rows = [rows, vec![(t("s2"), true), (t("s3"), true)]].concat();
        let songs: Vec<_> = pick_station(rows, 10)
            .into_iter()
            .map(|t| t.title)
            .collect();
        assert_eq!(songs, ["s1", "s2", "s3"]);
    }

    mod song_version_tests {
        use super::*;

        fn song(title: &str, artist: &str) -> SearchItem {
            SearchItem::Track(TrackInfo {
                key: crate::key::youtube("song0000001"),
                title: title.into(),
                artist: artist.into(),
                duration_ms: None,
                thumbnail: Some("https://lh3.googleusercontent.com/art=w544-h544".into()),
                album: None,
            })
        }

        fn found(items: &[SearchItem], title: &str, artist: &str) -> bool {
            matching_song(items, title, artist).is_some()
        }

        #[test]
        fn a_title_keeps_what_names_the_recording_and_drops_what_names_the_video() {
            assert_eq!(
                recording_title("A Thousand Miles (Official Video)"),
                "a thousand miles"
            );
            assert_eq!(
                recording_title("A Thousand Miles [Official Music Video] (HD)"),
                "a thousand miles"
            );
            assert_eq!(
                recording_title("A Thousand Miles - Lyrics"),
                "a thousand miles"
            );
            assert_eq!(
                recording_title("A Thousand Miles | Official Audio"),
                "a thousand miles"
            );
            assert_eq!(
                recording_title("Stereo Hearts (feat. Adam Levine)"),
                "stereo hearts"
            );
            assert_eq!(
                recording_title("A Thousand Miles (Live at Paste)"),
                "a thousand miles live at paste"
            );
            assert_eq!(recording_title("Ghost (Acoustic)"), "ghost acoustic");
            assert_eq!(recording_title("Crush - Remix"), "crush remix");
            assert_eq!(recording_title("Unclosed (paren"), "unclosed paren");
        }

        #[test]
        fn the_same_recording_by_the_same_artist_is_found() {
            let items = [
                song("A Thousand Years", "Christina Perri"),
                song("A Thousand Miles", "Vanessa Carlton"),
            ];
            assert!(found(
                &items,
                "A Thousand Miles (Official Video)",
                "Vanessa Carlton"
            ));
            assert!(found(&items, "A THOUSAND MILES", "vanessa carlton"));
            // An upload by a channel that is not the artist, titled "Artist - Title".
            assert!(found(
                &items,
                "Vanessa Carlton - A Thousand Miles (Lyrics)",
                "2000s Chill Vibes"
            ));
            // A song listed with a second artist is still that artist's song.
            assert!(found(
                &[song("A Thousand Miles", "Vanessa Carlton & Friend")],
                "A Thousand Miles",
                "Vanessa Carlton"
            ));
        }

        #[test]
        fn a_live_or_acoustic_video_another_song_or_another_artist_is_not_found() {
            let studio = [song("A Thousand Miles", "Vanessa Carlton")];
            assert!(!found(
                &studio,
                "A Thousand Miles (Live)",
                "Vanessa Carlton"
            ));
            assert!(!found(
                &studio,
                "A Thousand Miles - Acoustic",
                "Vanessa Carlton"
            ));
            assert!(!found(&studio, "A Thousand Miles", "Someone Else"));
            assert!(!found(&studio, "A Thousand Miles Away", "Vanessa Carlton"));
            assert!(!found(&studio, "A Thousand Miles", UNKNOWN_ARTIST));
            assert!(!found(&studio, "(Official Video)", "Vanessa Carlton"));
            // A live song version is found for a live video.
            let live = [song("A Thousand Miles (Live)", "Vanessa Carlton")];
            assert!(found(
                &live,
                "A Thousand Miles (Live) [Official Video]",
                "Vanessa Carlton"
            ));
        }

        #[test]
        fn a_radio_answer_gives_the_seed_when_it_is_a_song_and_the_paired_song_of_a_video() {
            let row = |id: &str, kind: &str| {
                json!({ "videoId": id, "title": { "runs": [ { "text": "T" } ] },
                    "navigationEndpoint": { "watchEndpoint": { "watchEndpointMusicSupportedConfigs": {
                        "watchEndpointMusicConfig": { "musicVideoType": kind } } } } })
            };
            let song = json!({ "contents": { "playlistPanelRenderer": { "contents": [
                { "playlistPanelVideoRenderer": row("abcdefghijk", SONG_VIDEO_TYPE) }
            ] } } })
            .to_string();
            assert_eq!(
                song_in_radio(&song, "abcdefghijk").unwrap().map(|t| t.key),
                Some("yt:abcdefghijk".into())
            );
            // The video may be the primary or the counterpart: the song is taken either way.
            for (primary, other) in [
                ("abcdefghijk", "songversion"),
                ("songversion", "abcdefghijk"),
            ] {
                let kind = |id: &str| {
                    if id == "songversion" {
                        SONG_VIDEO_TYPE
                    } else {
                        "MUSIC_VIDEO_TYPE_OMV"
                    }
                };
                let wrapped = json!({ "contents": { "playlistPanelRenderer": { "contents": [
                    { "playlistPanelVideoWrapperRenderer": {
                        "primaryRenderer": { "playlistPanelVideoRenderer": row(primary, kind(primary)) },
                        "counterpart": [ { "counterpartRenderer": { "playlistPanelVideoRenderer": row(other, kind(other)) } } ]
                    } }
                ] } } })
                .to_string();
                assert_eq!(
                    song_in_radio(&wrapped, "abcdefghijk")
                        .unwrap()
                        .map(|t| t.key),
                    Some("yt:songversion".into())
                );
            }
            let upload = json!({ "contents": { "playlistPanelRenderer": { "contents": [
                { "playlistPanelVideoRenderer": row("abcdefghijk", "MUSIC_VIDEO_TYPE_UGC") },
                { "playlistPanelVideoRenderer": row("othersong01", SONG_VIDEO_TYPE) }
            ] } } })
            .to_string();
            assert_eq!(
                song_in_radio(&upload, "abcdefghijk").unwrap(),
                None,
                "another row's song is not its version"
            );
            assert!(song_in_radio("not json", "abcdefghijk").is_err());
        }
    }
}
