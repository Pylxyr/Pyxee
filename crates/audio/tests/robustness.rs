//! Failure modes must degrade gracefully: clear errors, no panics, no silent skips.

// Silence and unity gain are exact by construction in these tests.
#![allow(clippy::float_cmp)]

use pyxee_audio::AudioError;
use pyxee_audio::decode::{LibavSource, SampleSource};
use pyxee_audio::gapless::{Event, GaplessSource, PreparedTrack};
use pyxee_audio::http::HttpRangeSource;
use pyxee_audio::pipeline::{Pipeline, Volume};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

fn fixture(name: &str) -> PathBuf {
    pyxee_audio::test_fixtures().join(name)
}

fn tmp(name: &str, bytes: &[u8]) -> PathBuf {
    let p = std::env::temp_dir().join(format!("pyxee-test-{}-{name}", std::process::id()));
    std::fs::write(&p, bytes).unwrap();
    p
}

fn drain(g: &mut GaplessSource) -> Vec<f32> {
    let mut all = Vec::new();
    let mut buf = vec![0f32; 4096];
    loop {
        let n = g.fill(&mut buf);
        all.extend_from_slice(&buf[..n]);
        if n < buf.len() {
            return all;
        }
    }
}

struct Fake {
    mono: bool,
    left: usize,
}

impl SampleSource for Fake {
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn channels(&self) -> usize {
        if self.mono { 1 } else { 2 }
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        if self.left == 0 {
            return Ok(false);
        }
        let n = self.left.min(1000);
        self.left -= n;
        for i in 0..n {
            let v = (i as f32 * 0.1).sin() * 0.5 + 0.1;
            out.push(v);
            if !self.mono {
                out.push(v);
            }
        }
        Ok(true)
    }
}

#[test]
fn garbage_file_gives_a_clear_error() {
    let p = tmp("garbage.mp3", &[0x13, 0x37, 0x42, 0x99].repeat(5000));
    let err = LibavSource::open_path(&p)
        .err()
        .expect("garbage must not open");
    println!("{err}");
    assert!(matches!(err, AudioError::Unsupported(_)), "{err:?}");
}

#[test]
fn truncated_file_plays_what_it_has() {
    let full = std::fs::read(fixture("a_44k.mp3")).unwrap();
    let p = tmp("trunc.mp3", &full[..full.len() * 4 / 10]);
    let mut g = GaplessSource::new();
    g.push(PreparedTrack::new(1, Box::new(LibavSource::open_path(&p).unwrap()), 48_000).unwrap());
    let frames = drain(&mut g).len() / 2;
    println!("truncated mp3 decoded {frames} frames");
    assert!(frames > 10_000 && frames < 96_000);
}

#[test]
fn empty_track_is_reported_as_failed_not_skipped() {
    let mut g = GaplessSource::new();
    g.push(
        PreparedTrack::new(
            1,
            Box::new(Fake {
                mono: false,
                left: 0,
            }),
            48_000,
        )
        .unwrap(),
    );
    g.push(
        PreparedTrack::new(
            2,
            Box::new(Fake {
                mono: false,
                left: 5000,
            }),
            48_000,
        )
        .unwrap(),
    );
    let frames = drain(&mut g).len() / 2;
    let ev = g.drain_events();
    assert_eq!(frames, 5000);
    assert!(
        ev.iter().any(|e| matches!(e, Event::Failed { id: 1, .. })),
        "{ev:?}"
    );
    assert!(
        ev.iter().any(|e| matches!(
            e,
            Event::Finished {
                id: 2,
                frames_emitted: 5000,
                ..
            }
        )),
        "{ev:?}"
    );
}

#[test]
fn mono_is_upmixed_to_identical_stereo() {
    let mut g = GaplessSource::new();
    g.push(
        PreparedTrack::new(
            1,
            Box::new(Fake {
                mono: true,
                left: 3000,
            }),
            48_000,
        )
        .unwrap(),
    );
    let out = drain(&mut g);
    assert_eq!(out.len(), 6000);
    assert!(out.chunks(2).all(|f| f[0] == f[1]));
}

#[test]
fn three_tracks_join_without_losing_frames() {
    let mut g = GaplessSource::new();
    for (id, n) in [(1u64, 7777usize), (2, 1), (3, 12345)] {
        g.push(
            PreparedTrack::new(
                id,
                Box::new(Fake {
                    mono: false,
                    left: n,
                }),
                48_000,
            )
            .unwrap(),
        );
    }
    assert_eq!(drain(&mut g).len() / 2, 7777 + 1 + 12345);
}

/// Minimal range-capable HTTP server (one request per connection). `forbid` makes every request 403.
fn serve(body: Vec<u8>, forbid: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            let text = String::from_utf8_lossy(&req).to_string();
            if forbid {
                let _ = s.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            let to: usize = b
                .trim()
                .parse::<usize>()
                .unwrap_or(body.len() - 1)
                .min(body.len() - 1);
            let part = &body[from..=to];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(part);
        }
    });
    format!("http://{addr}/track")
}

#[test]
fn streams_over_http_range_requests_like_a_local_file() {
    let bytes = std::fs::read(fixture("a_44k.flac")).unwrap();
    let url = serve(bytes, false);
    let src = HttpRangeSource::open(&url).unwrap();
    let mut g = GaplessSource::new();
    g.push(
        PreparedTrack::new(
            1,
            Box::new(LibavSource::open(Box::new(src)).unwrap()),
            48_000,
        )
        .unwrap(),
    );
    assert_eq!(drain(&mut g).len() / 2, 96_000);
}

#[test]
fn rejected_url_is_reported_as_expired_so_it_can_be_re_resolved() {
    let url = serve(Vec::new(), true);
    let err = HttpRangeSource::open(&url).err().expect("403 must fail");
    assert!(matches!(err, AudioError::UrlExpired(403)), "{err:?}");
}

/// Answers the first `ok_requests` requests like a range server, then HTTP 429 to every later one.
fn serve_then_limit(body: Vec<u8>, ok_requests: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut served = 0;
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            if served >= ok_requests {
                let _ = s.write_all(
                    b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            served += 1;
            let text = String::from_utf8_lossy(&req).to_string();
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            let to: usize = b.trim().parse::<usize>().unwrap_or(0).min(body.len() - 1);
            let part = &body[from..=to];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(part);
        }
    });
    format!("http://{addr}/track")
}

#[test]
fn a_429_from_the_stream_server_is_rate_limited_not_offline_whether_it_comes_at_open_or_mid_stream()
{
    let bytes = std::fs::read(fixture("a_44k.flac")).unwrap();
    // At once: the very first request is refused.
    let url = serve_then_limit(bytes.clone(), 0);
    let err = HttpRangeSource::open(&url).err().expect("429 must fail");
    assert!(matches!(err, AudioError::RateLimited), "{err:?}");
    // Mid-stream: the probe works, then the server starts limiting before the decoder gets any data.
    let url = serve_then_limit(bytes, 1);
    let src = HttpRangeSource::open(&url).expect("the probe is answered");
    let err = LibavSource::open(Box::new(src))
        .err()
        .expect("429 must fail");
    assert!(matches!(err, AudioError::RateLimited), "{err:?}");
    // The player keeps the song and shows the transient notice, instead of skipping or saying "offline".
    assert!(matches!(
        pyxee_audio::gapless::FailKind::from(&err),
        pyxee_audio::gapless::FailKind::RateLimited
    ));
}

#[test]
fn a_server_without_range_support_is_reported_as_unusable_for_this_reader_not_as_being_offline() {
    // A plain file server answers 200 with the whole body and no Content-Range. The song is fine; this
    // reader just cannot use it, so the caller must be able to tell it apart from an outage and report it clearly.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut b = [0u8; 1];
            let mut req = Vec::new();
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nabcd",
            );
        }
    });
    let err = HttpRangeSource::open(&format!("http://{addr}/x"))
        .err()
        .expect("must not open");
    assert!(matches!(err, AudioError::Unsupported(_)), "{err:?}");
}

/// Answers the probe (`bytes=0-0`) like a range server and then never answers anything else.
fn serve_probe_only(total: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            std::thread::spawn(move || {
                let mut req = Vec::new();
                let mut b = [0u8; 1];
                while !req.ends_with(b"\r\n\r\n") {
                    if s.read(&mut b).unwrap_or(0) == 0 {
                        return;
                    }
                    req.push(b[0]);
                }
                if String::from_utf8_lossy(&req).contains("bytes=0-0\r\n") {
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{total}\r\nContent-Length: 1\r\nConnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&[0]);
                } else {
                    std::thread::sleep(Duration::from_secs(30)); // never answers
                }
            });
        }
    });
    format!("http://{addr}/track")
}

/// A few buffers of audio, then a read that needs bytes from the network (like a decoder running into a chunk
/// that has not arrived).
struct WaitsForTheNetwork {
    http: HttpRangeSource,
    calls: usize,
}

impl SampleSource for WaitsForTheNetwork {
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, AudioError> {
        self.calls += 1;
        if self.calls > 3 {
            let mut byte = [0u8; 1];
            // One byte is enough to block on the network. Not `read_exact`: it retries on `Interrupted`, which is how
            // a flush cancels this read, and the test would never return.
            let got = self.http.read(&mut byte)?;
            assert!(got <= byte.len());
        }
        out.extend(std::iter::repeat_n(0.1, 24_000));
        Ok(true)
    }
}

#[test]
fn flush_returns_at_once_while_the_producer_waits_for_a_chunk_that_never_arrives() {
    let url = serve_probe_only(2 * 1024 * 1024);
    let (tx, _rx) = channel();
    let p = Pipeline::new(48_000, tx, Volume::default());
    let http = HttpRangeSource::open_with_cancel(&url, &[], p.cancel_token()).unwrap();
    p.push(PreparedTrack::new(1, Box::new(WaitsForTheNetwork { http, calls: 0 }), 48_000).unwrap());
    // Give the producer time to run into the read that never gets its data (it holds the source lock there).
    std::thread::sleep(Duration::from_millis(500));
    let started = Instant::now();
    p.flush();
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "flush took {:?}",
        started.elapsed()
    );
}

/// Serves `body` at two addresses like `YouTube` does for a limited visitor id: `/limited` answers ranges that start in
/// the first 256 KiB and refuses (HTTP 403) every later one; `/fresh` answers every range.
fn serve_limited_and_fresh(body: Vec<u8>) -> (String, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") {
                if s.read(&mut b).unwrap_or(0) == 0 {
                    break;
                }
                req.push(b[0]);
            }
            let text = String::from_utf8_lossy(&req).to_string();
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            let to: usize = b.trim().parse::<usize>().unwrap_or(0).min(body.len() - 1);
            if text.starts_with("GET /limited") && from >= 256 * 1024 {
                let _ = s.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            let part = &body[from..=to];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len(),
                part.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(part);
        }
    });
    (
        format!("http://{addr}/limited"),
        format!("http://{addr}/fresh"),
    )
}

#[test]
fn an_address_refused_part_way_through_is_swapped_for_a_fresh_one_and_the_song_arrives_whole() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    let body: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let (limited, fresh) = serve_limited_and_fresh(body.clone());
    let asked = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&asked);
    let mut src = HttpRangeSource::open(&limited)
        .unwrap()
        .with_renewal(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Some((fresh.clone(), Vec::new()))
        }));
    let mut got = Vec::new();
    src.read_to_end(&mut got)
        .expect("the whole song is read without an error");
    assert_eq!(got.len(), body.len());
    assert!(got == body, "the bytes after the swap are the same file");
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "one fresh address was enough"
    );
}

#[test]
fn without_a_fresh_address_a_refusal_part_way_through_still_ends_the_song_as_expired() {
    let body: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let (limited, _) = serve_limited_and_fresh(body);
    let mut src = HttpRangeSource::open(&limited).unwrap();
    let mut got = Vec::new();
    let err = src
        .read_to_end(&mut got)
        .expect_err("the refusal must come through");
    assert!(got.len() <= 256 * 1024, "{}", got.len());
    assert!(err.to_string().contains("403"), "{err}");
}
