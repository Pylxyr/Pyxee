//! Importing the listener's own Spotify playlists, through Spotify's official Web API and with the listener's own app
//! (its client id; Pyxee has none of its own). Only the songs' names, artists and lengths are read, and each song is then
//! looked up on `YouTube` Music like a song list (`list_import`). No Spotify audio is ever asked for.
//!
//! Signing in is OAuth 2.0's authorization code flow with PKCE (RFC 7636), which needs no client secret: the browser
//! opens Spotify's own page, the listener allows the app there, and Spotify sends the browser back to a one-time
//! address on this computer (`http://127.0.0.1:<port>/callback`, a port picked for each sign-in; Spotify accepts any
//! port for a loopback address registered without one). The code that arrives there is traded for tokens. Only the
//! refresh token is kept, in the Windows Credential Manager; elsewhere it is kept in memory until Pyxee quits. Nothing
//! is ever logged that holds a token, a code or the verifier.
//!
//! What can be read follows Spotify's rules for apps in development mode (February 2026): a playlist's songs only for
//! playlists the listener owns or collaborates on (`GET /playlists/{id}/items`, each row's song under `item`), and the
//! listener's Liked Songs (`GET /me/tracks`).

use crate::dto::{SpotifyPlaylistDto, SpotifyStatusDto};
use crate::playlist_file::ImportedPlaylistDto;
use crate::shell::{ShellState, vault};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use pyxee_sources::songlist::{Listed, MAX_LISTED, SongList};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Url};

/// The name of the refresh token's entry in the Windows Credential Manager (removed by the uninstaller with the app's
/// data, `installer/hooks.nsh`; a test keeps the two names alike).
pub const VAULT_TARGET: &str = "Pyxee Spotify sign-in";
/// What is asked of the listener: reading their playlists (private and collaborative ones too) and their Liked Songs.
pub const SCOPES: &str = "playlist-read-private playlist-read-collaborative user-library-read";
/// The id that stands for the listener's Liked Songs among the playlists.
pub const LIKED: &str = "liked";
/// How long the browser has to come back after the sign-in page opened.
pub const SIGN_IN_WINDOW: Duration = Duration::from_mins(5);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
/// The most Spotify lists in one page.
const PAGE: usize = 50;
/// Playlists listed at most (a page each fifty).
const MAX_PLAYLISTS: usize = 500;
/// A token is renewed this long before Spotify says it ends.
const RENEW_BEFORE: Duration = Duration::from_mins(1);
/// The longest wait that a "slow down" answer (`Retry-After`) is followed with; a longer one fails instead.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
/// The longest name or artist kept.
const MAX_TEXT: usize = 200;
/// The largest answer read.
const MAX_ANSWER_BYTES: u64 = 8 << 20;

/// Where Spotify is reached; tests point these at a local server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.spotify.com/authorize".into(),
            token: "https://accounts.spotify.com/api/token".into(),
            api: "https://api.spotify.com/v1".into(),
        }
    }
}

/// `bytes` random bytes from the system's generator, as base64url text (no padding).
fn random_text(bytes: usize) -> Result<String, String> {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(b))
}

/// The PKCE pair: a secret verifier that stays here and its SHA-256 challenge, which goes to the sign-in page.
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    /// 64 random bytes make 86 characters, within the 43 to 128 that RFC 7636 asks for.
    pub fn new() -> Result<Self, String> {
        Ok(Self::from_verifier(random_text(64)?))
    }

    fn from_verifier(verifier: String) -> Self {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Self {
            verifier,
            challenge,
        }
    }
}

/// The address of Spotify's sign-in page for this sign-in.
pub fn authorize_url(
    endpoints: &Endpoints,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<String, String> {
    Url::parse_with_params(
        &endpoints.authorize,
        [
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("state", state),
            ("scope", SCOPES),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge),
        ],
    )
    .map(String::from)
    .map_err(|e| e.to_string())
}

/// Why signing in did not end with a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackError {
    /// The address came back without this sign-in's `state`: not an answer to it (ignored, the wait goes on).
    NotOurs,
    /// Spotify said no (`error=access_denied` when the listener pressed Cancel).
    Refused(String),
    TimedOut,
    Io(String),
}

impl std::fmt::Display for CallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOurs => f.write_str("the browser came back from somewhere else"),
            Self::Refused(e) if e == "access_denied" => {
                f.write_str("Pyxee was not allowed on Spotify")
            }
            Self::Refused(e) => write!(f, "Spotify did not sign you in ({e})"),
            Self::TimedOut => f.write_str("signing in to Spotify took too long; try again"),
            Self::Io(e) => write!(f, "the sign-in could not be received ({e})"),
        }
    }
}

/// Reads the address the browser came back to (`/callback?code=...&state=...`): the code, if it answers this sign-in.
pub fn parse_callback(target: &str, state: &str) -> Result<String, CallbackError> {
    let url =
        Url::parse(&format!("http://127.0.0.1{target}")).map_err(|_| CallbackError::NotOurs)?;
    let param = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    if url.path() != "/callback" || param("state").as_deref() != Some(state) {
        return Err(CallbackError::NotOurs);
    }
    if let Some(error) = param("error") {
        // Only a short code of Spotify's own goes into a message.
        let error: String = error
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(40)
            .collect();
        return Err(CallbackError::Refused(error));
    }
    param("code")
        .filter(|c| !c.is_empty() && c.len() <= 2048)
        .ok_or(CallbackError::NotOurs)
}

/// The one-time address on this computer that Spotify sends the browser back to.
pub struct Callback {
    listener: TcpListener,
    pub redirect_uri: String,
}

const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Pyxee</title><body style=\"font:16px system-ui;margin:3em\"><h1>Signed in to Spotify</h1><p>You can close this tab and go back to Pyxee.</p>";
const REFUSED_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Pyxee</title><body style=\"font:16px system-ui;margin:3em\"><h1>Not signed in</h1><p>Spotify did not sign you in. You can close this tab.</p>";

impl Callback {
    /// Listens on a free port of the loopback address only (nothing outside this computer can reach it).
    pub fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
        })
    }

    /// Waits until the browser comes back with this sign-in's answer, or `deadline`. Other requests (a favicon, a
    /// stray address) get a 404 and the wait goes on.
    pub fn wait(self, state: &str, deadline: Instant) -> Result<String, CallbackError> {
        self.listener
            .set_nonblocking(true)
            .map_err(|e| CallbackError::Io(e.to_string()))?;
        loop {
            match self.listener.accept() {
                Ok((conn, _)) => match answer(conn, state) {
                    Err(CallbackError::NotOurs) => {}
                    done => return done,
                },
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(CallbackError::TimedOut);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(CallbackError::Io(e.to_string())),
            }
        }
    }
}

/// Reads one request and answers it with a short page.
fn answer(mut conn: TcpStream, state: &str) -> Result<String, CallbackError> {
    let _ = conn.set_nonblocking(false);
    let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match conn.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&head);
    let target = text
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("GET "))
        .and_then(|l| l.split(' ').next())
        .unwrap_or_default();
    let result = parse_callback(target, state);
    let (status, page) = match &result {
        Ok(_) => ("200 OK", DONE_PAGE),
        Err(CallbackError::Refused(_)) => ("200 OK", REFUSED_PAGE),
        Err(_) => ("404 Not Found", ""),
    };
    let _ = write!(
        conn,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = conn.flush();
    result
}

/// What Spotify's token endpoint gave. No `Debug`, so nothing can print a token by accident.
#[derive(Clone)]
struct Tokens {
    access: String,
    refresh: Option<String>,
    expires_at: Instant,
}

/// Reads a token answer. A refresh may come without a new refresh token: the one there was stays.
fn parse_tokens(body: &str, kept_refresh: Option<&str>) -> Result<Tokens, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "Spotify's sign-in answer was not JSON".to_string())?;
    let access = v
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .ok_or("Spotify's sign-in answer had no access token")?;
    if v.get("token_type")
        .and_then(Value::as_str)
        .is_some_and(|t| !t.eq_ignore_ascii_case("bearer"))
    {
        return Err("Spotify's sign-in answer is of an unknown kind".into());
    }
    let expires_in = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
    Ok(Tokens {
        access: access.to_string(),
        refresh: v
            .get("refresh_token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .or(kept_refresh)
            .map(str::to_string),
        expires_at: Instant::now() + Duration::from_secs(expires_in.clamp(60, 86_400)),
    })
}

/// A playlist of the listener's, as the import lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    /// Spotify's id, or [`LIKED`].
    pub id: String,
    pub name: String,
    pub owner: String,
    /// How many songs it has; `None` when Spotify does not share them (a playlist the listener only follows).
    pub total: Option<u32>,
    pub image: Option<String>,
}

/// Why a request to Spotify failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The sign-in is no longer valid (revoked, or the app's settings changed): sign in again.
    SignedOut,
    Forbidden,
    RateLimited,
    Offline,
    Other(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SignedOut => f.write_str("Spotify signed Pyxee out. Connect again in Settings > Connections."),
            Self::Forbidden => f.write_str("Spotify does not share the songs of that playlist (only playlists you made or collaborate on can be read)."),
            Self::RateLimited => f.write_str("Spotify is limiting requests right now. Try again in a minute."),
            Self::Offline => f.write_str("Spotify can't be reached. Check your connection."),
            Self::Other(e) => write!(f, "Spotify: {e}"),
        }
    }
}

/// A signed-in connection to the Web API.
pub struct Client {
    agent: ureq::Agent,
    endpoints: Endpoints,
    /// The listener's own app.
    app_id: String,
    tokens: Tokens,
    /// The refresh token changed since it was last saved (Spotify may hand out a new one with a refresh).
    refresh_changed: bool,
}

fn agent() -> ureq::Agent {
    pyxee_net::agent_config()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(HTTP_TIMEOUT))
        .user_agent(concat!("Pyxee/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        // A redirect would carry the token to wherever it points.
        .max_redirects(0)
        .build()
        .into()
}

/// One form POST to the token endpoint.
fn token_request(
    agent: &ureq::Agent,
    url: &str,
    form: &[(&str, &str)],
    kept_refresh: Option<&str>,
) -> Result<Tokens, ApiError> {
    let mut answer = agent
        .post(url)
        .send_form(form.iter().copied())
        .map_err(|_| ApiError::Offline)?;
    let status = answer.status().as_u16();
    let body = answer
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER_BYTES)
        .read_to_string()
        .unwrap_or_default();
    match status {
        200 => parse_tokens(&body, kept_refresh).map_err(ApiError::Other),
        // `invalid_grant`: the code or the refresh token is no longer good.
        400 | 401 => Err(ApiError::SignedOut),
        429 => Err(ApiError::RateLimited),
        s => Err(ApiError::Other(format!("sign-in failed (HTTP {s})"))),
    }
}

impl Client {
    /// Signs in: opens Spotify's page with `open` and waits up to `window` for the browser to come back.
    pub fn sign_in(
        endpoints: Endpoints,
        client_id: &str,
        open: impl FnOnce(&str) -> Result<(), String>,
        window: Duration,
    ) -> Result<Self, String> {
        let pkce = Pkce::new()?;
        let state = random_text(16)?;
        let callback = Callback::bind()?;
        let redirect = callback.redirect_uri.clone();
        open(&authorize_url(
            &endpoints,
            client_id,
            &redirect,
            &state,
            &pkce.challenge,
        )?)?;
        let code = callback
            .wait(&state, Instant::now() + window)
            .map_err(|e| e.to_string())?;
        let agent = agent();
        let tokens = token_request(
            &agent,
            &endpoints.token,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &redirect),
                ("client_id", client_id),
                ("code_verifier", &pkce.verifier),
            ],
            None,
        )
        .map_err(|e| match e {
            ApiError::SignedOut => "Spotify did not accept the sign-in. Check that the app's redirect URI is http://127.0.0.1 and that your account is added to the app.".to_string(),
            e => e.to_string(),
        })?;
        Ok(Self {
            agent,
            endpoints,
            app_id: client_id.to_string(),
            tokens,
            refresh_changed: true,
        })
    }

    /// Picks up a sign-in kept from before (its refresh token).
    pub fn resume(endpoints: Endpoints, client_id: &str, refresh: &str) -> Result<Self, ApiError> {
        let mut c = Self {
            agent: agent(),
            endpoints,
            app_id: client_id.to_string(),
            tokens: Tokens {
                access: String::new(),
                refresh: Some(refresh.to_string()),
                expires_at: Instant::now(),
            },
            refresh_changed: false,
        };
        c.renew()?;
        Ok(c)
    }

    /// The refresh token, when it changed since this was last asked (to be saved again).
    pub fn take_new_refresh(&mut self) -> Option<String> {
        if std::mem::take(&mut self.refresh_changed) {
            self.tokens.refresh.clone()
        } else {
            None
        }
    }

    fn renew(&mut self) -> Result<(), ApiError> {
        let refresh = self.tokens.refresh.clone().ok_or(ApiError::SignedOut)?;
        let tokens = token_request(
            &self.agent,
            &self.endpoints.token,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", &self.app_id),
            ],
            Some(&refresh),
        )?;
        self.refresh_changed |= tokens.refresh.as_deref() != Some(refresh.as_str());
        self.tokens = tokens;
        Ok(())
    }

    /// One GET of the API, as JSON. Only addresses under the API's own root are asked (a `next` link from an answer
    /// included), so the token never goes anywhere else. An ended access token is renewed once; a "slow down" with a
    /// short `Retry-After` is waited out twice at most.
    fn get(&mut self, url: &str) -> Result<Value, ApiError> {
        if !url.starts_with(&format!("{}/", self.endpoints.api)) {
            return Err(ApiError::Other("an address outside the API".into()));
        }
        let mut renewed = false;
        let mut waits = 0;
        loop {
            if Instant::now() + RENEW_BEFORE >= self.tokens.expires_at {
                self.renew()?;
                renewed = true;
            }
            let mut answer = self
                .agent
                .get(url)
                .header("Authorization", &format!("Bearer {}", self.tokens.access))
                .header("Accept", "application/json")
                .call()
                .map_err(|_| ApiError::Offline)?;
            let status = answer.status().as_u16();
            match status {
                200 => {
                    let body = answer
                        .body_mut()
                        .with_config()
                        .limit(MAX_ANSWER_BYTES)
                        .read_to_string()
                        .map_err(|e| ApiError::Other(e.to_string()))?;
                    return serde_json::from_str(&body)
                        .map_err(|_| ApiError::Other("an answer that is not JSON".into()));
                }
                401 if !renewed => {
                    self.renew()?;
                    renewed = true;
                }
                401 => return Err(ApiError::SignedOut),
                403 | 404 => return Err(ApiError::Forbidden),
                429 => {
                    let wait = answer
                        .headers()
                        .get("Retry-After")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.trim().parse::<u64>().ok())
                        .map_or(Duration::from_secs(1), Duration::from_secs);
                    if waits >= 2 || wait > MAX_RETRY_AFTER {
                        return Err(ApiError::RateLimited);
                    }
                    waits += 1;
                    std::thread::sleep(wait);
                }
                s => return Err(ApiError::Other(format!("HTTP {s}"))),
            }
        }
    }

    /// Every row of a paged list, following `next` until `max` rows (or the list) end.
    fn rows(&mut self, first: String, max: usize) -> Result<Vec<Value>, ApiError> {
        let mut out = Vec::new();
        let mut next = Some(first);
        while let Some(url) = next.take() {
            let page = self.get(&url)?;
            let items = page.get("items").and_then(Value::as_array);
            out.extend(items.into_iter().flatten().cloned());
            if out.len() >= max {
                out.truncate(max);
                break;
            }
            next = page
                .get("next")
                .and_then(Value::as_str)
                .filter(|n| !items.is_none_or(Vec::is_empty) && !n.is_empty())
                .map(str::to_string);
        }
        Ok(out)
    }

    /// The listener's Liked Songs first, then their playlists as Spotify orders them.
    pub fn playlists(&mut self) -> Result<Vec<Playlist>, ApiError> {
        let api = self.endpoints.api.clone();
        let liked = self.get(&format!("{api}/me/tracks?limit=1"))?;
        let mut out = vec![Playlist {
            id: LIKED.into(),
            name: "Liked Songs".into(),
            owner: String::new(),
            total: liked
                .get("total")
                .and_then(Value::as_u64)
                .map(|t| u32::try_from(t).unwrap_or(u32::MAX)),
            image: None,
        }];
        let rows = self.rows(format!("{api}/me/playlists?limit={PAGE}"), MAX_PLAYLISTS)?;
        out.extend(rows.iter().filter_map(playlist_of));
        Ok(out)
    }

    /// The songs of the playlist `id` (or [`LIKED`]), in order, as a song list to look up.
    pub fn songs(&mut self, id: &str) -> Result<SongList, ApiError> {
        let api = self.endpoints.api.clone();
        let (url, key) = if id == LIKED {
            (format!("{api}/me/tracks?limit={PAGE}"), "track")
        } else if is_spotify_id(id) {
            (
                format!("{api}/playlists/{id}/items?limit={PAGE}&additional_types=track"),
                "item",
            )
        } else {
            return Err(ApiError::Other("that is not a playlist".into()));
        };
        // One more than the list keeps, to count what is cut.
        let rows = self.rows(url, MAX_LISTED + PAGE)?;
        let mut list = SongList::default();
        for row in &rows {
            // The rows of a playlist moved their song from `track` to `item` in February 2026; both are read.
            let song = row
                .get(key)
                .filter(|v| v.is_object())
                .or_else(|| row.get("track").filter(|v| v.is_object()))
                .and_then(listed_of);
            if let Some(song) = song {
                if list.songs.len() < MAX_LISTED {
                    list.songs.push(song);
                } else {
                    list.cut += 1;
                }
            }
        }
        Ok(list)
    }
}

/// A Spotify id: base62, 22 characters as Spotify hands them out (a little more is let through, nothing else).
fn is_spotify_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn short(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// A playlist row of `/me/playlists`.
fn playlist_of(v: &Value) -> Option<Playlist> {
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|i| is_spotify_id(i))?;
    let name = short(v.get("name").and_then(Value::as_str)?);
    // `items` (since February 2026; `tracks` before) is there only when Spotify shares the playlist's songs.
    let total = ["items", "tracks"]
        .iter()
        .find_map(|k| v.get(*k)?.get("total")?.as_u64())
        .map(|t| u32::try_from(t).unwrap_or(u32::MAX));
    Some(Playlist {
        id: id.to_string(),
        name: if name.is_empty() {
            "Untitled".into()
        } else {
            name
        },
        owner: short(
            v.pointer("/owner/display_name")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        total,
        image: v
            .pointer("/images/0/url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(str::to_string),
    })
}

/// A song of a playlist or of Liked Songs; podcast episodes and rows without a name are left out. Songs of the
/// listener's own files (`is_local`) are kept: their name and artist are all the look-up needs.
fn listed_of(item: &Value) -> Option<Listed> {
    if item
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t != "track")
    {
        return None;
    }
    let title = short(item.get("name").and_then(Value::as_str)?);
    if title.is_empty() {
        return None;
    }
    Some(Listed {
        title,
        // The first artist is the main one; the look-up finds a song credited to several by any of them.
        artist: short(
            item.pointer("/artists/0/name")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        duration_ms: item
            .get("duration_ms")
            .and_then(Value::as_u64)
            .filter(|ms| *ms > 0),
    })
}

/// What the window shows of a playlist (see [`Playlist`]).
pub fn playlist_dto(p: &Playlist) -> SpotifyPlaylistDto {
    SpotifyPlaylistDto {
        id: p.id.clone(),
        name: p.name.clone(),
        owner: p.owner.clone(),
        total: p.total,
        image: p.image.clone(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The app's side: the sign-in while Pyxee runs, and the window's commands
// ---------------------------------------------------------------------------------------------------------------

/// The sign-in while Pyxee runs. It is picked up from the Windows Credential Manager the first time it is needed; on a
/// system without one it lives only here, until Pyxee quits.
#[derive(Default)]
pub struct SpotifyState {
    account: Mutex<Account>,
    // Serialize refreshes without making disconnect wait for a network request.
    requests: Mutex<()>,
}

#[derive(Default)]
struct Account {
    generation: u64,
    client: Option<Client>,
    memory: Option<String>,
    signing_in: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Account {
    fn saved_refresh(&self) -> Option<String> {
        self.memory.clone().or_else(|| vault::load(VAULT_TARGET))
    }

    fn check(&self, generation: u64) -> Result<(), String> {
        if self.generation != generation {
            return Err("The Spotify connection changed. Try again.".into());
        }
        Ok(())
    }

    fn commit(&mut self, generation: u64, mut client: Client) -> Result<(), String> {
        self.check(generation)?;
        if let Some(token) = client.take_new_refresh() {
            self.memory = vault::store(VAULT_TARGET, &token).err().map(|_| token);
        }
        self.client = Some(client);
        Ok(())
    }

    fn forget_with(&mut self, delete: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.generation += 1;
        self.signing_in = false;
        delete()?;
        self.memory = None;
        self.client = None;
        Ok(())
    }

    fn forget(&mut self) -> Result<(), String> {
        self.forget_with(|| vault::forget(VAULT_TARGET))
    }
}

fn saved_client_id(app: &AppHandle) -> Option<String> {
    app.try_state::<ShellState>()
        .and_then(|s| s.settings.lock().ok()?.spotify_client_id.clone())
}

fn status(app: &AppHandle) -> SpotifyStatusDto {
    let state = app.state::<SpotifyState>();
    let account = lock(&state.account);
    let client_id = saved_client_id(app);
    SpotifyStatusDto {
        connected: client_id.is_some()
            && (account.client.is_some() || account.saved_refresh().is_some()),
        client_id,
        signing_in: account.signing_in,
        kept: cfg!(windows) && account.memory.is_none(),
    }
}

/// Whether the listener's own Spotify app is set and signed in.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands commands their handle by value
pub fn spotify_status(app: AppHandle) -> SpotifyStatusDto {
    status(&app)
}

/// Saves the client id and signs in: Spotify's page opens in the browser, and this returns once the browser came back
/// (or after five minutes). A new client id forgets the sign-in of the old one.
#[tauri::command]
pub async fn spotify_connect(
    app: AppHandle,
    client_id: String,
) -> Result<SpotifyStatusDto, String> {
    let id = pyxee_shell::settings::spotify_client_id(&client_id).ok_or(
        "A client id is the 32 letters and digits that Spotify's developer dashboard shows for your app.",
    )?;
    let state = app.state::<SpotifyState>();
    let generation = {
        let mut account = lock(&state.account);
        if account.signing_in {
            return Err(
                "Pyxee is already waiting for you to sign in to Spotify in the browser.".into(),
            );
        }
        if saved_client_id(&app).as_deref() != Some(id.as_str()) {
            account.forget()?;
            let shell = app.state::<ShellState>();
            lock(&shell.settings).spotify_client_id = Some(id.clone());
            shell.save_settings();
        }
        account.generation += 1;
        account.signing_in = true;
        account.generation
    };
    let signed = tauri::async_runtime::spawn_blocking(move || {
        Client::sign_in(
            Endpoints::default(),
            &id,
            crate::opener::open_url,
            SIGN_IN_WINDOW,
        )
    })
    .await
    .map_err(|e| e.to_string());
    {
        let mut account = lock(&state.account);
        account.check(generation)?;
        account.signing_in = false;
        account.commit(generation, signed??)?;
        account.generation += 1;
    }
    log::info!("spotify: signed in");
    Ok(status(&app))
}

/// Forgets the sign-in (the client id stays, so connecting again is one click).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands commands their handle by value
pub fn spotify_disconnect(app: AppHandle) -> Result<SpotifyStatusDto, String> {
    lock(&app.state::<SpotifyState>().account).forget()?;
    log::info!("spotify: signed out");
    Ok(status(&app))
}

/// Runs `f` with the sign-in, on a worker thread: the one in memory, else the one kept from before. A sign-in Spotify
/// no longer takes is forgotten; a refresh token Spotify replaced is saved.
async fn with_client<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&mut Client) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, String> {
    let generation = lock(&app.state::<SpotifyState>().account).generation;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<SpotifyState>();
        let _request = lock(&state.requests);
        let (client, credentials) = {
            let mut account = lock(&state.account);
            account.check(generation)?;
            if account.signing_in {
                return Err("Finish signing in to Spotify first.".into());
            }
            let client = account.client.take();
            let credentials = if client.is_none() {
                saved_client_id(&handle).zip(account.saved_refresh())
            } else {
                None
            };
            (client, credentials)
        };
        let resumed = if let Some(client) = client {
            Ok(client)
        } else {
            let (id, refresh) =
                credentials.ok_or("Connect Spotify first, in Settings > Connections.")?;
            Client::resume(Endpoints::default(), &id, &refresh)
        };
        let mut client = match resumed {
            Ok(c) => c,
            Err(e) => {
                let mut account = lock(&state.account);
                account.check(generation)?;
                if e == ApiError::SignedOut {
                    account.forget()?;
                }
                return Err(e.to_string());
            }
        };
        lock(&state.account).check(generation)?;
        let result = f(&mut client);
        let mut account = lock(&state.account);
        account.check(generation)?;
        if result.as_ref().err() == Some(&ApiError::SignedOut) {
            account.forget()?;
        } else {
            account.commit(generation, client)?;
        }
        result.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The listener's Liked Songs and playlists.
#[tauri::command]
pub async fn spotify_playlists(app: AppHandle) -> Result<Vec<SpotifyPlaylistDto>, String> {
    let lists = with_client(&app, Client::playlists).await?;
    Ok(lists.iter().map(playlist_dto).collect())
}

/// Makes a Pyxee playlist of a Spotify playlist (or of Liked Songs): its songs are read, then each is looked up on
/// `YouTube` Music like a song list (progress goes to the window as `import-progress`).
#[tauri::command]
pub async fn spotify_import(
    app: AppHandle,
    id: String,
    name: String,
) -> Result<ImportedPlaylistDto, String> {
    let list = with_client(&app, move |c| c.songs(&id)).await?;
    if list.songs.is_empty() {
        return Err("That playlist has no songs Pyxee can look up.".into());
    }
    log::info!("spotify: importing {} songs", list.songs.len());
    crate::playlist_file::import_song_list(&app, list, &name).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    #[test]
    fn the_challenge_is_the_rfc_7636_one() {
        // RFC 7636, appendix B.
        let p = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into());
        assert_eq!(p.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let fresh = Pkce::new().unwrap();
        assert_eq!(fresh.verifier.len(), 86);
        assert!(
            fresh
                .verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_ne!(fresh.verifier, Pkce::new().unwrap().verifier);
    }

    #[test]
    fn the_sign_in_page_is_asked_with_the_challenge_and_never_the_verifier() {
        let pkce = Pkce::new().unwrap();
        let url = authorize_url(
            &Endpoints::default(),
            "0123456789abcdef0123456789abcdef",
            "http://127.0.0.1:5173/callback",
            "st",
            &pkce.challenge,
        )
        .unwrap();
        let u = Url::parse(&url).unwrap();
        assert_eq!(u.host_str(), Some("accounts.spotify.com"));
        let get = |k: &str| {
            u.query_pairs()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.into_owned())
        };
        assert_eq!(
            get("redirect_uri").as_deref(),
            Some("http://127.0.0.1:5173/callback")
        );
        assert_eq!(get("code_challenge_method").as_deref(), Some("S256"));
        assert_eq!(get("code_challenge"), Some(pkce.challenge));
        assert_eq!(get("scope").as_deref(), Some(SCOPES));
        assert_eq!(get("response_type").as_deref(), Some("code"));
        assert!(!url.contains(&pkce.verifier));
    }

    #[test]
    fn only_an_answer_to_this_sign_in_is_taken() {
        assert_eq!(
            parse_callback("/callback?code=abc&state=s1", "s1"),
            Ok("abc".into())
        );
        assert_eq!(
            parse_callback("/callback?code=abc&state=s2", "s1"),
            Err(CallbackError::NotOurs)
        );
        assert_eq!(
            parse_callback("/favicon.ico", "s1"),
            Err(CallbackError::NotOurs)
        );
        assert_eq!(
            parse_callback("/callback?state=s1", "s1"),
            Err(CallbackError::NotOurs)
        );
        assert_eq!(
            parse_callback("/callback?error=access_denied&state=s1", "s1"),
            Err(CallbackError::Refused("access_denied".into()))
        );
        assert_eq!(
            parse_callback("/callback?error=%3Cscript%3E&state=s1", "s1"),
            Err(CallbackError::Refused("script".into()))
        );
        assert!(
            CallbackError::Refused("access_denied".into())
                .to_string()
                .contains("not allowed")
        );
    }

    fn get(url: &str) -> (u16, String) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut s = TcpStream::connect(host).unwrap();
        write!(s, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status = out[9..12].parse().unwrap();
        (status, out)
    }

    #[test]
    fn the_browser_coming_back_ends_the_wait_with_the_code_and_strays_are_turned_away() {
        let cb = Callback::bind().unwrap();
        let base = cb.redirect_uri.clone();
        assert!(base.starts_with("http://127.0.0.1:") && base.ends_with("/callback"));
        let waiting =
            std::thread::spawn(move || cb.wait("st", Instant::now() + Duration::from_secs(10)));
        let root = base.trim_end_matches("/callback");
        assert_eq!(get(&format!("{root}/favicon.ico")).0, 404);
        assert_eq!(get(&format!("{base}?code=x&state=other")).0, 404);
        let (status, page) = get(&format!("{base}?code=the-code&state=st"));
        assert_eq!(status, 200);
        assert!(page.contains("close this tab"));
        assert_eq!(waiting.join().unwrap(), Ok("the-code".into()));

        let cb = Callback::bind().unwrap();
        let base = cb.redirect_uri.clone();
        let waiting =
            std::thread::spawn(move || cb.wait("st", Instant::now() + Duration::from_secs(10)));
        get(&format!("{base}?error=access_denied&state=st"));
        assert_eq!(
            waiting.join().unwrap(),
            Err(CallbackError::Refused("access_denied".into()))
        );

        let cb = Callback::bind().unwrap();
        assert_eq!(
            cb.wait("st", Instant::now() + Duration::from_millis(100)),
            Err(CallbackError::TimedOut)
        );
    }

    #[test]
    fn a_refresh_without_a_new_refresh_token_keeps_the_old_one() {
        let t = parse_tokens(
            r#"{"access_token":"a2","token_type":"Bearer","expires_in":3600}"#,
            Some("r1"),
        )
        .unwrap();
        assert_eq!(
            (t.access.as_str(), t.refresh.as_deref()),
            ("a2", Some("r1"))
        );
        let t = parse_tokens(
            r#"{"access_token":"a2","token_type":"Bearer","refresh_token":"r2"}"#,
            Some("r1"),
        )
        .unwrap();
        assert_eq!(t.refresh.as_deref(), Some("r2"));
        assert!(parse_tokens(r#"{"token_type":"Bearer"}"#, None).is_err());
        assert!(parse_tokens(r#"{"access_token":"a","token_type":"MAC"}"#, None).is_err());
        let e = parse_tokens("<html>", None).err().unwrap();
        assert!(
            !e.contains("html"),
            "nothing of the answer is repeated: {e}"
        );
    }

    /// A local server that answers each request in turn with `(status, extra headers, body)`, the answers made once its
    /// address is known; each request is reported.
    fn serve(
        make: impl FnOnce(&str) -> Vec<(u16, &'static str, String)>,
    ) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let answers = make(&root);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for (status, headers, body) in answers {
                let Ok((mut conn, _)) = listener.accept() else {
                    return;
                };
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = conn.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got);
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if got.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
                let _ = write!(
                    conn,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (root, rx)
    }

    #[test]
    fn disconnect_invalidates_pending_clients_even_when_deletion_must_be_retried() {
        for signing_in in [false, true] {
            let mut a = Account {
                signing_in,
                memory: Some("old".into()),
                ..Account::default()
            };
            let old = a.generation;
            assert!(a.forget_with(|| Err("locked".into())).is_err());
            assert_eq!(a.memory.as_deref(), Some("old"));
            assert!(!a.signing_in);
            assert!(a.commit(old, client("unused", 1)).is_err());
            let retry = a.generation;
            a.forget_with(|| Ok(())).unwrap();
            assert!(a.commit(retry, client("unused", 1)).is_err());
            assert!(a.client.is_none() && a.memory.is_none());
        }
    }

    fn client(root: &str, access_for: u64) -> Client {
        Client {
            agent: agent(),
            endpoints: Endpoints {
                authorize: format!("{root}/authorize"),
                token: format!("{root}/api/token"),
                api: format!("{root}/v1"),
            },
            app_id: "cid".into(),
            tokens: Tokens {
                access: "a1".into(),
                refresh: Some("r1".into()),
                expires_at: Instant::now() + Duration::from_secs(access_for),
            },
            refresh_changed: false,
        }
    }

    const TOKEN: &str =
        r#"{"access_token":"a2","token_type":"Bearer","expires_in":3600,"refresh_token":"r2"}"#;
    const ID: &str = "37i9dQZF1DXcBWIGoYBM5M";

    fn bearer(request: &str) -> Option<&str> {
        request.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("authorization")
                .then(|| v.trim().strip_prefix("Bearer "))
                .flatten()
        })
    }

    #[test]
    fn a_playlists_songs_are_read_page_by_page_with_the_token_and_episodes_left_out() {
        let (root, requests) = serve(|root| {
            vec![
                (
                    200,
                    "",
                    format!(
                        r#"{{"items":[
                          {{"item":{{"type":"track","name":"Neon Harbor","duration_ms":201000,"artists":[{{"name":"Lowtide"}},{{"name":"B"}}]}}}},
                          {{"item":{{"type":"episode","name":"A talk"}}}},
                          {{"item":null,"track":{{"type":"track","name":"Dusk","artists":[{{"name":"Night Shift"}}]}}}}
                        ],"next":"{root}/v1/playlists/{ID}/items?offset=3"}}"#
                    ),
                ),
                (
                    200,
                    "",
                    r#"{"items":[{"item":{"type":"track","name":"Paper Planes","artists":[{"name":"M.I.A."}],"is_local":true}}],"next":null}"#.into(),
                ),
            ]
        });
        let mut c = client(&root, 3600);
        let list = c.songs(ID).unwrap();
        let titles: Vec<_> = list.songs.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Neon Harbor", "Dusk", "Paper Planes"]);
        assert_eq!(list.songs[0].artist, "Lowtide");
        assert_eq!(list.songs[0].duration_ms, Some(201_000));
        assert_eq!(list.cut, 0);
        let first = requests.recv().unwrap();
        assert!(
            first.starts_with(&format!(
                "GET /v1/playlists/{ID}/items?limit=50&additional_types=track "
            )),
            "{first}"
        );
        assert_eq!(bearer(&first), Some("a1"));
        assert!(requests.recv().unwrap().contains("offset=3"));
        assert!(c.songs("not an id").is_err());
        assert!(c.songs("../me").is_err());
    }

    #[test]
    fn a_next_link_to_another_host_is_not_followed_with_the_token() {
        let (root, requests) = serve(|_| {
            vec![(
                200,
                "",
                r#"{"items":[{"track":{"name":"A","artists":[{"name":"B"}]}}],"next":"https://elsewhere.example/v1/me/tracks?offset=1"}"#.into(),
            )]
        });
        let mut c = client(&root, 3600);
        assert!(matches!(c.songs(LIKED), Err(ApiError::Other(_))));
        assert!(
            requests
                .recv()
                .unwrap()
                .starts_with("GET /v1/me/tracks?limit=50 ")
        );
    }

    #[test]
    fn an_ended_token_is_renewed_first_and_a_refused_one_once() {
        // Ended: renewed before the request.
        let (root, requests) = serve(|_| {
            vec![
                (200, "", TOKEN.into()),
                (200, "", r#"{"items":[],"next":null}"#.into()),
            ]
        });
        let mut c = client(&root, 0);
        assert_eq!(c.songs(LIKED).unwrap().songs.len(), 0);
        let renew = requests.recv().unwrap();
        assert!(renew.starts_with("POST /api/token "), "{renew}");
        assert!(
            renew.contains("grant_type=refresh_token")
                && renew.contains("refresh_token=r1")
                && renew.contains("client_id=cid")
        );
        assert_eq!(bearer(&requests.recv().unwrap()), Some("a2"));
        assert_eq!(
            c.take_new_refresh().as_deref(),
            Some("r2"),
            "a new refresh token is saved"
        );
        assert_eq!(c.take_new_refresh(), None);

        // Refused (revoked early): renewed once and asked again; refused again, signed out.
        let (root, _) = serve(|_| {
            vec![
                (401, "", "{}".into()),
                (200, "", TOKEN.into()),
                (200, "", r#"{"items":[],"next":null}"#.into()),
            ]
        });
        assert!(client(&root, 3600).songs(LIKED).is_ok());
        let (root, _) = serve(|_| {
            vec![
                (401, "", "{}".into()),
                (200, "", TOKEN.into()),
                (401, "", "{}".into()),
            ]
        });
        assert_eq!(
            client(&root, 3600).songs(LIKED).err(),
            Some(ApiError::SignedOut)
        );
        // A refresh token Spotify no longer takes.
        let (root, _) = serve(|_| vec![(400, "", r#"{"error":"invalid_grant"}"#.into())]);
        assert_eq!(
            client(&root, 0).songs(LIKED).err(),
            Some(ApiError::SignedOut)
        );
    }

    #[test]
    fn a_short_slow_down_is_waited_out_and_a_long_one_is_reported() {
        let (root, _) = serve(|_| {
            vec![
                (429, "Retry-After: 0\r\n", "{}".into()),
                (200, "", r#"{"items":[],"next":null}"#.into()),
            ]
        });
        assert!(client(&root, 3600).songs(LIKED).is_ok());
        let (root, requests) = serve(|_| vec![(429, "Retry-After: 3600\r\n", "{}".into())]);
        assert_eq!(
            client(&root, 3600).songs(LIKED).err(),
            Some(ApiError::RateLimited)
        );
        assert!(requests.recv().is_ok());
        let (root, _) = serve(|_| vec![(403, "", "{}".into())]);
        assert_eq!(
            client(&root, 3600).songs(ID).err(),
            Some(ApiError::Forbidden)
        );
        assert_eq!(
            client("http://127.0.0.1:9", 3600).songs(LIKED).err(),
            Some(ApiError::Offline)
        );
    }

    #[test]
    fn the_playlists_list_liked_songs_first_and_say_which_ones_share_their_songs() {
        let (root, _) = serve(|_| {
            vec![
                (200, "", r#"{"total":321,"items":[]}"#.into()),
                (
                    200,
                    "",
                    format!(
                        r#"{{"items":[
                          {{"id":"{ID}","name":"Mine","owner":{{"display_name":"me"}},"items":{{"total":12}},"images":[{{"url":"https://i.scdn.co/image/x"}}]}},
                          {{"id":"0JQ5DAqbMKFDXXwE9BDJAr","name":"Followed","owner":{{"display_name":"Spotify"}},"images":[{{"url":"http://insecure/x"}}]}},
                          {{"id":"bad id","name":"Broken"}}
                        ],"next":null}}"#
                    ),
                ),
            ]
        });
        let lists = client(&root, 3600).playlists().unwrap();
        assert_eq!(lists.len(), 3);
        assert_eq!((lists[0].id.as_str(), lists[0].total), (LIKED, Some(321)));
        assert_eq!(lists[1].total, Some(12));
        assert_eq!(lists[1].image.as_deref(), Some("https://i.scdn.co/image/x"));
        assert_eq!(lists[2].name, "Followed");
        assert_eq!(lists[2].total, None, "its songs are not shared");
        assert_eq!(lists[2].image, None);
    }

    #[test]
    fn the_vault_entry_is_the_one_the_uninstaller_removes() {
        let hooks = include_str!("../installer/hooks.nsh");
        let call = format!("advapi32::CredDeleteW(w \"{VAULT_TARGET}\", i 1, i 0)");
        assert!(
            hooks.contains(&call),
            "hooks.nsh must delete {VAULT_TARGET:?}"
        );
    }
}
