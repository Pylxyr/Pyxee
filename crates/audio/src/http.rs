//! Seekable HTTP source using range requests, so the decoder can probe and seek streamed audio.
//!
//! A background thread downloads the song ahead of the decoder in `CHUNK`-sized range requests, and the decoder only
//! ever reads from memory. Once the song is downloaded it plays to the end with no network at all, and a short outage
//! costs nothing while enough is buffered. If the buffer runs dry the reader waits (up to `STALL_LIMIT`) while the
//! download keeps retrying, so a connection that comes back resumes the song where it stopped.
//!
//! Songs up to `FULL_LIMIT` are kept whole. A huge file (a long mix) is only buffered in a window around the playhead.
//!
//! `BufferProbe` tells the player how much is downloaded ahead of the decoder (so it never reads into a part that is
//! not there, see `crate::gapless`), and holds back the download of a song that is not playing yet, so the next song of
//! the queue does not take bandwidth from the one being heard.

use crate::AudioError;
use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use ureq::http::StatusCode;
use ureq::http::header::{CONTENT_RANGE, HeaderName, RANGE};

const FIRST: u64 = 256 * 1024;
const CHUNK: u64 = 2 * 1024 * 1024;

fn chunk_start(index: u64) -> u64 {
    if index == 0 {
        0
    } else {
        FIRST.saturating_add((index - 1).saturating_mul(CHUNK))
    }
}

fn chunk_index(position: u64) -> u64 {
    if position < FIRST {
        0
    } else {
        1 + (position - FIRST) / CHUNK
    }
}

fn chunk_count(length: u64) -> u64 {
    if length == 0 {
        0
    } else {
        chunk_index(length - 1) + 1
    }
}

/// Files up to this size are downloaded completely; bigger ones only around the playhead.
const FULL_LIMIT: u64 = 64 * 1024 * 1024;
/// For files above `FULL_LIMIT`: chunks kept ahead of and behind the playhead.
const WINDOW_AHEAD: u64 = 16;
const WINDOW_BEHIND: u64 = 1;
/// How long a read waits for data that is not buffered and cannot be downloaded before the song fails.
const STALL_LIMIT: Duration = Duration::from_secs(45);
/// The longest pause between retries of a failed download.
const RETRY_PAUSE_MAX: Duration = Duration::from_secs(3);
/// A read waiting for data looks at its cancel flag at least this often.
const CANCEL_CHECK: Duration = Duration::from_millis(100);
/// While a song is held back (see `BufferProbe::set_held`), only this much past the decoder is downloaded: enough for it
/// to start at once (the first range is about 13 s of a 160 kbps stream).
const HELD_AHEAD: u64 = FIRST;

/// Called once, on the download thread, when every byte of a song has been downloaded: with its chunks in order,
/// which put together are the file. Only songs small enough to be downloaded completely (`FULL_LIMIT`) get here.
pub type CompletionHook = Arc<dyn Fn(&[Arc<Vec<u8>>]) + Send + Sync>;

#[derive(Default)]
struct State {
    chunks: BTreeMap<u64, Arc<Vec<u8>>>,
    /// The chunk the decoder is reading; downloading starts here and runs forward.
    cursor: u64,
    /// A 4xx answer (expired URL, rate limit): nothing more can be downloaded from this URL.
    fatal: Option<u16>,
    last_error: Option<String>,
    closed: bool,
    /// Another song is being heard: download only `HELD_AHEAD` past the decoder (see `BufferProbe::set_held`).
    held: bool,
}

/// Permission for a speculative transfer, rechecked at every request until playback needs the stream.
pub type TransferGuard = Arc<dyn Fn() -> bool + Send + Sync>;

/// Asked on the download thread when the server refuses the stream address part way through a song: a fresh address
/// (and the headers to send with it) for the same file, or `None` when there is none. The download goes on from the
/// same byte with it, so the decoder, still playing what arrived before, never notices.
pub type AddressRenewal = Arc<dyn Fn() -> Option<(String, Vec<(String, String)>)> + Send + Sync>;

/// How many fresh addresses one song may ask for: a song refused again and again is not going to play.
const MAX_RENEWALS: u32 = 2;

struct Shared {
    permission: Option<TransferGuard>,
    playing: AtomicBool,
    state: Mutex<State>,
    wake: Condvar,
    /// Where the decoder reads next (bytes). Kept outside the lock: it moves with every read.
    read_pos: AtomicU64,
    renew: Mutex<Option<AddressRenewal>>,
}

impl Shared {
    fn allowed(&self) -> bool {
        self.playing.load(Ordering::Acquire) || self.permission.as_ref().is_none_or(|allow| allow())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct HttpRangeSource {
    shared: Arc<Shared>,
    len: u64,
    pos: u64,
    /// The chunk last read from, so most reads need no lock.
    current: Option<(u64, Arc<Vec<u8>>)>,
    /// Set by whoever needs a read that is waiting for data to give up (see `chunk_for`).
    cancel: Arc<AtomicBool>,
}

fn net(e: impl std::fmt::Display) -> AudioError {
    AudioError::Network(e.to_string())
}

/// HTTP status carried inside `io::Error` so the decoder layer can tell "URL expired" from other failures.
#[derive(Debug)]
pub(crate) struct HttpStatus(pub u16);

impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}", self.0)
    }
}

impl std::error::Error for HttpStatus {}

/// Whether a range after the first was refused with HTTP 429.
#[must_use]
pub fn rate_limited(error: &io::Error) -> bool {
    error
        .get_ref()
        .and_then(|e| e.downcast_ref::<HttpStatus>())
        .is_some_and(|s| s.0 == 429)
}

/// Carried inside the `Interrupted` error of a read that was cancelled, so the decoder layer can tell it
/// from an ordinary interruption (which it retries).
#[derive(Debug)]
pub(crate) struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the read was cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// A status that means this stream address is no good any more (expired, refused, or gone), so the song must be
/// resolved again. 404 counts: a signed stream URL that was valid a moment ago and now answers "not found" is gone.
pub(crate) fn is_expired(code: u16) -> bool {
    matches!(code, 401 | 403 | 404 | 410)
}

/// One agent for every stream: its connection pool keeps the TLS connection to the stream host alive across songs and
/// seeks, instead of a new handshake each time a song is (re)opened. It is `https` only: a plain `http` address (or a
/// redirect to one) is refused. Only the `allow-insecure-http` feature, which is for tests, lifts that.
fn agent() -> ureq::Agent {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        pyxee_net::agent_config()
            .https_only(!cfg!(feature = "allow-insecure-http"))
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(20)))
            .build()
            .into()
    });
    AGENT.clone()
}

/// The player client `YouTube` recorded in a stream URL (`c=ANDROID_VR`, `c=WEB`, ...), for the log only.
fn stream_client(url: &str) -> Option<&str> {
    let query = url.split_once('?')?.1;
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix("c="))
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 32
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// The host of a stream URL (no path and no query, so nothing signed reaches the log).
fn url_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    rest.split(['/', '?']).next().filter(|h| !h.is_empty())
}

/// Applies the headers a stream URL needs (User-Agent etc.). Range is set by the caller and never overridden.
fn with_headers(
    mut req: ureq::RequestBuilder<ureq::typestate::WithoutBody>,
    headers: &[(String, String)],
) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("range") || k.eq_ignore_ascii_case("host") {
            continue;
        }
        req = req.header(k.as_str(), v.as_str());
    }
    req
}
enum FetchError {
    /// A 4xx answer. Retrying cannot help.
    Fatal(u16),
    /// A timeout, dropped connection, 5xx or short answer. The network may come back.
    Transient(String),
}

struct Fetcher {
    agent: ureq::Agent,
    url: String,
    headers: Vec<(String, String)>,
    len: u64,
}

impl Fetcher {
    fn fetch(&self, idx: u64, shared: &Shared) -> Result<Vec<u8>, FetchError> {
        let from = chunk_start(idx);
        let to = chunk_start(idx + 1).min(self.len) - 1;
        let want = to - from + 1;
        // Asked once more on a fresh connection when the pooled one turns out to be closed.
        let resp = pyxee_net::retry_stale(|| {
            if !shared.allowed() {
                return Err(ureq::Error::Io(io::Error::other("download paused")));
            }
            pyxee_net::media_get(
                &self.url,
                with_headers(self.agent.get(&self.url), &self.headers)
                    .header(RANGE, format!("bytes={from}-{to}")),
                false,
            )
        });
        match resp {
            // A fresh address for another file (another format, another length) must not fill in this one.
            Ok(resp) if total_of(&resp).is_some_and(|t| t != self.len) => {
                Err(FetchError::Fatal(416))
            }
            Ok(resp) if !answers_range(&resp, from) => Err(FetchError::Transient(
                "server ignored the range request".into(),
            )),
            Ok(resp) => {
                let mut data = Vec::with_capacity(want as usize);
                match read_body(resp, want, &mut data, || shared.allowed()) {
                    Ok(()) if data.len() as u64 == want => Ok(data),
                    Ok(()) => Err(FetchError::Transient(format!(
                        "short answer: {} of {want} bytes",
                        data.len()
                    ))),
                    Err(e) => Err(FetchError::Transient(e.to_string())),
                }
            }
            // 408 (the server gave up waiting) is about this moment, not about the address. Any other 4xx ends the
            // download, 429 included; `decode.rs` reports that one as `RateLimited` so the player can try again later.
            Err(ureq::Error::StatusCode(c)) if (400..500).contains(&c) && c != 408 => {
                Err(FetchError::Fatal(c))
            }
            Err(ureq::Error::StatusCode(c)) => Err(FetchError::Transient(format!("HTTP {c}"))),
            Err(e) => Err(FetchError::Transient(e.to_string())),
        }
    }
}

/// Reads up to `want` bytes of the answer into `into`. The body is read until it says it has ended (one read past the
/// last byte): only then does ureq put the connection back in its pool, and a body dropped before that closes it, so
/// the next chunk would need a new TCP and TLS handshake.
fn read_body(
    resp: ureq::http::Response<ureq::Body>,
    want: u64,
    into: &mut Vec<u8>,
    allowed: impl Fn() -> bool,
) -> io::Result<()> {
    let mut reader = resp.into_body().into_reader().take(want + 1);
    let mut buffer = [0; 8192];
    loop {
        if !allowed() {
            return Err(io::Error::other("download paused"));
        }
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        into.extend_from_slice(&buffer[..n]);
    }
    into.truncate(usize::try_from(want).unwrap_or(usize::MAX));
    Ok(())
}

/// A response header as text (`None` when absent or not text).
fn header(resp: &ureq::http::Response<ureq::Body>, name: HeaderName) -> Option<&str> {
    resp.headers().get(name)?.to_str().ok()
}

/// The whole file's length as a range answer states it (`bytes 0-0/4859020`).
fn total_of(resp: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    header(resp, CONTENT_RANGE)?
        .rsplit('/')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// A real answer to a range request: status 206 and a `Content-Range` that starts where the request did. A server that
/// answers 200 with the whole file (or a different part) must not have its bytes taken for the requested chunk.
fn answers_range(resp: &ureq::http::Response<ureq::Body>, from: u64) -> bool {
    resp.status() == StatusCode::PARTIAL_CONTENT
        && header(resp, CONTENT_RANGE)
            .and_then(|v| v.trim().strip_prefix("bytes "))
            .and_then(|v| v.split('-').next())
            .and_then(|v| v.trim().parse::<u64>().ok())
            == Some(from)
}

/// The next chunk to download: the first missing one from the playhead forward (then any earlier gap, so the whole
/// song ends up in memory). For huge files only a window around the playhead, dropping chunks outside it. While the
/// song is held back, nothing past `HELD_AHEAD` beyond the decoder (`read_pos`).
fn next_wanted(st: &mut State, total: u64, big: bool, read_pos: u64) -> Option<u64> {
    let cur = st.cursor.min(total.saturating_sub(1));
    if st.held {
        let end = chunk_count(read_pos.max(HELD_AHEAD)).min(total);
        return (cur..end.max(cur + 1)).find(|i| !st.chunks.contains_key(i));
    }
    if big {
        let lo = cur.saturating_sub(WINDOW_BEHIND);
        let hi = (cur + WINDOW_AHEAD).min(total);
        st.chunks.retain(|i, _| *i >= lo && *i < hi);
        return (cur..hi).find(|i| !st.chunks.contains_key(i));
    }
    (cur..total)
        .chain(0..cur)
        .find(|i| !st.chunks.contains_key(i))
}

// The download thread owns what it runs on.
#[allow(clippy::needless_pass_by_value)]
fn download_loop(shared: Arc<Shared>, mut f: Fetcher, mut hook: Option<CompletionHook>) {
    let total = chunk_count(f.len);
    let big = f.len > FULL_LIMIT;
    let mut failures: u32 = 0;
    let mut renewals: u32 = 0;
    loop {
        let idx = {
            let mut st = shared.lock();
            loop {
                if st.closed {
                    return;
                }
                if !shared.allowed() {
                    st = shared
                        .wake
                        .wait_timeout(st, CANCEL_CHECK)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                    continue;
                }
                let read_pos = shared.read_pos.load(Ordering::Relaxed);
                match next_wanted(&mut st, total, big, read_pos) {
                    Some(i) => break i,
                    None => {
                        st = shared.wake.wait(st).unwrap_or_else(PoisonError::into_inner);
                    }
                }
            }
        };
        match f.fetch(idx, &shared) {
            Ok(data) => {
                failures = 0;
                let mut st = shared.lock();
                st.last_error = None;
                st.chunks.insert(idx, Arc::new(data));
                shared.wake.notify_all();
                // The last chunk makes the song whole. The hook runs without the lock: it writes a file.
                if !big
                    && st.chunks.len() as u64 == total
                    && let Some(done) = hook.take()
                {
                    let all: Vec<Arc<Vec<u8>>> = st.chunks.values().cloned().collect();
                    drop(st);
                    done(&all);
                }
            }
            Err(FetchError::Fatal(code)) => {
                if is_expired(code) && renewals < MAX_RENEWALS && shared.allowed() {
                    let renew = shared
                        .renew
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    if let Some((url, headers)) = renew.and_then(|r| r()) {
                        renewals += 1;
                        log::info!(
                            "the server refused the stream address at chunk {idx} (HTTP {code}); downloading on from a fresh one"
                        );
                        f.url = url;
                        f.headers = headers;
                        continue;
                    }
                }
                shared.lock().fatal = Some(code);
                shared.wake.notify_all();
                return;
            }
            Err(FetchError::Transient(_)) if !shared.allowed() => {}
            Err(FetchError::Transient(msg)) => {
                failures += 1;
                shared.lock().last_error = Some(msg);
                // Back off in short slices, so a closed source ends this thread promptly.
                let pause = Duration::from_millis(300 * u64::from(failures)).min(RETRY_PAUSE_MAX);
                let until = Instant::now() + pause;
                while Instant::now() < until {
                    if shared.lock().closed {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

impl HttpRangeSource {
    pub fn open(url: &str) -> Result<Self, AudioError> {
        Self::open_with(url, &[])
    }

    /// Opens `url` sending `headers` on every request, and starts downloading it in the background.
    pub fn open_with(url: &str, headers: &[(String, String)]) -> Result<Self, AudioError> {
        Self::open_with_cancel(url, headers, Arc::new(AtomicBool::new(false)))
    }

    /// Like `open_with`, and a read that is waiting for data stops with `io::ErrorKind::Interrupted` while
    /// `cancel` is set (the pipeline sets it when it must flush, so a stalled stream cannot hold it up).
    pub fn open_with_cancel(
        url: &str,
        headers: &[(String, String)],
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, AudioError> {
        Self::open_with_hook(url, headers, cancel, None)
    }

    /// Like `open_with_cancel`, and `hook` is called when the whole song has been downloaded (see `CompletionHook`).
    pub fn open_with_hook(
        url: &str,
        headers: &[(String, String)],
        cancel: Arc<AtomicBool>,
        hook: Option<CompletionHook>,
    ) -> Result<Self, AudioError> {
        Self::open_held(url, headers, cancel, hook, false)
    }

    /// Like `open_with_hook`; `held` starts the download held back (see `BufferProbe::set_held`), for a song that is
    /// opened ahead of time to follow the one that plays.
    pub fn open_held(
        url: &str,
        headers: &[(String, String)],
        cancel: Arc<AtomicBool>,
        hook: Option<CompletionHook>,
        held: bool,
    ) -> Result<Self, AudioError> {
        Self::open_guarded(url, headers, cancel, hook, held, None)
    }

    /// A speculative stream may lose permission even while its URL or first chunk is pending.
    pub fn open_guarded(
        url: &str,
        headers: &[(String, String)],
        cancel: Arc<AtomicBool>,
        hook: Option<CompletionHook>,
        held: bool,
        permission: Option<TransferGuard>,
    ) -> Result<Self, AudioError> {
        let agent = agent();
        // The first request is a GET that may be sent twice: a connection kept from an earlier song that the server has
        // since closed fails here, and one more try (on a fresh connection) is what the listener would do by hand.
        let first = || {
            if permission.as_ref().is_some_and(|allow| !allow()) {
                return Err(ureq::Error::Io(io::Error::other("prefetch cancelled")));
            }
            pyxee_net::media_get(
                url,
                with_headers(agent.get(url), headers).header(RANGE, "bytes=0-0"),
                true,
            )
        };
        let resp = match pyxee_net::retry_stale(first) {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(c)) if is_expired(c) => {
                log::warn!(
                    "stream request refused (HTTP {c}): host={} client={}; a fresh URL refused on its first request \
                     usually means yt-dlp picked a player client YouTube now rejects (update yt-dlp)",
                    url_host(url).unwrap_or("?"),
                    stream_client(url).unwrap_or("unknown"),
                );
                return Err(AudioError::UrlExpired(c));
            }
            Err(ureq::Error::StatusCode(429)) => return Err(AudioError::RateLimited),
            Err(ureq::Error::StatusCode(c)) => return Err(net(format!("HTTP {c}"))),
            Err(e) => return Err(net(e)),
        };
        let total = header(&resp, CONTENT_RANGE)
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .ok_or_else(|| {
                AudioError::Unsupported("the server does not support range requests".into())
            })?;
        // The one byte asked for is read as well, so the first chunk goes over the same connection.
        let _ = read_body(resp, 1, &mut Vec::with_capacity(1), || true);
        let shared = Arc::new(Shared {
            permission,
            playing: AtomicBool::new(false),
            state: Mutex::new(State {
                held,
                ..State::default()
            }),
            wake: Condvar::new(),
            read_pos: AtomicU64::new(0),
            renew: Mutex::new(None),
        });
        let fetcher = Fetcher {
            agent,
            url: url.to_string(),
            headers: headers.to_vec(),
            len: total,
        };
        let for_thread = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("pyxee-prefetch".into())
            .spawn(move || download_loop(for_thread, fetcher, hook))
            .map_err(net)?;
        Ok(Self {
            shared,
            len: total,
            pos: 0,
            current: None,
            cancel,
        })
    }

    /// Lets the download ask for a fresh address when the server refuses this one part way through (see
    /// [`AddressRenewal`]). Without it a refusal ends the download, as before.
    #[must_use]
    pub fn with_renewal(self, renew: AddressRenewal) -> Self {
        *self
            .shared
            .renew
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(renew);
        self
    }

    /// Asks how much is downloaded ahead of the decoder, from any thread, for as long as this source is open.
    #[must_use]
    pub fn probe(&self) -> BufferProbe {
        BufferProbe {
            shared: Arc::clone(&self.shared),
            len: self.len,
        }
    }

    /// Bytes downloaded and held in memory so far.
    #[must_use]
    pub fn buffered_bytes(&self) -> u64 {
        self.shared
            .lock()
            .chunks
            .values()
            .map(|c| c.len() as u64)
            .sum()
    }

    /// The chunk `idx`, waiting for the download if it is not here yet.
    fn chunk_for(&mut self, idx: u64) -> io::Result<Arc<Vec<u8>>> {
        if let Some((i, data)) = &self.current
            && *i == idx
        {
            return Ok(Arc::clone(data));
        }
        let mut st = self.shared.lock();
        if st.cursor != idx {
            st.cursor = idx;
            self.shared.wake.notify_all();
        }
        let started = Instant::now();
        loop {
            if let Some(data) = st.chunks.get(&idx) {
                let data = Arc::clone(data);
                drop(st);
                self.current = Some((idx, Arc::clone(&data)));
                return Ok(data);
            }
            if let Some(code) = st.fatal {
                return Err(io::Error::other(HttpStatus(code)));
            }
            if self.cancel.load(Ordering::SeqCst) || !self.shared.allowed() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, Cancelled));
            }
            if started.elapsed() >= STALL_LIMIT {
                let why = st
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "no data arrived".into());
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the stream stalled for {}s: {why}", STALL_LIMIT.as_secs()),
                ));
            }
            let (guard, _) = self
                .shared
                .wake
                .wait_timeout(st, CANCEL_CHECK)
                .unwrap_or_else(PoisonError::into_inner);
            st = guard;
        }
    }
}

impl Drop for HttpRangeSource {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

impl Read for HttpRangeSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let idx = chunk_index(self.pos);
        let data = self.chunk_for(idx)?;
        let off = (self.pos - chunk_start(idx)) as usize;
        let n = out.len().min(data.len() - off);
        out[..n].copy_from_slice(&data[off..off + n]);
        self.pos += n as u64;
        self.shared.read_pos.store(self.pos, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for HttpRangeSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let new = match from {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        self.pos = new;
        self.shared.read_pos.store(new, Ordering::Relaxed);
        Ok(new)
    }
}

impl crate::decode::ByteSource for HttpRangeSource {
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// How much of a stream is downloaded past the decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ahead {
    /// Bytes from where the decoder reads next up to the first part that is missing.
    pub bytes: u64,
    /// Everything from the decoder to the end of the file is here: it can play to its end with no network.
    pub to_end: bool,
    /// The server refused the rest (a 4xx): nothing more will come, and the next read past `bytes` reports why.
    pub failed: bool,
}

/// A handle on an open `HttpRangeSource` for the player: how much is downloaded ahead, and whether the download is
/// held back. It costs one short lock per question and keeps nothing alive but the download's memory.
#[derive(Clone)]
pub struct BufferProbe {
    shared: Arc<Shared>,
    len: u64,
}

impl BufferProbe {
    /// A queued stream becomes foreground work at the join or fade.
    pub(crate) fn play(&self) {
        if !self.shared.playing.swap(true, Ordering::AcqRel) {
            self.shared.wake.notify_all();
        }
    }

    /// The file's size in bytes.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.len
    }

    #[must_use]
    pub fn ahead(&self) -> Ahead {
        let pos = self.shared.read_pos.load(Ordering::Relaxed).min(self.len);
        let st = self.shared.lock();
        let last = chunk_count(self.len);
        let mut idx = chunk_index(pos);
        while idx < last && st.chunks.contains_key(&idx) {
            idx += 1;
        }
        Ahead {
            bytes: chunk_start(idx).min(self.len).saturating_sub(pos),
            to_end: idx >= last,
            failed: st.fatal.is_some(),
        }
    }

    /// Held back, the download only keeps `HELD_AHEAD` ahead of the decoder (enough to start at once); let go, it
    /// fetches the rest of the song. The player holds the song that is queued while the one heard is still coming in.
    pub fn set_held(&self, held: bool) {
        let mut st = self.shared.lock();
        if st.held != held {
            st.held = held;
            self.shared.wake.notify_all();
        }
    }

    #[must_use]
    pub fn is_held(&self) -> bool {
        self.shared.lock().held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_statuses_that_condemn_the_address_make_the_song_resolve_again() {
        for c in [401, 403, 404, 410] {
            assert!(is_expired(c), "{c}");
        }
        // Timeouts and rate limits are about the moment, not the address.
        for c in [408, 416, 429, 500, 503] {
            assert!(!is_expired(c), "{c}");
        }
    }

    #[test]
    fn range_boundaries_cover_every_byte_once() {
        for i in 0..32 {
            let start = chunk_start(i);
            assert_eq!(chunk_index(start), i);
            assert_eq!(chunk_count(start), i);
            assert_eq!(chunk_index(chunk_start(i + 1) - 1), i);
        }
        assert_eq!(chunk_count(8 * 1024 * 1024), 5);
    }

    #[test]
    fn client_and_host_come_from_the_url_without_leaking_the_query() {
        let u = "https://rr6---sn-x.googlevideo.com/videoplayback?expire=1&c=ANDROID_VR&sig=SECRET";
        assert_eq!(stream_client(u), Some("ANDROID_VR"));
        assert_eq!(url_host(u), Some("rr6---sn-x.googlevideo.com"));
        assert_eq!(stream_client("https://h/p?cc=X&itag=140"), None);
        assert_eq!(stream_client("https://h/p"), None);
        assert_eq!(stream_client("https://h/p?c=a%20b"), None);
    }
}
