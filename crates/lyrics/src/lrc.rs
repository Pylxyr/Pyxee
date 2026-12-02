use crate::{Line, Word};

/// Parses LRC text. Understands `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]` and `[m:ss:xx]`, several timestamps in front
/// of one line, the `[offset:±ms]` tag (positive = lyrics come earlier, per the LRC convention), and ignores other
/// tags (`[ar:..]`, `[ti:..]`). Enhanced per-word `<mm:ss.xx>` marks are removed from the text and, on a line with
/// one timestamp and at least two timed words, kept as `Line::words`. The result is sorted by time.
#[must_use]
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut offset: i64 = 0;
    let mut out: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim_start_matches('\u{feff}').trim();
        let mut stamps: Vec<u64> = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            if let Some(ms) = timestamp_ms(tag) {
                stamps.push(ms);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse().unwrap_or(0);
            } else if !is_tag(tag) {
                break; // "[Chorus]" style text, not a tag: it belongs to the line
            }
            rest = stripped[end + 1..].trim_start();
        }
        if stamps.is_empty() {
            continue;
        }
        let several = stamps.len() > 1;
        for ms in stamps {
            // Saturating: the text comes from a web service, and a huge timestamp or offset must not wrap around.
            let t = i64::try_from(ms)
                .unwrap_or(i64::MAX)
                .saturating_sub(offset)
                .max(0) as u64;
            // Word times belong to one place in the song: a line repeated by several stamps keeps its text only.
            let (text, words) = split_words(rest, t, offset);
            out.push(Line {
                time_ms: t,
                text,
                words: if several { Vec::new() } else { words },
            });
        }
    }
    out.sort_by_key(|l| l.time_ms); // stable: equal times keep file order
    out
}

fn is_tag(tag: &str) -> bool {
    matches!(tag.split_once(':'), Some((k, _)) if k.len() <= 8 && k.chars().all(|c| c.is_ascii_alphabetic()))
}

/// `mm:ss`, `mm:ss.f`, `mm:ss.ff`, `mm:ss.fff` or `mm:ss:ff` (minutes may exceed 59).
fn timestamp_ms(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok().filter(|_| !min.trim().is_empty())?;
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    let sec: u64 = sec.trim().parse().ok().filter(|s| *s < 60)?;
    let frac_ms = match frac {
        None => 0,
        Some(f) => {
            if f.is_empty() || f.len() > 3 || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n: u64 = f.parse().ok()?;
            match f.len() {
                1 => n * 100,
                2 => n * 10,
                _ => n,
            }
        }
    };
    // Checked: a timestamp too large to be a time is not a timestamp (it is then treated as text, like any other tag).
    min.checked_mul(60_000)?.checked_add(sec * 1000 + frac_ms)
}

/// Lyrics from the text of a lyrics file: timed lines when it has timestamps, else the words alone, else nothing.
#[must_use]
pub fn from_text(text: &str) -> crate::Lyrics {
    let lines = parse_lrc(text);
    if !lines.is_empty() {
        return crate::Lyrics::Synced(lines);
    }
    let plain = text.trim();
    if plain.is_empty() {
        crate::Lyrics::None
    } else {
        crate::Lyrics::Plain(plain.to_string())
    }
}

/// The most words one line may be split into (more is not a song line; its words are then not timed).
const MAX_WORDS: usize = 256;

/// Squeezes runs of whitespace to one space, keeping whether there was any at the start and at the end.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

/// Splits the text of a lyric line at its enhanced-LRC word marks (`<00:12.34>`). Gives the line's text without the
/// marks and, when at least two words carry a time and the times never go backwards, the words with their times
/// (`line_ms` for text before the first mark). `offset` is the `[offset:]` tag, applied as for line times.
fn split_words(s: &str, line_ms: u64, offset: i64) -> (String, Vec<Word>) {
    let mut segments: Vec<(Option<u64>, String)> = vec![(None, String::new())];
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '<' {
            if let Some((_, t)) = segments.last_mut() {
                t.push(c);
            }
            continue;
        }
        let mut mark = String::new();
        let mut closed = false;
        for n in chars.by_ref() {
            if n == '>' {
                closed = true;
                break;
            }
            mark.push(n);
        }
        if closed && let Some(ms) = timestamp_ms(&mark) {
            segments.push((Some(ms), String::new()));
            continue;
        }
        if let Some((_, t)) = segments.last_mut() {
            t.push('<');
            t.push_str(&mark);
            if closed {
                t.push('>');
            }
        }
    }
    let text = tidy(&segments.iter().map(|(_, t)| t.as_str()).collect::<String>())
        .trim()
        .to_string();
    if segments.len() < 2 {
        return (text, Vec::new());
    }
    let shifted = |ms: u64| {
        i64::try_from(ms)
            .unwrap_or(i64::MAX)
            .saturating_sub(offset)
            .max(0) as u64
    };
    let mut words: Vec<Word> = Vec::new();
    for (at, raw) in &segments {
        let piece = tidy(raw);
        if piece.trim().is_empty() {
            // Only spaces: they belong to the word before.
            if !piece.is_empty()
                && let Some(last) = words.last_mut()
                && !last.text.ends_with(' ')
            {
                last.text.push(' ');
            }
            continue;
        }
        let piece = match words.last() {
            Some(prev) if prev.text.ends_with(' ') => piece.trim_start().to_string(),
            _ => piece,
        };
        words.push(Word {
            time_ms: at.map_or(line_ms, shifted),
            text: piece,
        });
    }
    if let Some(first) = words.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = words.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    let ordered = words.windows(2).all(|w| w[0].time_ms <= w[1].time_ms);
    if words.len() < 2 || words.len() > MAX_WORDS || !ordered {
        return (text, Vec::new());
    }
    (text, words)
}

/// Index of the word being sung in `line` at `pos_ms` (the last one that has started); `None` before the first word or
/// when the line has no word timing.
#[must_use]
pub fn current_word(line: &Line, pos_ms: u64) -> Option<usize> {
    line.words
        .partition_point(|w| w.time_ms <= pos_ms)
        .checked_sub(1)
}

/// Index of the line being sung at `pos_ms`: the last line whose time has passed; `None` before the first line.
#[must_use]
pub fn current_index(lines: &[Line], pos_ms: u64) -> Option<usize> {
    lines
        .partition_point(|l| l.time_ms <= pos_ms)
        .checked_sub(1)
}

/// A title as lyric services want it: no "(Official Video)", "[Lyrics]", "(feat. X)" or trailing " - Topic".
#[must_use]
pub fn clean_title(title: &str) -> String {
    // Whole words, so "(Happy Birthday)" is not taken for "HD" nor "(Defeat)" for "feat".
    let is_noise = |inner: &str| {
        inner.split(|c: char| !c.is_alphanumeric()).any(|word| {
            matches!(
                word,
                "video" | "audio" | "hd" | "4k" | "feat" | "ft" | "featuring" | "with"
            ) || ["official", "lyric", "visuali", "remaster"]
                .iter()
                .any(|stem| word.starts_with(stem))
        })
    };
    let mut s = title.trim().to_string();
    // Drop bracketed noise, but keep brackets that carry the name ("(Interlude)" stays).
    while let Some(open) = s.rfind(['(', '[']) {
        let close = if s[open..].starts_with('(') { ')' } else { ']' };
        let Some(end_rel) = s[open..].find(close) else {
            break;
        };
        let inner = s[open + 1..open + end_rel].to_lowercase();
        if end_rel + open + 1 == s.len() && is_noise(&inner) {
            s.truncate(open);
            s = s.trim_end().to_string();
        } else {
            break;
        }
    }
    s = s.trim_end_matches(" - Topic").trim().to_string();
    s
}

/// The first artist of "A, B" / "A & B" / "A feat. B", without " - Topic" and " VEVO".
pub fn clean_artist(artist: &str) -> String {
    let a = artist.trim().trim_end_matches(" - Topic");
    let a = a.strip_suffix("VEVO").map_or(a, str::trim_end);
    // ASCII-only: the separators are ASCII, and this keeps every byte offset valid for `a` too.
    let lower = a.to_ascii_lowercase();
    let cut = [", ", " & ", " feat. ", " feat ", " ft. ", " x ", " and "]
        .iter()
        .filter_map(|sep| lower.find(sep))
        .min()
        .unwrap_or(a.len());
    a[..cut].trim().to_string()
}

#[cfg(test)]
mod hostile_input {
    use super::*;

    #[test]
    fn absurd_minutes_do_not_overflow() {
        let lines =
            parse_lrc("[99999999999999999999:00.00]x\n[307445734561825861:00.00]y\n[00:01.00]ok");
        assert!(lines.iter().any(|l| l.text == "ok"));
    }

    #[test]
    fn an_extreme_offset_does_not_overflow() {
        let lines = parse_lrc(
            "[offset:-9223372036854775808]\n[00:01.00]a\n[offset:9223372036854775807]\n[00:02.00]b",
        );
        assert_eq!(lines.len(), 2);
    }
}
