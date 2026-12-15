//! Every request of a stream goes over the same connection. A body that is not read to its end closes the connection,
//! which on a real stream host costs a new TCP and TLS handshake for every chunk of every song.

#![cfg(feature = "allow-insecure-http")]

use pyxee_audio::http::HttpRangeSource;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A range server that keeps connections open, counting the connections it accepts and the requests it answers.
fn server(body: Vec<u8>) -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let conns = Arc::new(AtomicUsize::new(0));
    let reqs = Arc::new(AtomicUsize::new(0));
    let (c, r) = (conns.clone(), reqs.clone());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            c.fetch_add(1, Ordering::SeqCst);
            let body = body.clone();
            let r = r.clone();
            std::thread::spawn(move || {
                loop {
                    let (mut req, mut b) = (Vec::new(), [0u8; 1]);
                    while !req.ends_with(b"\r\n\r\n") {
                        if s.read(&mut b).unwrap_or(0) == 0 {
                            return;
                        }
                        req.push(b[0]);
                    }
                    r.fetch_add(1, Ordering::SeqCst);
                    let req = String::from_utf8_lossy(&req).to_ascii_lowercase();
                    let spec = req
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes=").map(str::to_string))
                        .unwrap();
                    let (a, z) = spec.split_once('-').unwrap();
                    let from: usize = a.trim().parse().unwrap();
                    let to = z.trim().parse::<usize>().unwrap().min(body.len() - 1);
                    let part = &body[from..=to];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\n\r\n",
                        body.len(),
                        part.len()
                    );
                    if s.write_all(head.as_bytes()).is_err() || s.write_all(part).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (format!("http://{addr}/a"), conns, reqs)
}

#[test]
fn all_chunks_of_several_songs_share_one_connection() {
    // Previously 16 equal ranges per song. Now a small opening range and four larger ones.
    let len = 8 * 1024 * 1024;
    let (baseline, _, old) = server(vec![7u8; len]);
    let agent = ureq::Agent::new_with_defaults();
    let chunk = 512 * 1024;
    let probe = std::iter::once((0, 0));
    for (a, z) in probe.chain((0..len).step_by(chunk).map(|a| (a, a + chunk - 1))) {
        let mut reply = agent
            .get(&baseline)
            .header("Range", format!("bytes={a}-{z}"))
            .call()
            .unwrap();
        std::io::copy(&mut reply.body_mut().as_reader(), &mut std::io::sink()).unwrap();
    }
    assert_eq!(old.load(Ordering::SeqCst), 17);
    let (url, connections, requests) = server(vec![7u8; len]);
    for _ in 0..3 {
        let mut source = HttpRangeSource::open(&url).unwrap();
        let mut all = Vec::new();
        source.read_to_end(&mut all).unwrap();
        assert_eq!(all.len(), len);
    }
    assert_eq!(
        requests.load(Ordering::SeqCst),
        3 * 6,
        "a probe and five chunks each"
    );
    assert_eq!(connections.load(Ordering::SeqCst), 1);
}
