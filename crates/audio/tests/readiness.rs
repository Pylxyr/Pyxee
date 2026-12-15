//! Readiness: how much of a stream is downloaded ahead of the decoder, a download held back for a song that is not
//! playing yet, and a source that never reads into a part of a stream that has not arrived.

#![cfg(feature = "allow-insecure-http")]
#![allow(clippy::cast_possible_truncation)]

mod common;

use pyxee_audio::decode::LibavSource;
use pyxee_audio::gapless::{Event, GUARD_BYTES, GaplessSource, PreparedTrack, READY_SECS};
use pyxee_audio::http::HttpRangeSource;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const FIRST: u64 = 256 * 1024;
const EDGE: u64 = FIRST + 2 * 1024 * 1024;

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

/// A 48 kHz stereo 16-bit WAV of `secs` seconds of a 440 Hz tone.
fn wav(secs: usize) -> Vec<u8> {
    let frames = 48_000 * secs;
    let data_len = (frames * 4) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&192_000u32.to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let v =
            ((i as f32 / 48_000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.5 * 32767.0) as i16;
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

/// Serves `body` with range requests. While `down` is set, a request for a range that starts at or past `limit`
/// gets "503 Service Unavailable" (the network is down for the rest of the song). Every request is counted.
fn outage_server(
    body: Vec<u8>,
    limit: usize,
    down: Arc<AtomicBool>,
    count: Arc<AtomicUsize>,
) -> String {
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
            count.fetch_add(1, Ordering::SeqCst);
            let text = String::from_utf8_lossy(&req).to_string();
            let range = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let (a, z) = range.split_once('-').unwrap_or(("0", "0"));
            let from: usize = a.trim().parse().unwrap_or(0);
            if from >= limit && down.load(Ordering::SeqCst) {
                let _ = s.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let to = z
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
            if limit == 0 {
                // Opt-in timing fixture. Model one MiB per second, plus ten ms per response.
                std::thread::sleep(Duration::from_millis(
                    10 + part.len() as u64 * 1000 / 1_048_576,
                ));
            }
            let _ = s.write_all(part);
        }
    });
    format!("http://{addr}/track.wav")
}

fn wait_for(secs: u64, cond: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn the_probe_says_how_much_is_downloaded_past_the_reader() {
    let len = 3_000_000u64;
    let url = common::range_server(pattern(len as usize));
    let mut src = HttpRangeSource::open(&url).unwrap();
    let probe = src.probe();
    assert_eq!(probe.total(), len);
    assert!(wait_for(10, || src.buffered_bytes() == len));
    let all = probe.ahead();
    assert_eq!((all.bytes, all.to_end, all.failed), (len, true, false));
    let mut buf = vec![0u8; 1000];
    src.read_exact(&mut buf).unwrap();
    assert_eq!(probe.ahead().bytes, len - 1000);
    src.seek(SeekFrom::Start(2_000_000)).unwrap();
    assert_eq!(probe.ahead().bytes, len - 2_000_000);
    assert!(probe.ahead().to_end);
}

#[test]
fn a_held_download_keeps_only_its_start_until_it_is_let_go() {
    let len = 3_000_000u64; // three ranges
    let url = common::range_server(pattern(len as usize));
    let src = HttpRangeSource::open_held(&url, &[], Arc::new(AtomicBool::new(false)), None, true)
        .unwrap();
    let probe = src.probe();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        src.buffered_bytes(),
        FIRST,
        "only the chunk the reader is in"
    );
    let ahead = probe.ahead();
    assert_eq!((ahead.bytes, ahead.to_end), (FIRST, false));
    probe.set_held(false);
    assert!(
        wait_for(10, || src.buffered_bytes() == len),
        "the rest follows once let go"
    );
    assert!(probe.ahead().to_end);
}

#[test]
fn a_track_is_never_read_into_a_part_that_has_not_arrived_and_plays_on_whole_once_it_does() {
    let body = wav(20); // extends beyond the second range
    let total = body.len() as u64;
    let down = Arc::new(AtomicBool::new(true));
    let count = Arc::new(AtomicUsize::new(0));
    // Only the first two ranges (12.29 s) arrive while the network is down. (libav reads about 4 s of a WAV into its own
    // queue when it opens it, which the probe counts as read: the start needs three seconds past that.)
    let url = outage_server(body, EDGE as usize, down.clone(), count);
    let http = HttpRangeSource::open(&url).unwrap();
    let probe = http.probe();
    let mut track = PreparedTrack::new(
        1,
        Box::new(LibavSource::open(Box::new(http)).unwrap()),
        48_000,
    )
    .unwrap();
    track.set_duration_hint(Some(20_000), 0);
    track.set_buffer(probe.clone());
    let mut src = GaplessSource::new();
    src.push(track);

    let mut buf = vec![0f32; 4096];
    let mut frames = 0u64;
    let mut slowest = Duration::ZERO;
    let started = Instant::now();
    // Fill until the source says it waits for the download, then a little longer.
    let mut waited_since = None;
    while started.elapsed() < Duration::from_secs(10) {
        let t = Instant::now();
        let n = src.fill(&mut buf);
        slowest = slowest.max(t.elapsed());
        frames += (n / 2) as u64;
        if src.waiting() && n == 0 {
            let since = *waited_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(500) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(src.waiting(), "it says why it stopped");
    assert!(
        slowest < Duration::from_millis(250),
        "no fill waits on the network (the download retries for much longer): {slowest:?}"
    );
    // Two ranges, less the 44-byte header and the guard, at 4 bytes a frame (libav's own buffer may hold one more
    // read of 32 KiB, and the last fill a block).
    let edge = (EDGE - 44 - GUARD_BYTES) / 4;
    assert!(
        frames <= EDGE / 4 && frames + 32_768 / 4 + 4096 >= edge,
        "it played up to the guard before the gap: {frames} frames (edge {edge})"
    );

    down.store(false, Ordering::SeqCst);
    let mut first_after = None;
    while started.elapsed() < Duration::from_secs(20) {
        let n = src.fill(&mut buf);
        if n > 0 && first_after.is_none() {
            first_after = Some(probe.ahead());
        }
        frames += (n / 2) as u64;
        if n == 0 && !src.waiting() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let ahead = first_after.expect("it played on");
    let ready = total * READY_SECS * 1000 / 20_000;
    assert!(
        ahead.to_end || ahead.bytes + GUARD_BYTES >= ready,
        "it went on only with {READY_SECS} s downloaded ahead: {ahead:?}"
    );
    assert_eq!(frames, 960_000, "every frame of the song, once");
    let events = src.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Finished {
            frames_emitted: 960_000,
            ..
        }
    )));
    assert!(
        !events.iter().any(|e| matches!(e, Event::Failed { .. })),
        "{events:?}"
    );
}

/// Run on both range implementations with the same 128 kbps, mono PCM fixture.
#[test]
#[ignore = "local timing comparison"]
fn first_pcm() {
    use pyxee_audio::decode::SampleSource;
    let mut body = wav(12);
    body[22..24].copy_from_slice(&1u16.to_le_bytes());
    body[24..28].copy_from_slice(&8000u32.to_le_bytes());
    body[28..32].copy_from_slice(&16000u32.to_le_bytes());
    body[32..34].copy_from_slice(&2u16.to_le_bytes());

    let mut samples = Vec::new();
    for _ in 0..7 {
        let url = outage_server(body.clone(), 0, Arc::default(), Arc::default());
        let start = Instant::now();
        let http = HttpRangeSource::open(&url).unwrap();
        let mut decoder = LibavSource::open(Box::new(http)).unwrap();
        let mut pcm = Vec::new();
        while !pcm.iter().any(|x: &f32| x.abs() > 0.01) {
            assert!(decoder.read(&mut pcm).unwrap());
        }
        samples.push(start.elapsed().as_millis());
    }
    samples.sort_unstable();
    println!("first PCM ms {samples:?}");
}
