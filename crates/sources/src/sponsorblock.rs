//! `SponsorBlock`: crowd-sourced time ranges of a video that are not the song (an off-topic talk or silence in a music
//! video, a sponsor read, a plea to subscribe), so that playback can step over them.
//!
//! Only the first four hex digits of the video id's SHA-256 are sent (the API's own hash-prefix lookup), so the server
//! learns that one of about sixteen thousand videos was played, never which. The answer lists every video with that
//! prefix; the one asked for is picked out here. The segments belong to the `SponsorBlock` project
//! (<https://sponsor.ajay.app>) and are licensed CC BY-NC-SA 4.0; Pyxee only reads them.
//!
//! The idea of skipping these ranges in a music player, and the list of categories worth offering, come from
//! `YumaPlayer` and `ArchiveTune` (GPL-3.0). Nothing of their code is used: this is written from the public API.

use crate::SourceError;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;

/// The public server. Another one (a self-hosted copy) can be set; it must be reached over HTTPS.
pub const DEFAULT_API: &str = "https://sponsor.ajay.app";

/// Every category the API knows that can be skipped, in the order they are listed in Settings.
pub const CATEGORIES: [&str; 9] = [
    "music_offtopic",
    "sponsor",
    "selfpromo",
    "interaction",
    "intro",
    "outro",
    "preview",
    "filler",
    "hook",
];

/// What is on the first time it is turned on: the parts that are never the song. An intro, an outro or a preview can
/// be part of a song, so those are left to the listener.
pub const DEFAULT_CATEGORIES: [&str; 4] = ["music_offtopic", "sponsor", "selfpromo", "interaction"];

const TIMEOUT: Duration = Duration::from_secs(8);
/// A hundred segments is more than any video has; more than that is not an answer to trust.
const MAX_SEGMENTS: usize = 100;
/// Ranges this close are one: there is no point in a stretch of music a fraction of a second long between two skips.
const MERGE_GAP_MS: u64 = 250;
/// The longest a submission's idea of the video's length may differ from the song's before it is taken to be about
/// another cut of it (a radio edit, a live version) and its times are not trusted.
const LENGTH_TOLERANCE_MS: u64 = 3_000;
/// The longest answer read.
const MAX_ANSWER_BYTES: u64 = 4 << 20;

/// A range of the song to step over, in milliseconds from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// `categories` without what the API does not know, repeats and case, in the order of [`CATEGORIES`].
#[must_use]
pub fn sanitize_categories<S: AsRef<str>>(categories: &[S]) -> Vec<String> {
    CATEGORIES
        .iter()
        .filter(|known| {
            categories
                .iter()
                .any(|c| c.as_ref().trim().eq_ignore_ascii_case(known))
        })
        .map(|c| (*c).to_string())
        .collect()
}

/// A server address as it is kept: `https`, with a host, no credentials, query or fragment, and no trailing slash.
/// Empty means the public server. `None` for anything else.
#[must_use]
pub fn normalize_api_url(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return Some(DEFAULT_API.to_string());
    }
    let rest = value
        .get(..8)
        .filter(|p| p.eq_ignore_ascii_case("https://"))?;
    let after = &value[rest.len()..];
    let authority = after.split('/').next()?;
    if authority.is_empty()
        || authority.contains(['@', '?', '#', ' '])
        || after.contains(['?', '#'])
        || after.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(format!("https://{}", after.trim_end_matches('/')))
}

/// The video id of a `yt:<id>` track key; `None` for a local file or anything that is not an 11-character id.
#[must_use]
pub fn video_id_of(key: &str) -> Option<&str> {
    let id = key.strip_prefix("yt:")?;
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(id)
}

/// The first four hex digits of the SHA-256 of `id`.
#[must_use]
pub fn hash_prefix(id: &str) -> String {
    let d = Sha256::digest(id.as_bytes());
    format!("{:02x}{:02x}", d[0], d[1])
}

/// The request address for `id`: the hash-prefix lookup, asking for the skip action of `categories` on `YouTube` only.
fn request_url(api: &str, id: &str, categories: &[String]) -> String {
    let list = categories
        .iter()
        .map(|c| format!("%22{c}%22"))
        .collect::<Vec<_>>()
        .join("%2C");
    format!(
        "{api}/api/skipSegments/{}?categories=%5B{list}%5D&actionTypes=%5B%22skip%22%5D&service=YouTube",
        hash_prefix(id)
    )
}

/// Reads an answer: the ranges for the video `id` in `categories` (a submission's other action types are left out),
/// sorted and merged. `length_ms` is the song's length when it is known, to leave out the ranges that were timed on
/// a video of another length. An answer that has no entry for the video, or no usable range, is no ranges.
pub fn parse(
    body: &str,
    id: &str,
    categories: &[String],
    length_ms: Option<u64>,
) -> Result<Vec<Segment>, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError::Parse(e.to_string()))?;
    let videos = v.as_array().ok_or_else(|| {
        SourceError::Parse("the SponsorBlock answer is not a list of videos".into())
    })?;
    let mut out: Vec<Segment> = videos
        .iter()
        .filter(|video| video.get("videoID").and_then(Value::as_str) == Some(id))
        .filter_map(|video| video.get("segments").and_then(Value::as_array))
        .flatten()
        .filter(|s| s.get("actionType").and_then(Value::as_str) == Some("skip"))
        .filter(|s| {
            s.get("category")
                .and_then(Value::as_str)
                .is_some_and(|c| categories.iter().any(|w| w == c))
        })
        .filter(|s| same_length(s, length_ms))
        .filter_map(|s| {
            let range = s.get("segment")?.as_array()?;
            let (a, b) = (range.first()?.as_f64()?, range.get(1)?.as_f64()?);
            (a.is_finite() && b.is_finite() && a >= 0.0 && b > a && b < 86_400.0).then(|| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                Segment {
                    start_ms: (a * 1000.0).round() as u64,
                    end_ms: (b * 1000.0).round() as u64,
                }
            })
        })
        .take(MAX_SEGMENTS)
        .collect();
    out.sort_by_key(|s| (s.start_ms, s.end_ms));
    let mut merged: Vec<Segment> = Vec::with_capacity(out.len());
    for s in out {
        match merged.last_mut() {
            Some(last) if s.start_ms <= last.end_ms + MERGE_GAP_MS => {
                last.end_ms = last.end_ms.max(s.end_ms);
            }
            _ => merged.push(s),
        }
    }
    Ok(merged)
}

/// Whether a range was timed on a video as long as the song (or nobody knows either length).
fn same_length(segment: &Value, length_ms: Option<u64>) -> bool {
    let (Some(song), Some(video)) = (
        length_ms,
        segment.get("videoDuration").and_then(Value::as_f64),
    ) else {
        return true;
    };
    // The API reports 0 when the submitter did not know.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let video_ms = (video.max(0.0) * 1000.0) as u64;
    video_ms == 0 || song.abs_diff(video_ms) <= LENGTH_TOLERANCE_MS
}

/// The ranges of the video `id` that are in `categories`, asked of the server `api` (see [`normalize_api_url`]).
/// A video nobody has marked is no ranges, not an error.
pub fn fetch(
    api: &str,
    id: &str,
    categories: &[String],
    length_ms: Option<u64>,
) -> Result<Vec<Segment>, SourceError> {
    if categories.is_empty() {
        return Ok(Vec::new());
    }
    let url = request_url(api, id, categories);
    let agent = crate::net::agent();
    let answer = pyxee_net::retry_stale(|| {
        agent
            .get(&url)
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .header("User-Agent", concat!("Pyxee/", env!("CARGO_PKG_VERSION")))
            .header("Accept", "application/json")
            .call()
    });
    match answer {
        Ok(mut r) => {
            let body = r
                .body_mut()
                .with_config()
                .limit(MAX_ANSWER_BYTES)
                .read_to_string()
                .map_err(|e| SourceError::Failed(e.to_string()))?;
            parse(&body, id, categories, length_ms)
        }
        // "No segments for any video with this prefix".
        Err(ureq::Error::StatusCode(404)) => Ok(Vec::new()),
        Err(ureq::Error::StatusCode(429)) => Err(SourceError::RateLimited),
        Err(ureq::Error::StatusCode(c)) => Err(SourceError::Failed(format!(
            "SponsorBlock failed (HTTP {c})"
        ))),
        Err(_) => Err(SourceError::Offline),
    }
}

/// Decides when playback steps over a range. It keeps what a listener expects of it:
/// - a range is stepped over once, and it is stepped over a little before it would be heard;
/// - a seek by the listener is respected: one that lands inside a range plays that range through, and the player
///   does not jump again for a moment after any seek;
/// - what is left of a range shorter than a tenth of a second is not worth a jump.
#[derive(Debug, Default)]
pub struct Skipper {
    /// The end of the range that was last stepped over or played through on purpose: it is not stepped over again
    /// until the position has left it.
    spared_end: Option<u64>,
    quiet_until_ms: u64,
}

/// How long before a range starts it is stepped over, so that the listener does not hear its first moment.
const LEAD_MS: u64 = 120;
/// The ranges' end is not trusted to the millisecond.
const END_TOLERANCE_MS: u64 = 50;
const MIN_JUMP_MS: u64 = 100;
/// After a seek by the listener nothing is stepped over for this long.
const QUIET_AFTER_SEEK_MS: u64 = 1_500;

impl Skipper {
    /// A new song: nothing is spared or quiet.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The listener moved to `to_ms` at `now_ms` (any monotonic clock): a range that holds `to_ms` is played through.
    pub fn user_seek(&mut self, segments: &[Segment], to_ms: u64, now_ms: u64) {
        self.quiet_until_ms = now_ms + QUIET_AFTER_SEEK_MS;
        self.spared_end = segments
            .iter()
            .find(|s| to_ms >= s.start_ms && to_ms < s.end_ms)
            .map(|s| s.end_ms);
    }

    /// Where to jump to, if the song at `position_ms` (what is heard) is at or in a range.
    pub fn check(&mut self, segments: &[Segment], position_ms: u64, now_ms: u64) -> Option<u64> {
        if now_ms < self.quiet_until_ms {
            return None;
        }
        let Some(s) = segments.iter().find(|s| {
            position_ms + LEAD_MS >= s.start_ms && position_ms + END_TOLERANCE_MS < s.end_ms
        }) else {
            self.spared_end = None;
            return None;
        };
        if self.spared_end == Some(s.end_ms) {
            return None;
        }
        if s.end_ms.saturating_sub(position_ms) < MIN_JUMP_MS {
            return None;
        }
        self.spared_end = Some(s.end_ms);
        Some(s.end_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ytmusic::testserver;

    const ID: &str = "dQw4w9WgXcQ";

    fn cats(list: &[&str]) -> Vec<String> {
        list.iter().map(|c| (*c).to_string()).collect()
    }

    fn seg(a: u64, b: u64) -> Segment {
        Segment {
            start_ms: a,
            end_ms: b,
        }
    }

    fn answer(segments: &str) -> String {
        format!(r#"[{{"videoID":"{ID}","hash":"x","segments":[{segments}]}}]"#)
    }

    fn one(range: &str, category: &str, extra: &str) -> String {
        format!(r#"{{"segment":{range},"category":"{category}","actionType":"skip"{extra}}}"#)
    }

    #[test]
    fn the_hash_prefix_is_four_hex_digits_of_the_sha256() {
        // sha256("dQw4w9WgXcQ") starts with these bytes.
        let p = hash_prefix(ID);
        assert_eq!(p.len(), 4);
        assert!(
            p.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(hash_prefix("abc"), "ba78", "sha256(\"abc\") is ba7816bf...");
        assert_eq!(hash_prefix(ID), hash_prefix(ID));
    }

    #[test]
    fn only_youtube_keys_with_a_real_id_are_looked_up() {
        assert_eq!(video_id_of("yt:dQw4w9WgXcQ"), Some("dQw4w9WgXcQ"));
        assert_eq!(video_id_of("yt:a-b_c1234567"), None, "12 characters");
        assert_eq!(video_id_of("yt:short"), None);
        assert_eq!(video_id_of("file:C:/a.mp3"), None);
        assert_eq!(video_id_of("yt:dQw4w9WgX/Q"), None);
        assert_eq!(video_id_of("dQw4w9WgXcQ"), None);
    }

    #[test]
    fn categories_are_kept_known_once_and_in_the_listed_order() {
        assert_eq!(
            sanitize_categories(&["Sponsor", "nope", "music_offtopic", "sponsor"]),
            ["music_offtopic", "sponsor"]
        );
        assert_eq!(sanitize_categories::<&str>(&[]).len(), 0);
        assert_eq!(sanitize_categories(&DEFAULT_CATEGORIES), DEFAULT_CATEGORIES);
    }

    #[test]
    fn a_server_address_must_be_https_and_plain() {
        assert_eq!(normalize_api_url(""), Some(DEFAULT_API.into()));
        assert_eq!(normalize_api_url("  "), Some(DEFAULT_API.into()));
        assert_eq!(
            normalize_api_url(" HTTPS://sb.example.org/ "),
            Some("https://sb.example.org".into())
        );
        assert_eq!(
            normalize_api_url("https://sb.example.org/sponsor/"),
            Some("https://sb.example.org/sponsor".into())
        );
        for bad in [
            "http://sb.example.org",
            "https://",
            "https://user@sb.example.org",
            "https://sb.example.org?x=1",
            "https://sb.example.org/#top",
            "sb.example.org",
            "https://sb example.org",
            "ftp://sb.example.org",
        ] {
            assert_eq!(normalize_api_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_request_names_the_prefix_the_categories_and_the_skip_action() {
        let url = request_url(
            "https://sb.example",
            ID,
            &cats(&["sponsor", "music_offtopic"]),
        );
        assert_eq!(
            url,
            format!(
                "https://sb.example/api/skipSegments/{}?categories=%5B%22sponsor%22%2C%22music_offtopic%22%5D&actionTypes=%5B%22skip%22%5D&service=YouTube",
                hash_prefix(ID)
            )
        );
        assert!(!url.contains(ID), "the video id itself is never sent");
    }

    #[test]
    fn ranges_are_read_filtered_sorted_and_merged() {
        let body = answer(
            &[
                one("[100.0, 130.5]", "sponsor", ""),
                one("[10, 20]", "music_offtopic", ""),
                one("[130.6, 140]", "sponsor", ""),
                one("[500, 600]", "intro", ""),
                r#"{"segment":[1,2],"category":"sponsor","actionType":"mute"}"#.to_string(),
            ]
            .join(","),
        );
        let s = parse(&body, ID, &cats(&["sponsor", "music_offtopic"]), None).unwrap();
        assert_eq!(s, [seg(10_000, 20_000), seg(100_000, 140_000)]);
    }

    #[test]
    fn other_videos_with_the_same_prefix_are_ignored() {
        let body = format!(
            r#"[{{"videoID":"zzzzzzzzzzz","segments":[{}]}},{{"videoID":"{ID}","segments":[{}]}}]"#,
            one("[1,2]", "sponsor", ""),
            one("[3,4]", "sponsor", "")
        );
        assert_eq!(
            parse(&body, ID, &cats(&["sponsor"]), None).unwrap(),
            [seg(3_000, 4_000)]
        );
        assert_eq!(parse("[]", ID, &cats(&["sponsor"]), None).unwrap().len(), 0);
    }

    #[test]
    fn broken_ranges_and_answers_are_dropped_or_errors() {
        let body = answer(
            &[
                one("[5, 5]", "sponsor", ""),
                one("[9, 3]", "sponsor", ""),
                one("[-1, 3]", "sponsor", ""),
                one("[1]", "sponsor", ""),
                one("\"x\"", "sponsor", ""),
                one("[1, 9999999]", "sponsor", ""),
                one("[2, 4]", "sponsor", ""),
            ]
            .join(","),
        );
        assert_eq!(
            parse(&body, ID, &cats(&["sponsor"]), None).unwrap(),
            [seg(2_000, 4_000)]
        );
        for bad in ["<html>", "{}", "null", ""] {
            assert!(parse(bad, ID, &cats(&["sponsor"]), None).is_err(), "{bad}");
        }
    }

    #[test]
    fn ranges_timed_on_a_video_of_another_length_are_left_out() {
        let body = answer(
            &[
                one("[10, 20]", "sponsor", r#","videoDuration":213.0"#),
                one("[30, 40]", "sponsor", r#","videoDuration":260.4"#),
                one("[50, 60]", "sponsor", r#","videoDuration":0"#),
                one("[70, 80]", "sponsor", ""),
            ]
            .join(","),
        );
        let c = cats(&["sponsor"]);
        let some = |len| parse(&body, ID, &c, len).unwrap();
        assert_eq!(
            some(Some(214_000)),
            [
                seg(10_000, 20_000),
                seg(50_000, 60_000),
                seg(70_000, 80_000)
            ]
        );
        assert_eq!(some(None).len(), 4, "an unknown song length trusts all");
    }

    #[test]
    fn the_count_is_capped() {
        let many: Vec<String> = (0..300)
            .map(|i| one(&format!("[{}, {}]", i * 10, i * 10 + 1), "sponsor", ""))
            .collect();
        let s = parse(&answer(&many.join(",")), ID, &cats(&["sponsor"]), None).unwrap();
        assert_eq!(s.len(), MAX_SEGMENTS);
    }

    #[test]
    fn fetching_asks_the_hash_prefix_and_reads_the_answer() {
        let (url, request) = testserver::once(200, &answer(&one("[1, 2]", "sponsor", "")));
        let base = url.trim_end_matches("/youtubei/v1/search");
        let s = fetch(base, ID, &cats(&["sponsor"]), None).unwrap();
        assert_eq!(s, [seg(1_000, 2_000)]);
        let sent = request.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            sent.starts_with(&format!("GET /api/skipSegments/{}?", hash_prefix(ID))),
            "{sent}"
        );
        assert!(sent.to_lowercase().contains("user-agent: pyxee/"), "{sent}");
        assert!(!sent.contains(ID), "{sent}");
    }

    #[test]
    fn a_video_nobody_marked_is_no_ranges_and_failures_are_told_apart() {
        let c = cats(&["sponsor"]);
        let (url, _) = testserver::once(404, "Not Found");
        let base = url.trim_end_matches("/youtubei/v1/search");
        assert_eq!(fetch(base, ID, &c, None), Ok(Vec::new()));
        let (url, _) = testserver::once(429, "");
        let base = url.trim_end_matches("/youtubei/v1/search");
        assert_eq!(fetch(base, ID, &c, None), Err(SourceError::RateLimited));
        let (url, _) = testserver::once(500, "");
        let base = url.trim_end_matches("/youtubei/v1/search");
        assert!(matches!(
            fetch(base, ID, &c, None),
            Err(SourceError::Failed(_))
        ));
        assert_eq!(
            fetch("http://127.0.0.1:1", ID, &c, None),
            Err(SourceError::Offline)
        );
        // No categories: nothing is asked.
        assert_eq!(fetch("http://127.0.0.1:1", ID, &[], None), Ok(Vec::new()));
    }

    #[test]
    fn a_range_is_stepped_over_once_and_a_little_before_it_is_heard() {
        let segs = [seg(10_000, 20_000)];
        let mut k = Skipper::default();
        assert_eq!(k.check(&segs, 5_000, 0), None);
        assert_eq!(k.check(&segs, 9_870, 0), None, "more than the lead early");
        assert_eq!(k.check(&segs, 9_900, 0), Some(20_000));
        // The jump is still on its way: the next look does not ask for another.
        assert_eq!(k.check(&segs, 9_950, 100), None);
        assert_eq!(k.check(&segs, 20_000, 200), None);
        assert_eq!(k.check(&segs, 20_040, 200), None);
        // Playing on out of it, and coming back to it (a repeat, a seek back) steps over it again.
        assert_eq!(k.check(&segs, 25_000, 300), None);
        assert_eq!(k.check(&segs, 10_500, 400), Some(20_000));
    }

    #[test]
    fn a_range_at_the_start_is_stepped_over_at_once_and_one_at_the_end_reaches_it() {
        let mut k = Skipper::default();
        assert_eq!(k.check(&[seg(0, 8_000)], 0, 0), Some(8_000));
        k.reset();
        assert_eq!(k.check(&[seg(200_000, 213_000)], 199_900, 0), Some(213_000));
        k.reset();
        // What is left of a range is too little to jump.
        assert_eq!(k.check(&[seg(0, 8_000)], 7_950, 0), None);
        assert_eq!(k.check(&[seg(0, 8_000)], 7_901, 0), None);
    }

    #[test]
    fn a_seek_into_a_range_plays_it_and_a_seek_elsewhere_is_left_alone_for_a_moment() {
        let segs = [seg(10_000, 20_000), seg(50_000, 60_000)];
        let mut k = Skipper::default();
        k.user_seek(&segs, 12_000, 1_000);
        assert_eq!(k.check(&segs, 12_100, 1_100), None, "quiet after a seek");
        assert_eq!(
            k.check(&segs, 14_000, 5_000),
            None,
            "played through on purpose"
        );
        assert_eq!(k.check(&segs, 30_000, 5_100), None);
        assert_eq!(
            k.check(&segs, 50_100, 5_200),
            Some(60_000),
            "the next one is not spared"
        );
        // A seek to just before a range: nothing for a moment, then it is stepped over as usual.
        k.user_seek(&segs, 49_900, 10_000);
        assert_eq!(k.check(&segs, 49_950, 10_500), None);
        assert_eq!(k.check(&segs, 50_100, 11_600), Some(60_000));
    }
}
