//! When two listings are the same recording: "A Thousand Miles (Official Video)" by Vanessa Carlton is the song "A
//! Thousand Miles" by her, but "A Thousand Miles (Live)" is not. Used to find a video's song and to warn about a
//! second version of a song in a playlist.

use crate::UNKNOWN_ARTIST;

/// Words in a video's title that say what kind of video it is, not which recording: a bracketed part or a trailing
/// "- ..." made only of these is dropped before titles are compared. "Live", "acoustic", "remix", "cover" and the like
/// are not among them, so a live video is never taken for the studio song.
pub const VIDEO_WORDS: &[&str] = &[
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
pub fn is_video_note(inner: &str) -> bool {
    let words = plain_words(inner);
    let mut parts = words.split(' ').filter(|w| !w.is_empty());
    let Some(first) = parts.clone().next() else {
        return true;
    };
    matches!(first, "feat" | "ft" | "featuring") || parts.all(|w| VIDEO_WORDS.contains(&w))
}

/// A title reduced to what names the recording: video notes dropped (see `is_video_note`), then `plain_words`.
pub fn recording_title(title: &str) -> String {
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
pub fn plain_words(text: &str) -> String {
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

/// The (title, artist) pairs a listing can be read as: its own, and for an upload titled "Artist - Title" that one too
/// (its channel is often not the artist). Pairs with an empty part are left out.
#[must_use]
pub fn readings(title: &str, artist: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let artist_words = plain_words(artist);
    if !artist_words.is_empty() && artist_words != plain_words(UNKNOWN_ARTIST) {
        out.push((recording_title(title), artist_words));
    }
    if let Some((left, right)) = title.split_once(" - ") {
        out.push((recording_title(right), plain_words(left)));
    }
    out.retain(|(t, a)| !t.is_empty() && !a.is_empty());
    out
}

/// Whether the recording `title` by `artist` is among `wanted` (from [`readings`]): the same title once video notes
/// are dropped, by an artist that names the same person or band ("Calvin Harris" in "Calvin Harris & Dua Lipa").
#[must_use]
pub fn is_reading_of(wanted: &[(String, String)], title: &str, artist: &str) -> bool {
    let (theirs_title, theirs_artist) = (recording_title(title), plain_words(artist));
    !theirs_artist.is_empty()
        && wanted.iter().any(|(t, a)| {
            theirs_title == *t
                && (theirs_artist.contains(a.as_str()) || a.contains(theirs_artist.as_str()))
        })
}

/// Whether two listings are the same recording (see [`is_reading_of`]), read either way round.
#[must_use]
pub fn same_recording(a: (&str, &str), b: (&str, &str)) -> bool {
    is_reading_of(&readings(a.0, a.1), b.0, b.1) || is_reading_of(&readings(b.0, b.1), a.0, a.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_of_a_song_is_the_same_recording_and_a_live_one_is_not() {
        let song = ("A Thousand Miles", "Vanessa Carlton");
        assert!(same_recording(
            song,
            ("A Thousand Miles (Official Video)", "Vanessa Carlton")
        ));
        assert!(same_recording(
            song,
            (
                "a thousand miles [HD]",
                "VanessaCarltonVEVO Vanessa Carlton"
            )
        ));
        assert!(same_recording(
            song,
            (
                "Vanessa Carlton - A Thousand Miles (Lyrics)",
                "Some Channel"
            )
        ));
        assert!(!same_recording(
            song,
            ("A Thousand Miles (Live at Paste)", "Vanessa Carlton")
        ));
        assert!(!same_recording(song, ("A Thousand Miles", "Someone Else")));
        assert!(!same_recording(
            ("Intro", "Unknown artist"),
            ("Intro", "Unknown artist")
        ));
    }

    #[test]
    fn a_featuring_note_and_a_shared_credit_still_match() {
        assert!(same_recording(
            ("One Kiss", "Calvin Harris & Dua Lipa"),
            ("One Kiss (feat. Dua Lipa)", "Calvin Harris")
        ));
    }
}
