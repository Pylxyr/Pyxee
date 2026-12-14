//! Library > Playlists > From a link: a public playlist's link becomes a Pyxee playlist, with no account and no
//! developer setup. Only services that hand out a public playlist's songs in the open are read:
//!
//! - `YouTube` and `YouTube` Music: the songs come from `YouTube` Music itself (the same service Pyxee plays from), so
//!   nothing has to be matched;
//! - Deezer: its public API (`api.deezer.com`, no key) gives the names; each song is then found on `YouTube` Music,
//!   like a song list from a file.
//!
//! Links of services that do not (Spotify, Apple Music, `SoundCloud`, Tidal) are recognised only to say what to use
//! instead. Nothing is sent anywhere until the listener pastes a link and asks for the import, and then only to the
//! service the link names.

// Tauri hands a command its arguments by value (`AppHandle`): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::TrackDto;
use crate::playlist_file::{self, ImportedPlaylistDto};
use crate::state::{AppState, now_ms, with_library};
use pyxee_sources::songlist::{Listed, MAX_LISTED, SongList};
use serde_json::Value;
use std::time::Duration;
use tauri::{AppHandle, Manager, Url};

const DEEZER_API: &str = "https://api.deezer.com";
/// Deezer gives at most this many songs a request.
const DEEZER_PAGE: usize = 100;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
/// A Deezer answer is a page of 100 songs: far below this.
const MAX_ANSWER_BYTES: u64 = 4 * 1024 * 1024;
/// The longest link read (a link with tracking parameters is still well below).
const MAX_LINK_CHARS: usize = 2_000;
/// The longest title or artist kept from Deezer.
const MAX_TEXT: usize = 200;

/// What a pasted link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A `YouTube` playlist (its `list=` id).
    Youtube(String),
    Deezer(u64),
    /// A Deezer share link (`link.deezer.com/s/...`): one redirect away from the playlist's own link.
    DeezerShort(String),
    /// A link of a service whose playlists cannot be read without an account: its name.
    Unsupported(&'static str),
}

/// Reads what a pasted link names; `None` for anything that is not a playlist link of a known service.
#[must_use]
pub fn parse_link(text: &str) -> Option<Link> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_LINK_CHARS {
        return None;
    }
    let with_scheme = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let url = Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "https" | "http") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let segments: Vec<&str> = url
        .path_segments()
        .map_or_default(|s| s.filter(|p| !p.is_empty()).collect());
    match host {
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" => {
            let list = url
                .query_pairs()
                .find(|(k, _)| k == "list")
                .map(|(_, v)| v.into_owned())?;
            pyxee_sources::ytmusic::check_playlist_id(&list).ok()?;
            Some(Link::Youtube(list))
        }
        "deezer.com" => {
            // `/playlist/<id>`, or with the site's language first: `/en/playlist/<id>`.
            let at = segments.iter().position(|s| *s == "playlist")?;
            let id = segments.get(at + 1)?;
            (at <= 1 && id.chars().all(|c| c.is_ascii_digit()))
                .then(|| id.parse().ok())
                .flatten()
                .map(Link::Deezer)
        }
        "link.deezer.com" => {
            let code = segments.join("/");
            (!code.is_empty()
                && code
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '-' || c == '_'))
            .then(|| Link::DeezerShort(format!("https://link.deezer.com/{code}")))
        }
        "open.spotify.com" | "spotify.link" => Some(Link::Unsupported("Spotify")),
        "music.apple.com" => Some(Link::Unsupported("Apple Music")),
        "soundcloud.com" | "on.soundcloud.com" | "m.soundcloud.com" => {
            Some(Link::Unsupported("SoundCloud"))
        }
        "tidal.com" | "listen.tidal.com" => Some(Link::Unsupported("Tidal")),
        _ => None,
    }
}

/// What to say for a link that is not one Pyxee reads.
fn unsupported(service: &str) -> String {
    if service == "Spotify" {
        "Spotify does not share a playlist's songs without an account. Use From Spotify (with your own Spotify app), or export the playlist as a CSV and use Import playlist.".into()
    } else {
        format!(
            "{service} does not share a playlist's songs without an account. Export the playlist as a CSV or text list (a converter can) and use Import playlist."
        )
    }
}

const NOT_A_LINK: &str = "That is not a playlist link Pyxee can read. Paste the link of a public YouTube, YouTube Music or Deezer playlist.";

fn agent() -> ureq::Agent {
    pyxee_net::agent_config()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(HTTP_TIMEOUT))
        .user_agent(concat!("Pyxee/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        // A share link's one redirect is followed by hand, and only to Deezer's own site.
        .max_redirects(0)
        .build()
        .into()
}

/// Text from outside: no control characters, trimmed and capped.
fn clean(text: &str) -> String {
    let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
    cleaned.trim().chars().take(MAX_TEXT).collect()
}

/// The playlist a Deezer share link leads to: its one redirect must point at a Deezer playlist.
fn resolve_deezer_short(agent: &ureq::Agent, url: &str) -> Result<u64, String> {
    let answer = agent.get(url).call().map_err(|_| {
        "Deezer could not be reached. Check the connection and try again.".to_string()
    })?;
    let to = answer
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    match parse_link(to) {
        Some(Link::Deezer(id)) => Ok(id),
        _ => Err("That Deezer link does not lead to a playlist (it may have expired).".into()),
    }
}

/// One Deezer API answer, as JSON; Deezer's own error (a private or deleted playlist) as a message.
fn deezer_get(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    let mut answer = agent.get(url).call().map_err(|_| {
        "Deezer could not be reached. Check the connection and try again.".to_string()
    })?;
    let status = answer.status().as_u16();
    let body = answer
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER_BYTES)
        .read_to_string()
        .map_err(|_| "Deezer's answer could not be read.".to_string())?;
    if status != 200 {
        return Err(format!(
            "Deezer answered with an error ({status}). Try again later."
        ));
    }
    let v: Value = serde_json::from_str(&body)
        .map_err(|_| "Deezer's answer could not be read.".to_string())?;
    if v.get("error").is_some() {
        return Err("That Deezer playlist cannot be read: it may be private or deleted.".into());
    }
    Ok(v)
}

/// A Deezer playlist's name and how many songs it says it has.
pub fn parse_deezer_playlist(v: &Value) -> Result<(String, usize), String> {
    let name = v
        .get("title")
        .and_then(Value::as_str)
        .map(clean)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "Deezer's answer could not be read.".to_string())?;
    let total = v
        .get("nb_tracks")
        .and_then(Value::as_u64)
        .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
    Ok((name, total))
}

/// The songs of one page of a Deezer playlist (`/playlist/<id>/tracks`), in order. A song without a title is left out.
pub fn parse_deezer_tracks(v: &Value) -> Vec<Listed> {
    v.get("data")
        .and_then(Value::as_array)
        .map_or_default(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let title = clean(row.get("title").and_then(Value::as_str)?);
                    if title.is_empty() {
                        return None;
                    }
                    let artist = row
                        .pointer("/artist/name")
                        .and_then(Value::as_str)
                        .map_or_default(clean);
                    let duration_ms = row
                        .get("duration")
                        .and_then(Value::as_u64)
                        .filter(|s| *s > 0)
                        .map(|s| s * 1000);
                    Some(Listed {
                        title,
                        artist,
                        duration_ms,
                    })
                })
                .collect()
        })
}

/// A Deezer playlist as a song list: its name and up to [`MAX_LISTED`] songs, a page of [`DEEZER_PAGE`] at a time.
fn deezer_playlist(agent: &ureq::Agent, api: &str, id: u64) -> Result<SongList, String> {
    let (name, total) =
        parse_deezer_playlist(&deezer_get(agent, &format!("{api}/playlist/{id}"))?)?;
    let mut songs: Vec<Listed> = Vec::new();
    while songs.len() < total.min(MAX_LISTED) {
        let page = deezer_get(
            agent,
            &format!(
                "{api}/playlist/{id}/tracks?index={}&limit={DEEZER_PAGE}",
                songs.len()
            ),
        )?;
        let got = parse_deezer_tracks(&page);
        let rows = page
            .get("data")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if rows == 0 {
            break;
        }
        songs.extend(got);
        if rows < DEEZER_PAGE {
            break;
        }
    }
    songs.truncate(MAX_LISTED);
    let cut = total.saturating_sub(MAX_LISTED);
    Ok(SongList {
        name: Some(name),
        songs,
        cut,
    })
}

/// Library > Playlists > From a link: makes a new playlist of the public playlist `link` names. A `YouTube` playlist is
/// saved as it is (its first 100 songs); a Deezer one is matched song by song on `YouTube` Music, which reports its
/// progress like a song list from a file.
#[tauri::command]
pub async fn playlist_import_link(
    app: AppHandle,
    link: String,
) -> Result<ImportedPlaylistDto, String> {
    match parse_link(&link) {
        None => Err(NOT_A_LINK.into()),
        Some(Link::Unsupported(service)) => Err(unsupported(service)),
        Some(Link::Youtube(id)) => import_youtube(&app, id).await,
        Some(Link::Deezer(id)) => import_deezer(&app, Ok(id)).await,
        Some(Link::DeezerShort(url)) => {
            let id =
                tauri::async_runtime::spawn_blocking(move || resolve_deezer_short(&agent(), &url))
                    .await
                    .map_err(|e| e.to_string())?;
            import_deezer(&app, id).await
        }
    }
}

async fn import_youtube(app: &AppHandle, id: String) -> Result<ImportedPlaylistDto, String> {
    let source = app.state::<AppState>().source.clone();
    let (name, songs) = tauri::async_runtime::spawn_blocking(move || source.named_playlist(&id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("That YouTube playlist could not be read: {e}"))?;
    let songs: Vec<TrackDto> = songs.iter().map(TrackDto::from).collect();
    if songs.is_empty() {
        return Err(
            "That YouTube playlist has no songs Pyxee can play (it may be private or gone).".into(),
        );
    }
    let name = playlist_file::plain(
        name.as_deref().unwrap_or("YouTube playlist"),
        playlist_file::MAX_NAME_CHARS,
    );
    let id = with_library(app, |l| l.create_playlist(&name, &songs, now_ms()))?;
    let count = songs.len();
    Ok(ImportedPlaylistDto {
        id,
        name,
        songs: u32::try_from(count).unwrap_or(u32::MAX),
        skipped: 0,
        retryable: None,
        // YouTube Music's first page is all that is read.
        stopped: (count >= pyxee_sources::ytmusic::PLAYLIST_MAX).then(|| {
            format!(
                "Pyxee reads the first {} songs of a YouTube playlist.",
                pyxee_sources::ytmusic::PLAYLIST_MAX
            )
        }),
    })
}

async fn import_deezer(
    app: &AppHandle,
    id: Result<u64, String>,
) -> Result<ImportedPlaylistDto, String> {
    let id = id?;
    let list =
        tauri::async_runtime::spawn_blocking(move || deezer_playlist(&agent(), DEEZER_API, id))
            .await
            .map_err(|e| e.to_string())??;
    if list.songs.is_empty() {
        return Err("That Deezer playlist has no songs.".into());
    }
    playlist_file::import_song_list(app, list, "Deezer playlist").await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn youtube_and_youtube_music_playlist_links_give_their_list_id() {
        for text in [
            "https://www.youtube.com/playlist?list=PLabcdefghij123&si=tracking",
            "https://music.youtube.com/playlist?list=PLabcdefghij123",
            "youtube.com/watch?v=dQw4w9WgXcQ&list=PLabcdefghij123",
            "  https://m.youtube.com/playlist?list=PLabcdefghij123  ",
        ] {
            assert_eq!(
                parse_link(text),
                Some(Link::Youtube("PLabcdefghij123".into())),
                "{text}"
            );
        }
        // A song alone, or a list id that is not one, is not a playlist link.
        assert_eq!(
            parse_link("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            None
        );
        assert_eq!(
            parse_link("https://www.youtube.com/playlist?list=a/../b"),
            None
        );
    }

    #[test]
    fn deezer_playlist_links_give_their_number_in_every_form() {
        for text in [
            "https://www.deezer.com/en/playlist/3155776842",
            "https://deezer.com/playlist/3155776842?utm_source=share",
            "www.deezer.com/fr/playlist/3155776842/",
        ] {
            assert_eq!(
                parse_link(text),
                Some(Link::Deezer(3_155_776_842)),
                "{text}"
            );
        }
        assert_eq!(
            parse_link("https://link.deezer.com/s/30AbCdEfG"),
            Some(Link::DeezerShort(
                "https://link.deezer.com/s/30AbCdEfG".into()
            ))
        );
        // An album, an artist, or something that is not a number is not a playlist.
        assert_eq!(parse_link("https://www.deezer.com/en/album/302127"), None);
        assert_eq!(parse_link("https://www.deezer.com/en/playlist/12ab"), None);
        assert_eq!(parse_link("https://www.deezer.com/a/b/playlist/1"), None);
    }

    #[test]
    fn links_of_services_that_need_an_account_are_named_and_the_rest_are_not_links() {
        assert_eq!(
            parse_link("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=x"),
            Some(Link::Unsupported("Spotify"))
        );
        assert_eq!(
            parse_link(
                "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb"
            ),
            Some(Link::Unsupported("Apple Music"))
        );
        assert_eq!(
            parse_link("https://soundcloud.com/a/sets/b"),
            Some(Link::Unsupported("SoundCloud"))
        );
        assert_eq!(
            parse_link("https://tidal.com/browse/playlist/x"),
            Some(Link::Unsupported("Tidal"))
        );
        assert!(unsupported("Spotify").contains("From Spotify"));
        for text in [
            "",
            "hello there",
            "ftp://deezer.com/playlist/1",
            "https://example.com/playlist?list=PLabcdefghij123",
            "file:///C:/x",
        ] {
            assert_eq!(parse_link(text), None, "{text}");
        }
        assert_eq!(
            parse_link(&format!(
                "https://deezer.com/playlist/1?{}",
                "a".repeat(MAX_LINK_CHARS)
            )),
            None
        );
    }

    #[test]
    fn a_deezer_playlist_gives_its_name_and_its_songs_cleaned() {
        let head = json!({ "title": " Top\u{7} Worldwide ", "nb_tracks": 100 });
        assert_eq!(
            parse_deezer_playlist(&head).unwrap(),
            ("Top Worldwide".to_string(), 100)
        );
        assert!(parse_deezer_playlist(&json!({ "title": "  " })).is_err());
        let page = json!({ "data": [
            { "title": "All I Want for Christmas Is You", "duration": 241, "artist": { "name": "Mariah Carey" } },
            { "title": "", "duration": 100, "artist": { "name": "Nobody" } },
            { "title": "No artist", "duration": 0 },
        ], "total": 3 });
        assert_eq!(
            parse_deezer_tracks(&page),
            [
                Listed {
                    title: "All I Want for Christmas Is You".into(),
                    artist: "Mariah Carey".into(),
                    duration_ms: Some(241_000)
                },
                Listed {
                    title: "No artist".into(),
                    artist: String::new(),
                    duration_ms: None
                },
            ]
        );
        assert_eq!(parse_deezer_tracks(&json!({})), Vec::<Listed>::new());
    }

    /// A Deezer API stand-in on a local port: answers `/playlist/<id>` and its pages of songs.
    fn fake_deezer(total: usize) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            for stream in server.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut first = String::new();
                BufReader::new(&stream).read_line(&mut first).unwrap();
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
                let body = if path == "/playlist/7" {
                    json!({ "title": "Road trip", "nb_tracks": total }).to_string()
                } else if let Some(q) = path.strip_prefix("/playlist/7/tracks?") {
                    let index: usize = q
                        .split('&')
                        .find_map(|p| p.strip_prefix("index="))
                        .unwrap()
                        .parse()
                        .unwrap();
                    let rows: Vec<Value> = (index..total.min(index + DEEZER_PAGE))
                        .map(|i| json!({ "title": format!("Song {i}"), "duration": 200, "artist": { "name": "A" } }))
                        .collect();
                    json!({ "data": rows, "total": total }).to_string()
                } else {
                    json!({ "error": { "type": "DataException", "message": "no data", "code": 800 } }).to_string()
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn a_deezer_playlist_is_read_page_by_page_up_to_the_most_a_list_holds() {
        let api = fake_deezer(250);
        let list = deezer_playlist(&agent(), &api, 7).unwrap();
        assert_eq!(list.name.as_deref(), Some("Road trip"));
        assert_eq!(list.songs.len(), 250);
        assert_eq!(list.songs[249].title, "Song 249");
        assert_eq!(list.cut, 0);

        let api = fake_deezer(MAX_LISTED + 30);
        let list = deezer_playlist(&agent(), &api, 7).unwrap();
        assert_eq!(list.songs.len(), MAX_LISTED);
        assert_eq!(list.cut, 30);
    }

    #[test]
    fn a_private_or_missing_deezer_playlist_says_so() {
        let api = fake_deezer(3);
        let e = deezer_playlist(&agent(), &api, 8).unwrap_err();
        assert!(e.contains("private or deleted"), "{e}");
    }

    #[test]
    #[ignore = "reaches Deezer and YouTube Music over the network: run it on demand"]
    fn live_a_real_deezer_playlist_and_a_real_youtube_music_playlist_are_read() {
        let list = deezer_playlist(&agent(), DEEZER_API, 3_155_776_842).unwrap();
        assert!(list.name.is_some());
        assert!(list.songs.len() >= 50, "{}", list.songs.len());
        assert!(list.songs.iter().all(|s| !s.artist.is_empty()));
        let (name, songs) = pyxee_sources::ytmusic::fetch_named_playlist(
            pyxee_sources::ytmusic::BROWSE_ENDPOINT,
            "PL4fGSI1pDJn6puJdseH2Rt9sMvt9E2M4i",
        )
        .unwrap();
        assert!(name.is_some_and(|n| !n.is_empty()));
        assert!(songs.len() >= 50, "{}", songs.len());
    }
}
