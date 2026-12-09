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

use crate::{SourceError, TrackInfo, UNKNOWN_ARTIST};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ureq::http::header::{CONTENT_TYPE, COOKIE, ORIGIN, USER_AGENT as USER_AGENT_HEADER};

mod artist;
mod charts;
mod explore;
mod playlist;
mod radio;
mod search;

pub use artist::*;
pub use charts::*;
pub use explore::*;
pub use playlist::*;
pub use radio::*;
pub use search::*;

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
mod tests;
