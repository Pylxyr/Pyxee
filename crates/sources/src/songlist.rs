//! Song lists from other places: a `.csv` export of a playlist (the columns of Exportify and of the converters that
//! write the same ones), an `.m3u` / `.m3u8` list, or a plain text list with one `Artist - Title` per line. [`parse`]
//! turns the text into the songs it names; it never fails, a text that names none gives an empty list. [`best_match`]
//! picks, among the songs a search answered, the one that is the listed song, or none when no result is clearly it:
//! a wrong song in a playlist is worse than a missing one.
//!
//! Nothing here touches the network or the disk: the text comes in, the songs go out.

use crate::TrackInfo;

/// The most songs one list is read for (the rest are counted in [`SongList::cut`]): every song is one search.
pub const MAX_LISTED: usize = 500;
/// The longest title or artist kept.
const MAX_TEXT: usize = 200;

/// One song a list names, before it is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub title: String,
    /// Empty when the list gives none.
    pub artist: String,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SongList {
    /// A name the file gives itself (an M3U `#PLAYLIST:` line).
    pub name: Option<String>,
    pub songs: Vec<Listed>,
    /// Songs after the first [`MAX_LISTED`], not kept.
    pub cut: usize,
}

/// Reads the songs a text names, in order, each song once.
#[must_use]
pub fn parse(text: &str) -> SongList {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().map(str::trim).find(|l| !l.is_empty());
    let mut list = if first.is_some_and(|l| l.starts_with("#EXTM3U"))
        || text.lines().any(|l| l.trim_start().starts_with("#EXTINF"))
    {
        parse_m3u(text)
    } else if let Some(list) = parse_csv(text) {
        list
    } else {
        parse_lines(text)
    };
    let mut seen = std::collections::HashSet::new();
    list.songs
        .retain(|s| seen.insert((norm_full(&s.artist), norm_full(&s.title))));
    if list.songs.len() > MAX_LISTED {
        list.cut = list.songs.len() - MAX_LISTED;
        list.songs.truncate(MAX_LISTED);
    }
    list
}

fn clean(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TEXT)
        .collect()
}

/// `Artist - Title`, the way lists write a song on one line (a plain hyphen, an en dash or an em dash around spaces).
fn split_artist_title(line: &str) -> (String, String) {
    let line = clean(line);
    for sep in [" - ", " \u{2013} ", " \u{2014} "] {
        if let Some((artist, title)) = line.split_once(sep)
            && !artist.trim().is_empty()
            && !title.trim().is_empty()
        {
            return (artist.trim().to_string(), title.trim().to_string());
        }
    }
    (String::new(), line)
}

/// A line of a numbered list without its number: `12. ` and `12) `.
fn without_number(line: &str) -> &str {
    let t = line.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if (1..=4).contains(&digits)
        && let Some(rest) = t[digits..]
            .strip_prefix(". ")
            .or_else(|| t[digits..].strip_prefix(") "))
    {
        return rest;
    }
    line
}

fn parse_lines(text: &str) -> SongList {
    let songs = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
        .map(|l| split_artist_title(without_number(l)))
        .filter(|(_, title)| !title.is_empty())
        .map(|(artist, title)| Listed {
            title,
            artist,
            duration_ms: None,
        })
        .collect();
    SongList {
        songs,
        ..SongList::default()
    }
}

/// The name of a file without its folders and its extension: what an M3U line without a description is called.
fn file_stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if (1..=5).contains(&ext.len()) && !stem.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

fn parse_m3u(text: &str) -> SongList {
    let mut list = SongList::default();
    // What the `#EXTINF` line before an entry says: its length in seconds and `Artist - Title`.
    let mut pending: Option<(Option<u64>, String)> = None;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (len, display) = rest.split_once(',').unwrap_or((rest, ""));
            let secs = len
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<i64>().ok())
                .filter(|n| *n > 0)
                .and_then(|n| u64::try_from(n).ok());
            pending = Some((secs.map(|s| s * 1000), display.trim().to_string()));
        } else if let Some(name) = line.strip_prefix("#PLAYLIST:") {
            let name = clean(name);
            if !name.is_empty() {
                list.name = Some(name);
            }
        } else if line.starts_with('#') {
            // Other tags (`#EXTM3U`, `#EXTALB`, ...) say nothing about a song.
        } else {
            let (duration_ms, display) = pending.take().unwrap_or((None, String::new()));
            let named = if display.is_empty() {
                file_stem(line)
            } else {
                display
            };
            let (artist, title) = split_artist_title(&named);
            if !title.is_empty() {
                list.songs.push(Listed {
                    title,
                    artist,
                    duration_ms,
                });
            }
        }
    }
    list
}

/// The records of a delimited text: quotes hold the delimiter and line breaks, `""` is a quote.
fn records(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            if row.iter().any(|f| !f.trim().is_empty()) {
                out.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            field.push(c);
        }
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        out.push(row);
    }
    out
}

/// The delimiter of a CSV header line: the one that occurs most, `None` when none does.
fn delimiter(header: &str) -> Option<char> {
    let mut best = None;
    let mut most = 0;
    for d in [',', ';', '\t'] {
        let n = header.matches(d).count();
        if n > most {
            most = n;
            best = Some(d);
        }
    }
    best
}

fn column(header: &[String], names: &[&str]) -> Option<usize> {
    names.iter().find_map(|n| {
        header.iter().position(|h| {
            h.trim()
                .trim_start_matches('\u{feff}')
                .eq_ignore_ascii_case(n)
        })
    })
}

/// `3:45`, `1:02:03` or seconds, as milliseconds.
fn clock_ms(text: &str) -> Option<u64> {
    let mut total = 0u64;
    for part in text.trim().split(':') {
        total = total
            .checked_mul(60)?
            .checked_add(part.trim().parse().ok()?)?;
    }
    total.checked_mul(1000)
}

fn parse_csv(text: &str) -> Option<SongList> {
    let head = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let delim = delimiter(head)?;
    let rows = records(text, delim);
    let header = rows.first()?;
    let title_col = column(
        header,
        &[
            "track name",
            "track_name",
            "trackname",
            "track",
            "song name",
            "song",
            "title",
            "name",
        ],
    )?;
    let artist_col = column(
        header,
        &[
            "artist name(s)",
            "artist name",
            "artist names",
            "artist_name",
            "artist",
            "artists",
        ],
    );
    let ms_col = column(header, &["duration (ms)", "duration_ms", "duration ms"]);
    let clock_col = column(header, &["duration", "length", "time"]);
    let songs = rows
        .iter()
        .skip(1)
        .filter_map(|row| {
            let title = clean(row.get(title_col)?);
            if title.is_empty() {
                return None;
            }
            // Exportify writes several artists in one cell, separated by `;`: the first is the artist.
            let artist = artist_col
                .and_then(|c| row.get(c))
                .map_or_else(String::new, |a| clean(a.split(';').next().unwrap_or("")));
            let duration_ms = ms_col
                .and_then(|c| row.get(c))
                .and_then(|v| v.trim().parse::<u64>().ok())
                .or_else(|| clock_col.and_then(|c| row.get(c)).and_then(|v| clock_ms(v)))
                .filter(|ms| *ms > 0);
            Some(Listed {
                title,
                artist,
                duration_ms,
            })
        })
        .collect();
    Some(SongList {
        songs,
        ..SongList::default()
    })
}

// ---- matching

/// A letter without its accent, for the Latin letters lists carry; other characters as they are.
fn fold(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        'ł' => "l",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => return None,
    })
}

fn squash(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if let Some(f) = fold(c) {
            out.push_str(f);
        } else if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// Lower case, accents folded, punctuation gone, words kept: what two spellings of a name are compared by.
fn norm_full(text: &str) -> String {
    squash(text)
}

/// The same without what is in brackets (`(feat. X)`, `[Remastered 2011]`): the part of a title that names the song.
/// A title that is only brackets keeps them.
fn norm_core(text: &str) -> String {
    let mut depth = 0u32;
    let mut kept = String::new();
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => kept.push(c),
            _ => {}
        }
    }
    let core = squash(&kept);
    if core.is_empty() { squash(text) } else { core }
}

/// Words that make a result another recording of the song unless the list asks for it.
const OTHER_VERSIONS: [&str; 8] = [
    "karaoke",
    "instrumental",
    "cover",
    "live",
    "nightcore",
    "slowed",
    "8d",
    "sped",
];

fn has_word(norm: &str, word: &str) -> bool {
    norm.split(' ').any(|w| w == word)
}

/// How well `result` is the `wanted` song: `None` when it is not (another title, another artist), else a score to
/// rank by (the same title, the artist, and a length that fits all add to it).
fn score(wanted: &Listed, result: &TrackInfo) -> Option<i32> {
    let (want_core, got_core) = (norm_core(&wanted.title), norm_core(&result.title));
    let (want_full, got_full) = (norm_full(&wanted.title), norm_full(&result.title));
    let same = want_core == got_core || want_full == got_full;
    let mut points = if same {
        4
    } else if want_core.len() >= 3
        && got_core.len() >= 3
        && (got_core.contains(&want_core) || want_core.contains(&got_core))
    {
        2
    } else {
        return None;
    };
    let want_artist = norm_full(&wanted.artist);
    if want_artist.is_empty() {
        // Without an artist only the same title is trusted.
        if !same {
            return None;
        }
    } else {
        let got_artist = norm_full(&result.artist);
        // A one-letter name only fits itself (`contains` would find it in every artist).
        let fits = got_artist == want_artist
            || (want_artist.len() >= 2
                && got_artist.len() >= 2
                && (got_artist.contains(&want_artist) || want_artist.contains(&got_artist)));
        if !fits {
            return None;
        }
        points += 3;
    }
    if let (Some(want), Some(got)) = (wanted.duration_ms, result.duration_ms) {
        let off = want.abs_diff(got);
        if off > 20_000 {
            return None;
        }
        points += if off <= 3_000 {
            2
        } else {
            i32::from(off <= 10_000)
        };
    }
    let asked = norm_full(&format!("{} {}", wanted.title, wanted.artist));
    for word in OTHER_VERSIONS {
        if has_word(&got_full, word) && !has_word(&asked, word) {
            points -= 3;
        }
    }
    Some(points)
}

/// The search that finds a listed song: its artist and its title.
#[must_use]
pub fn query(song: &Listed) -> String {
    if song.artist.is_empty() {
        song.title.clone()
    } else {
        format!("{} {}", song.artist, song.title)
    }
}

/// The result that is the listed song, or `None` when no result clearly is. The best score wins; among equals the
/// one the search ranked first.
#[must_use]
pub fn best_match<'a>(song: &Listed, results: &'a [TrackInfo]) -> Option<&'a TrackInfo> {
    let mut best: Option<(i32, &TrackInfo)> = None;
    for r in results {
        if let Some(s) = score(song, r) {
            // A song that only fits as a different recording (negative score) is not taken.
            if s > 0 && best.is_none_or(|(b, _)| s > b) {
                best = Some((s, r));
            }
        }
    }
    best.map(|(_, r)| r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    fn listed(artist: &str, title: &str, ms: Option<u64>) -> Listed {
        Listed {
            title: title.into(),
            artist: artist.into(),
            duration_ms: ms,
        }
    }

    fn result(key: &str, artist: &str, title: &str, ms: Option<u64>) -> TrackInfo {
        TrackInfo {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            duration_ms: ms,
            thumbnail: None,
            album: None,
        }
    }

    #[test]
    fn an_exportify_csv_gives_title_first_artist_and_length() {
        let csv = "\u{feff}\"Track URI\",\"Track Name\",\"Artist Name(s)\",\"Album Name\",\"Duration (ms)\"\r\n\
            \"spotify:track:1\",\"Neon Harbor\",\"Lowtide;Night Shift\",\"Dusk\",\"225000\"\r\n\
            \"spotify:track:2\",\"Say \"\"Hi\"\", Go\",\"Paper Planes\",\"x\",\"\"\r\n\
            \"spotify:track:3\",\"\",\"Nobody\",\"x\",\"1\"\r\n";
        let list = parse(csv);
        assert_eq!(
            list.songs,
            vec![
                listed("Lowtide", "Neon Harbor", Some(225_000)),
                listed("Paper Planes", "Say \"Hi\", Go", None),
            ]
        );
        assert_eq!(list.cut, 0);
    }

    #[test]
    fn other_csv_headers_and_delimiters_are_read_too() {
        let tune = "Track name,Artist name,Album,Playlist name,Type,ISRC\nNeon Harbor,Lowtide,Dusk,Mix,Favorite,X1\n";
        assert_eq!(
            parse(tune).songs,
            vec![listed("Lowtide", "Neon Harbor", None)]
        );
        let semi = "title;artist;duration\nNeon Harbor;Lowtide;3:45\nPaper Planes;;200\n";
        assert_eq!(
            parse(semi).songs,
            vec![
                listed("Lowtide", "Neon Harbor", Some(225_000)),
                listed("", "Paper Planes", Some(200_000)),
            ]
        );
    }

    #[test]
    fn a_text_with_commas_but_no_title_column_is_a_plain_list() {
        let list = parse("Lowtide - Neon, Harbor\nPaper Planes\n");
        assert_eq!(
            list.songs,
            vec![
                listed("Lowtide", "Neon, Harbor", None),
                listed("", "Paper Planes", None)
            ]
        );
    }

    #[test]
    fn a_plain_list_takes_artist_dash_title_and_skips_numbers_and_comments() {
        let text = "# my list\n1. Lowtide - Neon Harbor\n2) Night Shift \u{2013} Dusk\n\n// x\nJust A Title\nlowtide - neon harbor\n";
        let list = parse(text);
        assert_eq!(
            list.songs,
            vec![
                listed("Lowtide", "Neon Harbor", None),
                listed("Night Shift", "Dusk", None),
                listed("", "Just A Title", None),
            ],
            "the repeated song is kept once"
        );
        assert_eq!(parse("").songs, vec![]);
        assert_eq!(parse("\n\n").songs, vec![]);
    }

    #[test]
    fn an_m3u_uses_its_descriptions_lengths_and_name_and_falls_back_to_file_names() {
        let m3u = "#EXTM3U\n#PLAYLIST:Road trip\n#EXTINF:225,Lowtide - Neon Harbor\nC:\\Music\\a.mp3\n#EXTALB:x\n\
            /home/me/Night Shift - Dusk.flac\n#EXTINF:-1,Paper Planes\nhttps://example.com/x\n";
        let list = parse(m3u);
        assert_eq!(list.name.as_deref(), Some("Road trip"));
        assert_eq!(
            list.songs,
            vec![
                listed("Lowtide", "Neon Harbor", Some(225_000)),
                listed("Night Shift", "Dusk", None),
                listed("", "Paper Planes", None),
            ]
        );
    }

    #[test]
    fn only_the_first_songs_are_kept_and_the_rest_counted() {
        let mut text = String::new();
        for i in 0..MAX_LISTED + 7 {
            writeln!(text, "Artist {i} - Title {i}").unwrap();
        }
        let list = parse(&text);
        assert_eq!(list.songs.len(), MAX_LISTED);
        assert_eq!(list.cut, 7);
    }

    #[test]
    fn control_characters_and_huge_text_are_cleaned() {
        let text = format!("A\u{0}rtist - {}\n", "x".repeat(1000));
        let s = &parse(&text).songs[0];
        assert_eq!(s.artist, "A rtist");
        // The line is cut as a whole, so the artist and the dash come out of the title's share.
        assert_eq!(s.title.chars().count(), MAX_TEXT - "A rtist - ".len());
    }

    #[test]
    fn the_search_is_the_artist_and_the_title() {
        assert_eq!(
            query(&listed("Lowtide", "Neon Harbor", None)),
            "Lowtide Neon Harbor"
        );
        assert_eq!(query(&listed("", "Neon Harbor", None)), "Neon Harbor");
    }

    #[test]
    fn the_same_song_wins_over_a_better_ranked_other_one() {
        let want = listed("Lowtide", "Neon Harbor", Some(225_000));
        let results = [
            result("yt:other", "Someone Else", "Neon Harbor", Some(225_000)),
            result(
                "yt:karaoke",
                "Lowtide",
                "Neon Harbor (Karaoke)",
                Some(225_000),
            ),
            result(
                "yt:right",
                "Lowtide",
                "Neon Harbor (Remastered 2011)",
                Some(226_000),
            ),
        ];
        assert_eq!(best_match(&want, &results).unwrap().key, "yt:right");
    }

    #[test]
    fn accents_punctuation_and_featuring_do_not_matter_but_the_artist_does() {
        let want = listed("Beyonc\u{e9}", "Halo", None);
        let results = [result("yt:a", "Beyonce", "Halo (feat. X)", None)];
        assert_eq!(best_match(&want, &results).unwrap().key, "yt:a");
        let wrong = [result("yt:b", "Another Band", "Halo", None)];
        assert!(best_match(&want, &wrong).is_none());
    }

    #[test]
    fn no_artist_needs_the_same_title_and_a_far_off_length_is_refused() {
        let bare = listed("", "Neon Harbor", None);
        assert!(best_match(&bare, &[result("yt:a", "X", "Neon Harbor Nights", None)]).is_none());
        assert_eq!(
            best_match(&bare, &[result("yt:a", "X", "Neon Harbor", None)])
                .unwrap()
                .key,
            "yt:a"
        );
        let timed = listed("Lowtide", "Neon Harbor", Some(225_000));
        let long = [result("yt:long", "Lowtide", "Neon Harbor", Some(600_000))];
        assert!(best_match(&timed, &long).is_none());
    }

    #[test]
    fn a_nearer_length_breaks_a_tie_and_the_first_result_wins_an_exact_one() {
        let want = listed("Lowtide", "Neon Harbor", Some(225_000));
        let results = [
            result("yt:far", "Lowtide", "Neon Harbor", Some(236_000)),
            result("yt:near", "Lowtide", "Neon Harbor", Some(225_500)),
            result("yt:near2", "Lowtide", "Neon Harbor", Some(225_500)),
        ];
        assert_eq!(best_match(&want, &results).unwrap().key, "yt:near");
        assert!(best_match(&want, &[]).is_none());
    }

    #[test]
    fn a_title_that_is_only_brackets_still_matches_itself() {
        let want = listed("Band", "(Untitled)", None);
        assert_eq!(
            best_match(&want, &[result("yt:a", "Band", "(Untitled)", None)])
                .unwrap()
                .key,
            "yt:a"
        );
    }
}
