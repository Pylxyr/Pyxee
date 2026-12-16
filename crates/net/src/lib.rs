//! How Pyxee talks HTTP. Every crate that makes a request starts from here, so that three decisions are made once:
//!
//! - **Which certificates are trusted:** the system's store, as the app always did. ureq 3 would otherwise use the
//!   Mozilla roots built into it, and a certificate that a company proxy or an antivirus adds to the system would stop
//!   working.
//! - **How big an answer may be:** a body is read through `Body::with_config().limit(..)`, which stops at the limit and
//!   says so (`Error::BodyExceedsLimit`), instead of a hand-made `take` and a length check.
//! - **When a request is tried again:** ureq 3 never retries by itself (ureq 2 did not either, but its callers were
//!   used to a pooled connection being replaced). A connection the server closed while it sat idle fails the first
//!   try with a reset or an early end of the stream; for a request that is safe to repeat, [`retry_stale`] makes
//!   exactly one more try, on a new connection. Anything else (a status, a timeout, a refused connection) is the
//!   caller's to judge.

use std::io::ErrorKind;
use std::time::{Duration, Instant, SystemTime};

/// Media hosts that answered a download with HTTP 429, and until when new downloads from each one wait. Only media
/// downloads from that host wait: searches, song details and the other hosts are not held back.
static MEDIA_HOLDS: std::sync::Mutex<Vec<(String, Instant)>> = std::sync::Mutex::new(Vec::new());
/// How long a media host is left alone after a 429 that said nothing about how long (no `Retry-After`).
const MEDIA_HOLD_DEFAULT: Duration = Duration::from_secs(30);
/// The shortest and longest a media host is left alone after a 429, whatever its `Retry-After` says: a stream address
/// expires within hours, and a song that waits longer than this is better tried from another host.
const MEDIA_HOLD_MIN: Duration = Duration::from_secs(5);
const MEDIA_HOLD_MAX: Duration = Duration::from_mins(2);

fn delay(raw: &str, now: SystemTime) -> Option<u64> {
    let raw = raw.trim();
    raw.parse().ok().or_else(|| {
        let end = httpdate::parse_http_date(raw).ok()?;
        Some(
            end.duration_since(now)
                .unwrap_or_default()
                .as_millis()
                .div_ceil(1000)
                .try_into()
                .unwrap_or(u64::MAX),
        )
    })
}

/// The seconds a `Retry-After` header asks for, if the answer has one that can be read. A caller with no such header
/// picks its own wait: there is no one default that suits every kind of request.
#[must_use]
pub fn retry_after(headers: &ureq::http::HeaderMap) -> Option<u64> {
    headers
        .get("Retry-After")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| delay(s, SystemTime::now()))
}

/// How long a media host is left alone after a 429 that asked for `retry_after` seconds.
fn media_hold(retry_after: Option<u64>) -> Duration {
    retry_after.map_or(MEDIA_HOLD_DEFAULT, |s| {
        Duration::from_secs(s).clamp(MEDIA_HOLD_MIN, MEDIA_HOLD_MAX)
    })
}

/// The media host `url` downloads from, when it is one (`*.googlevideo.com`).
fn media_host(url: &str) -> Option<&str> {
    url.strip_prefix("https://")
        .and_then(|v| v.split(['/', '?']).next())
        .filter(|h| h.ends_with(".googlevideo.com"))
}

/// How long new downloads from the media host of `url` still wait after it answered 429, if they do.
#[must_use]
pub fn media_held(url: &str) -> Option<Duration> {
    let host = media_host(url)?;
    let now = Instant::now();
    MEDIA_HOLDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(h, _)| h == host)
        .and_then(|(_, until)| until.checked_duration_since(now))
        .filter(|d| !d.is_zero())
}

/// New downloads from `host` wait `hold` (plus a little jitter, so that several do not start again together).
fn hold_media(host: &str, hold: Duration) {
    let jitter = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_millis();
    let now = Instant::now();
    let until = now + hold + Duration::from_millis(u64::from(jitter % 1000) + 1);
    let mut holds = MEDIA_HOLDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    holds.retain(|(_, t)| *t > now);
    match holds.iter_mut().find(|(h, _)| h == host) {
        Some((_, t)) => *t = (*t).max(until),
        None => holds.push((host.to_owned(), until)),
    }
    log::info!(
        "media: {host} is limiting downloads (HTTP 429); new downloads from it wait {hold:?}"
    );
}

/// Finish existing transfers. Defer new media opens after a host limit, even with a cached address.
pub fn media_get(
    url: &str,
    req: ureq::RequestBuilder<ureq::typestate::WithoutBody>,
    opening: bool,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let host = media_host(url);
    if opening && media_held(url).is_some() {
        return Err(ureq::Error::StatusCode(429));
    }
    let answer = req.config().http_status_as_error(false).build().call()?;
    let status = answer.status().as_u16();
    if let Some(host) = host
        && status == 429
    {
        hold_media(host, media_hold(retry_after(answer.headers())));
    }
    if status >= 400 {
        return Err(ureq::Error::StatusCode(status));
    }
    Ok(answer)
}

#[test]
fn a_media_429_holds_its_host_briefly_half_a_minute_without_a_retry_after_and_two_minutes_at_most()
{
    assert_eq!(media_hold(None), Duration::from_secs(30));
    assert_eq!(media_hold(Some(86_400)), Duration::from_mins(2));
    assert_eq!(media_hold(Some(0)), Duration::from_secs(5));
    assert_eq!(media_hold(Some(40)), Duration::from_secs(40));
}

#[test]
fn a_media_429_holds_back_only_downloads_from_that_host() {
    hold_media("rr1---held.googlevideo.com", Duration::from_secs(30));
    let left = media_held("https://rr1---held.googlevideo.com/videoplayback?x=1").unwrap();
    assert!(left <= Duration::from_secs(32), "{left:?}");
    assert_eq!(
        media_held("https://rr2---other.googlevideo.com/videoplayback"),
        None
    );
    assert_eq!(
        media_held("https://music.youtube.com/youtubei/v1/player"),
        None
    );
}

#[test]
fn retry_after_seconds_and_dates_round_up() {
    let start = SystemTime::UNIX_EPOCH + Duration::from_millis(501);
    assert_eq!(delay(" 300 ", start), Some(300));
    assert_eq!(delay("Thu, 01 Jan 1970 00:05:00 GMT", start), Some(300));
    assert_eq!(delay("bad", start), None);
}

use ureq::config::ConfigBuilder;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::typestate::AgentScope;

/// A configuration to start an agent from: `pyxee_net::agent_config().timeout_connect(..)....build().into()`.
/// Callers add their own timeouts, user agent and redirect rules.
#[must_use]
pub fn agent_config() -> ConfigBuilder<AgentScope> {
    ureq::Agent::config_builder().tls_config(
        TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build(),
    )
}

/// Whether `e` looks like a reused connection that the server had already closed: the connection was reset, aborted
/// or broken, or the answer ended before it began. A new connection is likely to work; a status answer, a timeout
/// or a refused connection says something else, so those are not this.
#[must_use]
pub fn is_stale_connection(e: &ureq::Error) -> bool {
    matches!(
        e,
        ureq::Error::Io(io) if matches!(
            io.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
        )
    )
}

/// Runs `attempt`, and once more when the first try failed on a stale connection ([`is_stale_connection`]). Only for a
/// request that may be sent twice (a GET). The second answer, good or bad, is the result.
pub fn retry_stale<T>(
    mut attempt: impl FnMut() -> Result<T, ureq::Error>,
) -> Result<T, ureq::Error> {
    match attempt() {
        Err(e) if is_stale_connection(&e) => {
            log::debug!("http: the connection was stale ({e}); trying once more");
            attempt()
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    /// Reads one request head from `s`.
    fn read_head(s: &mut TcpStream) {
        let mut seen = Vec::new();
        let mut b = [0u8; 256];
        while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
            match s.read(&mut b) {
                Ok(0) | Err(_) => return,
                Ok(n) => seen.extend_from_slice(&b[..n]),
            }
        }
    }

    /// A server that answers connection number `drop_first` and earlier by closing without a word, then answers
    /// `status`. Returns its address and the number of connections it has seen.
    fn server(drop_first: usize, status: &'static str) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let seen = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&seen);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                let n = count.fetch_add(1, Ordering::SeqCst) + 1;
                read_head(&mut s);
                if n > drop_first {
                    let _ = write!(
                        s,
                        "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                    );
                }
                // Dropping `s` closes the connection; for the first ones that is the whole answer.
            }
        });
        (url, seen)
    }

    fn agent() -> ureq::Agent {
        agent_config()
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into()
    }

    #[test]
    fn only_a_closed_connection_counts_as_stale() {
        let io = |k| ureq::Error::Io(std::io::Error::from(k));
        for k in [
            ErrorKind::ConnectionReset,
            ErrorKind::ConnectionAborted,
            ErrorKind::BrokenPipe,
            ErrorKind::UnexpectedEof,
        ] {
            assert!(is_stale_connection(&io(k)), "{k:?}");
        }
        for k in [
            ErrorKind::ConnectionRefused,
            ErrorKind::TimedOut,
            ErrorKind::PermissionDenied,
        ] {
            assert!(!is_stale_connection(&io(k)), "{k:?}");
        }
        assert!(!is_stale_connection(&ureq::Error::StatusCode(500)));
        assert!(!is_stale_connection(&ureq::Error::HostNotFound));
        assert!(!is_stale_connection(&ureq::Error::ConnectionFailed));
    }

    #[test]
    fn a_connection_dropped_without_an_answer_is_tried_once_more() {
        let (url, seen) = server(1, "200 OK");
        let agent = agent();
        let mut resp = retry_stale(|| agent.get(&url).call()).expect("the second try answers");
        assert_eq!(resp.body_mut().read_to_string().unwrap(), "ok");
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_server_that_keeps_dropping_is_tried_only_twice() {
        let (url, seen) = server(usize::MAX, "200 OK");
        let agent = agent();
        let err = retry_stale(|| agent.get(&url).call()).unwrap_err();
        assert!(is_stale_connection(&err), "{err:?}");
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_status_answer_is_not_tried_again() {
        let (url, seen) = server(0, "503 Service Unavailable");
        let agent = agent();
        let err = retry_stale(|| agent.get(&url).call()).unwrap_err();
        assert!(matches!(err, ureq::Error::StatusCode(503)), "{err:?}");
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_body_over_the_limit_is_an_error_not_a_cut() {
        let (url, _) = server(0, "200 OK");
        let agent = agent();
        let mut resp = agent.get(&url).call().unwrap();
        let err = resp
            .body_mut()
            .with_config()
            .limit(1)
            .read_to_vec()
            .unwrap_err();
        assert!(matches!(err, ureq::Error::BodyExceedsLimit(1)), "{err:?}");
    }
}
