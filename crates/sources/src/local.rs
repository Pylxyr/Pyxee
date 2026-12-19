//! Local files: `file:<path>` keys. This resolves a file for playback, and finds the songs of the folders the listener
//! chose (`scan`) with the title, artist, album and length their tags give. On Android the "path" can be a
//! `content://` address (a song of the media store, a document the listener picked): everything here reads files
//! through `content::open`, so those work the same (see `crate::content`).

use crate::content::{self, is_content};
use crate::{
    MusicSource, SearchFilter, SearchItem, SourceError, StreamInfo, StreamMeta, TrackInfo,
    UNKNOWN_ARTIST,
};
use lofty::config::ParseOptions;
use lofty::prelude::*;
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The file extensions the built-in decoder plays (see `scripts/build-ffmpeg.sh`: its demuxers and decoders).
pub const EXTENSIONS: [&str; 12] = [
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "wav", "aif", "aiff", "mka",
];

/// Folders are searched this deep; a deeper tree is more likely a loop of junctions than a music collection.
const MAX_DEPTH: usize = 24;

/// Which tags a read takes. A song saved by a scan that took fewer is read again, once, by the next scan, though its
/// file did not change: 1 added the album artist, track and disc numbers and the year (for the Albums view).
pub const TAGS_READ: u8 = 1;

/// A song of the on-disk library: what its tags said when the file was last read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalTrack {
    /// The absolute path of the file.
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album's artist when the tags name one (a compilation's "Various Artists", a featured artist's album).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    /// Where the song is on its album: track number, and disc for a set of several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_no: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<u32>,
    /// The year of release (of the tag's date).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    pub duration_ms: Option<u64>,
    /// The file's modified time (seconds since 1970) and size when it was read: it is read again only when one changed.
    pub modified: u64,
    pub size: u64,
    /// [`TAGS_READ`] as it was when the file was read (0: before it was kept).
    #[serde(default)]
    pub tags: u8,
}

impl LocalTrack {
    #[must_use]
    pub fn key(&self) -> String {
        key_for(Path::new(&self.path))
    }

    #[must_use]
    pub fn to_info(&self) -> TrackInfo {
        TrackInfo {
            key: self.key(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            duration_ms: self.duration_ms,
            thumbnail: Some(cover_url(Path::new(&self.path), self.modified)),
            album: (!self.album.trim().is_empty()).then(|| crate::TrackAlbum {
                title: self.album.trim().to_string(),
                id: None,
            }),
        }
    }
}

/// Artist, then album, then title, ignoring case: how a music collection reads.
pub fn sort_tracks(tracks: &mut [LocalTrack]) {
    tracks.sort_by_cached_key(|t| {
        (
            t.artist.to_lowercase(),
            t.album.to_lowercase(),
            t.title.to_lowercase(),
            t.path.to_lowercase(),
        )
    });
}

/// The songs on an Android phone: those of its media store and the files the listener added from the document picker,
/// once each (a picked file that is also in the media store counts once, as the media store's), sorted like a
/// collection.
#[must_use]
pub fn merge_device_songs(store: Vec<LocalTrack>, picked: &[LocalTrack]) -> Vec<LocalTrack> {
    let mut all = store;
    let known: std::collections::HashSet<String> = all.iter().map(|t| t.path.clone()).collect();
    all.extend(picked.iter().filter(|t| !known.contains(&t.path)).cloned());
    sort_tracks(&mut all);
    all
}

/// Whether `path` names a song: a file the built-in decoder can play by its extension, or a `content://` address
/// (the media store and the picker only hand out audio for the app's songs; the decoder still checks what it reads).
#[must_use]
pub fn is_song(path: &Path) -> bool {
    is_content(path) || is_audio_file(path)
}

/// Whether the path names a file the built-in decoder can play, going by its extension.
#[must_use]
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// The most a lyrics file beside a song may hold (a real one is a few kilobytes).
const LYRICS_MAX_BYTES: u64 = 512 * 1024;

/// The text of a lyrics file kept beside the song: `Song.lrc` for `Song.flac` (the same name, `.lrc` for the
/// extension). `None` when `path` is not a song the player plays, when there is no such file, when it is too big or when
/// it is not valid UTF-8. Reads the file, so call it off the main thread.
#[must_use]
pub fn read_lyrics_file(path: &Path) -> Option<String> {
    if !path.is_absolute() || !is_audio_file(path) {
        return None;
    }
    let file = path.with_extension("lrc");
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > LYRICS_MAX_BYTES {
        return None;
    }
    let text = String::from_utf8(std::fs::read(&file).ok()?).ok()?;
    let text = text.trim_start_matches('\u{feff}').trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The name of the URL scheme the window loads a local song's cover from (the app answers it, see `read_cover`).
pub const COVER_SCHEME: &str = "pyxeecover";

/// The most a cover picture may weigh to be shown (a few MB is a large cover; more is not a cover).
const COVER_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// A picture file in a song's folder that counts as its cover, best name first. Compared in lower case.
const FOLDER_COVERS: [&str; 12] = [
    "cover.jpg",
    "cover.jpeg",
    "cover.png",
    "cover.webp",
    "folder.jpg",
    "folder.jpeg",
    "folder.png",
    "front.jpg",
    "front.jpeg",
    "front.png",
    "albumart.jpg",
    "albumart.png",
];

/// A cover picture: its bytes and its media type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

fn hex_encode(text: &str) -> String {
    use std::fmt::Write;
    text.bytes()
        .fold(String::with_capacity(text.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn hex_decode(hex: &str) -> Option<String> {
    if hex.is_empty() || hex.len() % 2 == 1 || !hex.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

/// The address the window loads the cover of the song at `path` from. It names the file in hex (nothing in it needs
/// escaping) and carries `version` (the file's modified time), so a song whose picture was changed is asked for again.
/// Windows' and Android's webviews serve a custom scheme from `http://<scheme>.localhost`, `WebKitGTK` from
/// `<scheme>://localhost`.
#[must_use]
pub fn cover_url(path: &Path, version: u64) -> String {
    let name = hex_encode(&path.display().to_string());
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{COVER_SCHEME}.localhost/{name}?v={version}")
    } else {
        format!("{COVER_SCHEME}://localhost/{name}?v={version}")
    }
}

/// Whether `url` is the address of a local cover (see `cover_url`), whichever form the webview uses.
#[must_use]
pub fn is_cover_url(url: &str) -> bool {
    cover_url_name(url).is_some()
}

fn cover_url_name(url: &str) -> Option<&str> {
    let rest = [
        format!("http://{COVER_SCHEME}.localhost/"),
        format!("https://{COVER_SCHEME}.localhost/"),
        format!("{COVER_SCHEME}://localhost/"),
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix.as_str()))?;
    rest.split(['?', '#']).next()
}

/// The song a cover address names, and only a song: the path must be a local (not network) absolute path to a file
/// the player plays by its extension. The webview can ask for any address, so nothing else is ever opened for it.
#[must_use]
pub fn cover_url_path(url: &str) -> Option<PathBuf> {
    let text = hex_decode(cover_url_name(url)?)?;
    crate::key::parse(&format!("file:{text}"))?;
    let path = PathBuf::from(text);
    ((path.is_absolute() && is_audio_file(&path)) || is_content(&path)).then_some(path)
}

/// The media type of a picture by its first bytes, for the formats a webview shows. `None` for anything else, so a
/// file that merely has a picture's name is never handed over.
fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A reader of the song's tags, for a path or a `content://` address alike.
fn probe(path: &Path) -> Option<Probe<std::io::BufReader<std::fs::File>>> {
    let file = content::open(path).ok()?;
    let probe = Probe::new(std::io::BufReader::new(file));
    // A path's extension says what the file is; a `content://` address has none, so its first bytes say it.
    if is_content(path) {
        probe.guess_file_type().ok()
    } else {
        Some(match lofty::file::FileType::from_path(path) {
            Some(kind) => probe.set_file_type(kind),
            None => probe.guess_file_type().ok()?,
        })
    }
}

/// The picture inside the file's tags: the front cover when it has one, else the first picture.
fn embedded_cover(path: &Path) -> Option<Cover> {
    let tagged = probe(path)?
        .options(ParseOptions::new().read_cover_art(true))
        .read()
        .ok()?;
    let pictures: Vec<&lofty::picture::Picture> = tagged
        .tags()
        .iter()
        .flat_map(lofty::tag::Tag::pictures)
        .filter(|p| p.data().len() as u64 <= COVER_MAX_BYTES)
        .collect();
    let picked = pictures
        .iter()
        .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
        .or_else(|| pictures.first())?;
    let mime = sniff_image(picked.data())?;
    Some(Cover {
        mime,
        bytes: picked.data().to_vec(),
    })
}

/// A picture beside the song that is named like a cover (`cover.jpg`, `folder.png`, ...), by the best name first. A
/// `content://` song has no folder to look in.
fn folder_cover(path: &Path) -> Option<Cover> {
    if is_content(path) {
        return None;
    }
    let names: Vec<(String, PathBuf)> = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.file_name().to_str()?.to_lowercase(), e.path())))
        .collect();
    for wanted in FOLDER_COVERS {
        let Some((_, file)) = names.iter().find(|(name, _)| name == wanted) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(file) else {
            continue;
        };
        if meta.len() > COVER_MAX_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(file) else {
            continue;
        };
        if let Some(mime) = sniff_image(&bytes) {
            return Some(Cover { mime, bytes });
        }
    }
    None
}

/// The cover of the song at `path`: the picture in its tags, else a cover picture in its folder. `None` when there is
/// neither, or when `path` is not a song the player plays. Reads the file, so call it off the main thread.
#[must_use]
pub fn read_cover(path: &Path) -> Option<Cover> {
    if !is_content(path) && (!path.is_absolute() || !is_audio_file(path) || !path.is_file()) {
        return None;
    }
    // A broken file must not take the app down: the parser's panic ends up as a song without a cover.
    std::panic::catch_unwind(|| embedded_cover(path))
        .ok()
        .flatten()
        .or_else(|| folder_cover(path))
}

#[derive(Default)]
struct Tags {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    track_no: Option<u32>,
    disc_no: Option<u32>,
    year: Option<u32>,
    duration_ms: Option<u64>,
}

fn clean(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// What the file's tags and properties say. `None` when it cannot be read as audio at all.
fn read_tags(path: &Path) -> Option<Tags> {
    // The pictures are skipped: they are most of a file's tag and nothing here shows them.
    let tagged = probe(path)?
        .options(ParseOptions::new().read_cover_art(false))
        .read()
        .ok()?;
    let duration = tagged.properties().duration().as_millis();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    Some(Tags {
        title: tag.and_then(|t| t.title().and_then(|s| clean(&s))),
        artist: tag.and_then(|t| {
            t.artist()
                .and_then(|s| clean(&s))
                .or_else(|| t.get_string(ItemKey::AlbumArtist).and_then(clean))
        }),
        album: tag.and_then(|t| t.album().and_then(|s| clean(&s))),
        album_artist: tag.and_then(|t| t.get_string(ItemKey::AlbumArtist).and_then(clean)),
        // 0 is how some taggers write "none".
        track_no: tag.and_then(Accessor::track).filter(|n| *n > 0),
        disc_no: tag.and_then(Accessor::disk).filter(|n| *n > 0),
        year: tag
            .and_then(Accessor::date)
            .map(|d| u32::from(d.year))
            .filter(|y| (1000..=9999).contains(y)),
        duration_ms: u64::try_from(duration).ok().filter(|ms| *ms > 0),
    })
}

/// `ReplayGain` 2 aims for -18 LUFS and `YouTube`'s reference is -14: a file at `ReplayGain`'s level is this much quieter than
/// a song at `YouTube`'s, which is the scale [`StreamMeta::loudness_db`] is on.
const REPLAYGAIN_BELOW_YOUTUBE_DB: f64 = 4.0;

/// The gain in a `ReplayGain` tag (`-6.54 dB`, `+1.2`), when it is a sensible number.
fn parse_replay_gain(text: &str) -> Option<f64> {
    let t = text.trim();
    let t = t
        .get(..t.len().checked_sub(2)?)
        .filter(|_| t.to_ascii_lowercase().ends_with("db"))
        .unwrap_or(t);
    let db: f64 = t.trim().parse().ok()?;
    (db.is_finite() && db.abs() <= 40.0).then_some(db)
}

/// How far above `YouTube`'s reference level the file is, from its `ReplayGain` track gain (the gain that brings it to
/// `ReplayGain`'s level, so its loudness is the opposite). `None` when the file has no such tag or cannot be read.
#[must_use]
pub fn loudness_db(path: &Path) -> Option<f64> {
    let tagged = std::panic::catch_unwind(|| {
        probe(path)?
            .options(ParseOptions::new().read_cover_art(false))
            .read()
            .ok()
    })
    .ok()
    .flatten()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let gain = parse_replay_gain(tag.get_string(ItemKey::ReplayGainTrackGain)?)?;
    Some(-gain - REPLAYGAIN_BELOW_YOUTUBE_DB)
}

/// A song from the file at `path`, whose modified time and size are `modified` and `size`. A file whose tags cannot be
/// read is still a song, titled from its name.
#[must_use]
pub fn read_track(path: &Path, modified: u64, size: u64) -> LocalTrack {
    let stem = path.file_stem().map_or_else(
        || "Unknown".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    read_track_named(path, &stem, modified, size)
}

/// Like [`read_track`], titled `name` when the tags give no title (a `content://` document's own name: its address
/// has none).
#[must_use]
pub fn read_track_named(path: &Path, name: &str, modified: u64, size: u64) -> LocalTrack {
    // A broken file must not take the scan down with it: the parser's panic ends up as a song without tags.
    let tags = std::panic::catch_unwind(|| read_tags(path)).ok().flatten();
    let stem = Path::new(name)
        .file_stem()
        .map_or_else(|| name.to_string(), |s| s.to_string_lossy().into_owned());
    let t = tags.unwrap_or_default();
    LocalTrack {
        path: path.display().to_string(),
        title: t.title.unwrap_or(stem),
        artist: t.artist.unwrap_or_else(|| UNKNOWN_ARTIST.to_string()),
        album: t.album.unwrap_or_default(),
        album_artist: t.album_artist.unwrap_or_default(),
        track_no: t.track_no,
        disc_no: t.disc_no,
        year: t.year,
        duration_ms: t.duration_ms,
        modified,
        size,
        tags: TAGS_READ,
    }
}

fn stamp(meta: &std::fs::Metadata) -> (u64, u64) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (modified, meta.len())
}

/// Folders that are never music and often huge or locked (Windows keeps one on every drive).
fn is_skipped_folder(name: &str) -> bool {
    name.starts_with('.')
        || name.eq_ignore_ascii_case("$RECYCLE.BIN")
        || name.eq_ignore_ascii_case("System Volume Information")
}

/// What a scan found, and what it could not look at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scan {
    pub tracks: Vec<LocalTrack>,
    /// Chosen folders that could not be listed: a drive that is not connected, a network location that is down, a
    /// folder that was renamed or deleted. The songs `previous` held under them are kept in `tracks`, so a drive that
    /// is only unplugged does not empty the library.
    pub unreachable: Vec<PathBuf>,
    /// How many songs of `previous` are no longer there, in the folders that could be listed.
    pub removed: usize,
}

/// The songs in `folders` and everything below them, read from their tags. A file that has not changed since
/// `previous` was made (same size and modified time) is not read again, so a rescan of a large collection takes a
/// moment. Links are not followed (a folder that links back to its parent would never end). A folder that cannot be
/// listed keeps the songs it held in `previous` (see `Scan::unreachable`) instead of losing them. `stop` is asked
/// between files; when it says so the scan ends and returns `None`.
pub fn scan_folders(
    folders: &[PathBuf],
    previous: &[LocalTrack],
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Scan> {
    let known: HashMap<&str, &LocalTrack> = previous.iter().map(|t| (t.path.as_str(), t)).collect();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut found: Vec<LocalTrack> = Vec::new();
    // New or changed files: their tags are read after the walk, several at a time.
    let mut to_read: Vec<(PathBuf, u64, u64)> = Vec::new();
    let mut unreachable: Vec<PathBuf> = Vec::new();
    // Folders that could not be listed: what `previous` held under them stays.
    let mut unlisted: Vec<PathBuf> = Vec::new();
    for root in folders {
        if !root.is_absolute() {
            continue;
        }
        let mut pending = vec![(root.clone(), 0usize)];
        while let Some((dir, depth)) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                if depth == 0 {
                    unreachable.push(dir.clone());
                }
                unlisted.push(dir);
                continue;
            };
            for entry in entries.flatten() {
                if stop() {
                    return None;
                }
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    let skipped = entry.file_name().to_str().is_some_and(is_skipped_folder);
                    if !skipped && depth < MAX_DEPTH {
                        pending.push((path, depth + 1));
                    }
                } else if kind.is_file() && is_audio_file(&path) && seen.insert(path.clone()) {
                    if crate::key::parse(&key_for(&path)).is_none() {
                        continue; // a network or device path: never touched
                    }
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    let (modified, size) = stamp(&meta);
                    let text = path.display().to_string();
                    match known.get(text.as_str()) {
                        Some(old)
                            if old.modified == modified
                                && old.size == size
                                && old.tags >= TAGS_READ =>
                        {
                            found.push((*old).clone());
                        }
                        _ => to_read.push((path, modified, size)),
                    }
                }
            }
        }
    }
    found.extend(read_all(&to_read, stop)?);
    if !unlisted.is_empty() {
        let have: HashSet<&str> = found.iter().map(|t| t.path.as_str()).collect();
        let kept: Vec<LocalTrack> = previous
            .iter()
            .filter(|t| !have.contains(t.path.as_str()))
            .filter(|t| unlisted.iter().any(|d| Path::new(&t.path).starts_with(d)))
            .cloned()
            .collect();
        found.extend(kept);
    }
    let now: HashSet<&str> = found.iter().map(|t| t.path.as_str()).collect();
    let removed = previous
        .iter()
        .filter(|t| !now.contains(t.path.as_str()))
        .count();
    sort_tracks(&mut found);
    Some(Scan {
        tracks: found,
        unreachable,
        removed,
    })
}

/// Reads the tags of `files` on a few threads: the first scan of a large collection opens every file, and a disk (an SSD
/// most of all) answers several requests at once faster than one after the other. `None` when `stop` said so.
fn read_all(
    files: &[(PathBuf, u64, u64)],
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<LocalTrack>> {
    const PER_THREAD_MIN: usize = 16;
    const THREADS_MAX: usize = 8;
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(THREADS_MAX)
        .min(files.len().div_ceil(PER_THREAD_MIN))
        .max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut read = Vec::new();
        loop {
            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some((path, modified, size)) = files.get(i) else {
                return Some(read);
            };
            if stop() {
                return None;
            }
            read.push(read_track(path, *modified, *size));
        }
    };
    if threads == 1 {
        return work();
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|n| {
                std::thread::Builder::new()
                    .name(format!("local-tags-{n}"))
                    .spawn_scoped(scope, work)
            })
            .collect();
        if workers.iter().all(Result::is_err) {
            return work();
        }
        let mut all = Vec::with_capacity(files.len());
        let mut stopped = false;
        for worker in workers {
            match worker {
                Ok(handle) => match handle.join() {
                    Ok(Some(read)) => all.extend(read),
                    // A panic is caught for each file (`read_track_named`), so a worker only ends early when stopped.
                    Ok(None) | Err(_) => stopped = true,
                },
                // No thread to be had: the files it would have taken are read by the others.
                Err(e) => log::warn!("local scan: one tag reader fewer ({e})"),
            }
        }
        (!stopped).then_some(all)
    })
}

/// `scan_folders` without the report: just the songs.
pub fn scan(
    folders: &[PathBuf],
    previous: &[LocalTrack],
    stop: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<LocalTrack>> {
    scan_folders(folders, previous, stop).map(|s| s.tracks)
}

/// Why the file at `path` cannot be opened because it is gone, in words for the listener (it follows "so it was
/// skipped:"). `None` when the file is there, or cannot be told to be gone (no permission, say).
#[must_use]
pub fn missing_reason(path: &Path) -> Option<String> {
    if is_content(path) {
        return match content::open(path).map_err(|e| e.kind()) {
            Err(std::io::ErrorKind::NotFound) => {
                Some("it is no longer on this phone (moved or deleted)".to_string())
            }
            // The listener took back the app's permission to the music, or to the picked document.
            Err(std::io::ErrorKind::PermissionDenied) => Some(
                "Pyxee is no longer allowed to open it (allow access to music, or add the file again)"
                    .to_string(),
            ),
            _ => None,
        };
    }
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    let folder = path.parent()?;
    Some(if folder.is_dir() {
        format!(
            "its file is no longer in {} (moved, renamed or deleted)",
            folder.display()
        )
    } else {
        format!(
            "its folder {} can't be found (is the drive or network location connected?)",
            folder.display()
        )
    })
}

#[derive(Default)]
pub struct LocalSource;

#[must_use]
pub fn key_for(path: &Path) -> String {
    crate::key::file(path)
}

/// A track entry for a local file, titled from its file name until tag reading arrives.
#[must_use]
pub fn track_for(path: &Path) -> TrackInfo {
    TrackInfo {
        key: key_for(path),
        title: path
            .file_stem()
            .map_or_else(|| "Unknown".into(), |s| s.to_string_lossy().into_owned()),
        artist: "Local file".into(),
        duration_ms: None,
        thumbnail: Some(cover_url(path, 0)),
        album: None,
    }
}

impl MusicSource for LocalSource {
    fn search(&self, _q: &str, _f: SearchFilter) -> Result<Vec<SearchItem>, SourceError> {
        Ok(Vec::new())
    }

    fn resolve_stream(&self, key: &str) -> Result<StreamInfo, SourceError> {
        let Some(crate::key::TrackKey::File(path)) = crate::key::parse(key) else {
            return Err(SourceError::Failed(format!("not a local key: {key}")));
        };
        if is_content(Path::new(path)) {
            return match content::open(Path::new(path)) {
                Ok(_) => Ok(StreamInfo {
                    url: path.to_string(),
                    // No extension to go by: the decoder reads the format from the first bytes.
                    ext: String::new(),
                    meta: StreamMeta {
                        loudness_db: loudness_db(Path::new(path)),
                        ..StreamMeta::default()
                    },
                    ..Default::default()
                }),
                Err(e) => Err(SourceError::Unavailable(format!(
                    "the song on this phone can't be opened: {}",
                    missing_reason(Path::new(path)).unwrap_or_else(|| e.to_string())
                ))),
            };
        }
        if !Path::new(path).is_absolute() {
            return Err(SourceError::Failed("not a local file path".into()));
        }
        if !Path::new(path).is_file() {
            let why = missing_reason(Path::new(path))
                .unwrap_or_else(|| "its file can't be opened".to_string());
            return Err(SourceError::Unavailable(format!(
                "the file {path} is missing: {why}"
            )));
        }
        let ext = Path::new(path)
            .extension()
            .map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
        Ok(StreamInfo {
            url: path.to_string(),
            ext,
            meta: StreamMeta {
                loudness_db: loudness_db(Path::new(path)),
                ..StreamMeta::default()
            },
            ..Default::default()
        })
    }

    fn related(&self, _key: &str, _count: usize) -> Result<Vec<TrackInfo>, SourceError> {
        Ok(Vec::new())
    }
    fn suggest(&self, _prefix: &str) -> Result<Vec<String>, SourceError> {
        Ok(Vec::new())
    }
    fn supported_filters(&self) -> Vec<SearchFilter> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_lyrics_file_beside_a_song_is_read_and_nothing_else_is() {
        use super::read_lyrics_file;
        let dir = std::env::temp_dir().join(format!("pyxee-lrc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Song.flac");
        assert_eq!(read_lyrics_file(&song), None, "no file yet");
        std::fs::write(dir.join("Song.lrc"), "\u{feff}[00:01.00]la\n").unwrap();
        assert_eq!(read_lyrics_file(&song).as_deref(), Some("[00:01.00]la"));
        // Only a song the player plays has lyrics here: another file's name never leads to a read.
        std::fs::write(dir.join("notes.lrc"), "[00:01.00]secret").unwrap();
        assert_eq!(read_lyrics_file(&dir.join("notes.txt")), None);
        assert_eq!(read_lyrics_file(&dir.join("notes.lrc")), None);
        assert_eq!(
            read_lyrics_file(Path::new("Song.flac")),
            None,
            "not an absolute path"
        );
        // Too big, not text, empty.
        std::fs::write(dir.join("Big.lrc"), vec![b'a'; 600 * 1024]).unwrap();
        assert_eq!(read_lyrics_file(&dir.join("Big.mp3")), None);
        std::fs::write(dir.join("Bin.lrc"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
        assert_eq!(read_lyrics_file(&dir.join("Bin.mp3")), None);
        std::fs::write(dir.join("Empty.lrc"), "  \n").unwrap();
        assert_eq!(read_lyrics_file(&dir.join("Empty.ogg")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn resolves_an_existing_file_and_reports_a_missing_one_clearly() {
        let dir = std::env::temp_dir().join(format!("pyxee-local-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Song One.FLAC");
        std::fs::write(&f, b"x").unwrap();
        let s = LocalSource.resolve_stream(&key_for(&f)).unwrap();
        assert_eq!(s.ext, "flac");
        assert_eq!(s.url, f.display().to_string());
        let err = LocalSource
            .resolve_stream(&key_for(&dir.join("gone.mp3")))
            .unwrap_err();
        assert!(matches!(err, SourceError::Unavailable(m) if m.contains("missing")));
        assert_eq!(track_for(&f).title, "Song One");
    }

    #[test]
    fn a_replay_gain_tag_is_read_in_the_forms_taggers_write_it() {
        for (text, db) in [
            ("-6.54 dB", -6.54),
            ("+1.20 dB", 1.2),
            ("-3", -3.0),
            ("  -0.5DB ", -0.5),
            ("2.00 db", 2.0),
        ] {
            assert_eq!(parse_replay_gain(text), Some(db), "{text}");
        }
        for bad in ["", "dB", "loud", "NaN dB", "inf", "99 dB", "-60 dB"] {
            assert_eq!(parse_replay_gain(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_file_with_a_replay_gain_tag_reports_how_loud_it_is_and_one_without_reports_nothing() {
        use lofty::tag::{Tag, TagType};
        let dir = scratch("replaygain");
        let plain = dir.join("plain.wav");
        std::fs::write(&plain, wav(1)).unwrap();
        assert_eq!(loudness_db(&plain), None);
        assert_eq!(loudness_db(&dir.join("gone.wav")), None);
        let tagged = dir.join("tagged.wav");
        std::fs::write(&tagged, wav(1)).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.00 dB".into());
        tag.save_to_path(&tagged, lofty::config::WriteOptions::default())
            .unwrap();
        // 6 dB louder than ReplayGain's level is 2 dB louder than YouTube's.
        assert_eq!(loudness_db(&tagged), Some(2.0));
        let s = LocalSource.resolve_stream(&key_for(&tagged)).unwrap();
        assert_eq!(s.meta.loudness_db, Some(2.0));
    }

    #[test]
    fn a_songs_place_on_its_album_is_read_from_its_tags() {
        use lofty::tag::{Tag, TagType};
        let dir = scratch("album-tags");
        let file = dir.join("track.wav");
        std::fs::write(&file, wav(1)).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::TrackTitle, "Song Two".into());
        tag.insert_text(ItemKey::TrackArtist, "Guest".into());
        tag.insert_text(ItemKey::AlbumTitle, "  Mixtape  ".into());
        tag.insert_text(ItemKey::AlbumArtist, "Various Artists".into());
        tag.set_track(2);
        tag.set_disk(1);
        tag.insert_text(ItemKey::RecordingDate, "2019-05-03".into());
        tag.save_to_path(&file, lofty::config::WriteOptions::default())
            .unwrap();
        let t = read_track(&file, 1, 2);
        assert_eq!(
            (
                t.album.as_str(),
                t.album_artist.as_str(),
                t.track_no,
                t.disc_no,
                t.year,
                t.tags
            ),
            (
                "Mixtape",
                "Various Artists",
                Some(2),
                Some(1),
                Some(2019),
                TAGS_READ
            )
        );
        let info = t.to_info();
        assert_eq!(
            info.album.map(|a| (a.title, a.id)),
            Some(("Mixtape".to_string(), None))
        );

        // No tags: no album, no place on one.
        let bare = dir.join("bare.wav");
        std::fs::write(&bare, wav(1)).unwrap();
        let t = read_track(&bare, 1, 2);
        assert_eq!(
            (t.album_artist.as_str(), t.track_no, t.disc_no, t.year),
            ("", None, None, None)
        );
        assert_eq!(t.to_info().album, None);
    }

    #[test]
    fn a_song_on_android_is_read_through_its_content_address_like_a_file() {
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{Tag, TagType};
        let dir = crate::content::testing::folder();
        let file = dir.join("phone.wav");
        std::fs::write(&file, wav(2)).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::TrackTitle, "On The Phone".into());
        tag.insert_text(ItemKey::TrackArtist, "Someone".into());
        tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.00 dB".into());
        let png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 9, 9];
        tag.push_picture(
            Picture::unchecked(png.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag.save_to_path(&file, lofty::config::WriteOptions::default())
            .unwrap();
        // A picture named like a cover beside the file is not the song's: a content address has no folder.
        std::fs::write(dir.join("cover.png"), &png[..8]).unwrap();

        let song = Path::new("content://test/phone.wav");
        let track = read_track_named(song, "phone.wav", 5, 6);
        assert_eq!(
            (track.title.as_str(), track.artist.as_str()),
            ("On The Phone", "Someone")
        );
        assert_eq!(track.path, "content://test/phone.wav");
        assert_eq!(track.duration_ms, Some(2_000));
        assert_eq!(loudness_db(song), Some(2.0));
        assert_eq!(read_cover(song).map(|c| c.bytes), Some(png));
        // The window asks for its cover by the same address.
        assert_eq!(cover_url_path(&cover_url(song, 5)).as_deref(), Some(song));
        let key = key_for(song);
        assert_eq!(key, "file:content://test/phone.wav");
        let s = LocalSource.resolve_stream(&key).unwrap();
        assert_eq!(
            (s.url.as_str(), s.ext.as_str()),
            (key.trim_start_matches("file:"), "")
        );
        assert_eq!(s.meta.loudness_db, Some(2.0));
        assert_eq!(missing_reason(song), None);
        // Untagged, it is titled from its document name.
        std::fs::write(dir.join("plain.wav"), wav(1)).unwrap();
        assert_eq!(
            read_track_named(Path::new("content://test/plain.wav"), "Demo take.wav", 0, 0).title,
            "Demo take"
        );
    }

    #[test]
    fn the_phones_songs_are_the_media_stores_and_the_picked_ones_once_each() {
        let song = |path: &str, artist: &str| LocalTrack {
            path: path.into(),
            title: "T".into(),
            artist: artist.into(),
            album: String::new(),
            duration_ms: None,
            modified: 0,
            size: 0,
            ..LocalTrack::default()
        };
        let store = vec![
            song("content://media/external/audio/media/2", "Zed"),
            song("content://media/external/audio/media/1", "Abba"),
        ];
        let picked = [
            song(
                "content://com.android.externalstorage.documents/document/a",
                "Mid",
            ),
            // Picked, and in the media store too: counted once.
            song("content://media/external/audio/media/1", "Abba"),
        ];
        let all = merge_device_songs(store, &picked);
        let artists: Vec<&str> = all.iter().map(|t| t.artist.as_str()).collect();
        assert_eq!(artists, ["Abba", "Mid", "Zed"]);
        assert_eq!(
            merge_device_songs(Vec::new(), &[]),
            Vec::<LocalTrack>::new()
        );
    }

    #[test]
    fn a_song_on_android_that_is_gone_or_no_longer_allowed_says_why() {
        crate::content::testing::folder();
        let gone = Path::new("content://test/deleted.mp3");
        assert!(missing_reason(gone).is_some_and(|m| m.contains("no longer on this phone")));
        let err = LocalSource.resolve_stream(&key_for(gone)).unwrap_err();
        assert!(
            matches!(err, SourceError::Unavailable(m) if m.contains("no longer on this phone"))
        );
        let refused = Path::new("content://test/denied/song.mp3");
        assert!(missing_reason(refused).is_some_and(|m| m.contains("no longer allowed")));
        let err = LocalSource.resolve_stream(&key_for(refused)).unwrap_err();
        assert!(matches!(err, SourceError::Unavailable(m) if m.contains("no longer allowed")));
        // Nothing can be read from them, and that is not a crash.
        assert_eq!(read_cover(gone), None);
        assert_eq!(loudness_db(refused), None);
        assert_eq!(read_track_named(gone, "deleted.mp3", 0, 0).title, "deleted");
    }

    fn wav(seconds: u32) -> Vec<u8> {
        let data_len = 8_000 * 2 * seconds;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&8_000u32.to_le_bytes());
        b.extend_from_slice(&16_000u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        b.resize(b.len() + data_len as usize, 0);
        b
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyxee-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn a_cover_address_names_the_song_in_hex_and_only_a_song_can_be_asked_for() {
        let song = Path::new(if cfg!(windows) {
            "C:\\Music\\Ünï cöde.flac"
        } else {
            "/music/Ünï cöde.flac"
        });
        let url = cover_url(song, 7);
        assert!(is_cover_url(&url), "{url}");
        assert!(url.ends_with("?v=7"), "{url}");
        assert_eq!(cover_url_path(&url).as_deref(), Some(song));
        // Not a song, not absolute, a network path, no name at all, not hex, or not ours: nothing is opened.
        for name in [
            hex_encode("/etc/passwd"),
            hex_encode("relative/song.mp3"),
            hex_encode("\\\\host\\share\\song.mp3"),
            hex_encode("//host/share/song.mp3"),
            String::new(),
            "zz".into(),
            "abc".into(),
        ] {
            let url = format!("{COVER_SCHEME}://localhost/{name}");
            assert_eq!(cover_url_path(&url), None, "{url}");
        }
        assert_eq!(cover_url_path("https://i.ytimg.com/vi/x/hq.jpg"), None);
        assert!(!is_cover_url("https://i.ytimg.com/vi/x/hq.jpg"));
    }

    #[test]
    fn a_cover_is_the_picture_in_the_tags_else_one_named_like_a_cover_in_the_folder() {
        let dir = scratch("cover");
        let song = dir.join("song.wav");
        std::fs::write(&song, wav(1)).unwrap();
        assert_eq!(read_cover(&song), None, "no picture anywhere");

        // A PNG header is enough for the picture to be recognised; a text file named cover.jpg is not a cover.
        std::fs::write(dir.join("cover.jpg"), b"not a picture").unwrap();
        assert_eq!(read_cover(&song), None);
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        std::fs::write(dir.join("Folder.PNG"), png).unwrap();
        let found = read_cover(&song).unwrap();
        assert_eq!(found.mime, "image/png");
        assert_eq!(found.bytes, png);

        // The better name wins.
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 9];
        std::fs::write(dir.join("cover.jpg"), jpg).unwrap();
        assert_eq!(read_cover(&song).unwrap().mime, "image/jpeg");

        // Only songs have covers.
        assert_eq!(read_cover(&dir.join("notes.txt")), None);
        assert_eq!(read_cover(Path::new("relative.wav")), None);
    }

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a"), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WAVEfmt "), None);
        assert_eq!(sniff_image(b"<svg>"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn a_scan_finds_the_audio_files_below_the_folders_and_nothing_else() {
        let dir = scratch("finds");
        std::fs::create_dir_all(dir.join("Artist/Album")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("Artist/Album/02 Second.WAV"), wav(1)).unwrap();
        std::fs::write(dir.join("Artist/01 First.wav"), wav(2)).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.join(".hidden/secret.wav"), wav(1)).unwrap();
        // Not audio at all, but named like it: still listed, titled from its name.
        std::fs::write(dir.join("broken.mp3"), b"not audio").unwrap();

        let found = scan(std::slice::from_ref(&dir), &[], &never).unwrap();
        let titles: Vec<&str> = found.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            titles,
            ["01 First", "02 Second", "broken"],
            "sorted, no .jpg, .txt or hidden folder"
        );
        let first = found.iter().find(|t| t.title == "01 First").unwrap();
        assert_eq!(first.artist, UNKNOWN_ARTIST);
        assert!(
            matches!(first.duration_ms, Some(1_990..=2_010)),
            "{:?}",
            first.duration_ms
        );
        assert!(
            found
                .iter()
                .find(|t| t.title == "broken")
                .unwrap()
                .duration_ms
                .is_none()
        );
        assert_eq!(
            first.key(),
            key_for(&dir.join("Artist").join("01 First.wav"))
        );
        assert_eq!(first.to_info().key, first.key());
    }

    #[test]
    fn a_rescan_reads_again_only_what_changed_and_a_file_in_two_folders_is_listed_once() {
        let dir = scratch("rescan");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let a = dir.join("a.wav");
        std::fs::write(&a, wav(1)).unwrap();
        let first = scan(&[dir.clone(), dir.join("sub"), dir.clone()], &[], &never).unwrap();
        assert_eq!(first.len(), 1);

        // Pretend what the scan remembered: a title that no tag gives. An unchanged file keeps it.
        let mut remembered = first.clone();
        remembered[0].title = "Remembered".into();
        let again = scan(std::slice::from_ref(&dir), &remembered, &never).unwrap();
        assert_eq!(
            again[0].title, "Remembered",
            "an unchanged file is not read again"
        );

        // A song kept by a scan that read fewer tags is read again once, though its file did not change.
        let mut older = remembered.clone();
        older[0].tags = TAGS_READ - 1;
        let upgraded = scan(std::slice::from_ref(&dir), &older, &never).unwrap();
        assert_eq!(
            (upgraded[0].title.as_str(), upgraded[0].tags),
            ("a", TAGS_READ)
        );

        // A file of another size is read again.
        std::fs::write(&a, wav(2)).unwrap();
        let changed = scan(std::slice::from_ref(&dir), &remembered, &never).unwrap();
        assert_eq!(changed[0].title, "a");
        // A file that is gone is gone from the result.
        std::fs::remove_file(&a).unwrap();
        assert_eq!(
            scan(&[dir], &changed, &never).unwrap(),
            [] as [LocalTrack; 0]
        );
    }

    #[test]
    fn a_folder_that_cannot_be_listed_keeps_its_songs_and_deleted_files_are_counted() {
        let dir = scratch("unreach");
        let there = dir.join("there");
        std::fs::create_dir_all(&there).unwrap();
        std::fs::write(there.join("a.wav"), wav(1)).unwrap();
        std::fs::write(there.join("b.wav"), wav(1)).unwrap();
        let gone_root = dir.join("unplugged");
        let before = LocalTrack {
            path: gone_root.join("old.mp3").display().to_string(),
            title: "Old".into(),
            artist: "Band".into(),
            album: String::new(),
            duration_ms: None,
            modified: 1,
            size: 1,
            ..LocalTrack::default()
        };
        let first = scan_folders(
            &[there.clone(), gone_root.clone()],
            std::slice::from_ref(&before),
            &never,
        )
        .unwrap();
        assert_eq!(first.unreachable, vec![gone_root.clone()]);
        assert_eq!(first.removed, 0);
        assert!(first.tracks.iter().any(|t| t.title == "Old"), "kept");
        assert_eq!(first.tracks.len(), 3);

        // A file deleted from a folder that can be listed is removed, and counted.
        std::fs::remove_file(there.join("b.wav")).unwrap();
        let again = scan_folders(&[there, gone_root], &first.tracks, &never).unwrap();
        assert_eq!(again.removed, 1);
        assert_eq!(again.tracks.len(), 2);
        assert_eq!(again.unreachable.len(), 1);
    }

    #[test]
    fn a_missing_file_is_explained_by_what_is_missing() {
        let dir = scratch("reason");
        let song = dir.join("a.wav");
        assert!(missing_reason(&song).unwrap().contains("no longer in"));
        std::fs::write(&song, wav(1)).unwrap();
        assert_eq!(missing_reason(&song), None);
        let lost = dir.join("unplugged").join("b.wav");
        assert!(missing_reason(&lost).unwrap().contains("can't be found"));
    }

    #[test]
    fn a_scan_that_is_stopped_returns_nothing_and_unusable_folders_are_skipped() {
        let dir = scratch("stop");
        std::fs::write(dir.join("a.wav"), wav(1)).unwrap();
        assert!(scan(std::slice::from_ref(&dir), &[], &|| true).is_none());
        let missing = dir.join("nowhere");
        assert_eq!(
            scan(&[PathBuf::from("relative/folder"), missing], &[], &never).unwrap(),
            Vec::new()
        );
    }

    #[test]
    fn a_large_first_scan_reads_every_file_once_on_several_threads_and_still_stops() {
        let dir = scratch("many");
        for i in 0..100 {
            std::fs::write(dir.join(format!("{i:03}.wav")), wav(1)).unwrap();
        }
        let found = scan(std::slice::from_ref(&dir), &[], &never).unwrap();
        let paths: HashSet<&str> = found.iter().map(|t| t.path.as_str()).collect();
        assert_eq!((found.len(), paths.len()), (100, 100));
        assert!(found.iter().all(|t| t.tags == TAGS_READ));

        // Stopped once some files are read: nothing comes back, not half a library.
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let stop = || asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 40;
        assert!(scan(std::slice::from_ref(&dir), &[], &stop).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_back_to_a_parent_does_not_make_the_scan_loop() {
        let dir = scratch("loop");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.wav"), wav(1)).unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("sub/back")).unwrap();
        let found = scan(&[dir], &[], &never).unwrap();
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn songs_are_found_by_title_artist_or_album_and_sorted_like_a_collection() {
        let song = |artist: &str, album: &str, title: &str| LocalTrack {
            path: format!("/music/{artist}/{title}.mp3"),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_ms: None,
            modified: 0,
            size: 0,
            ..LocalTrack::default()
        };
        let mut all = vec![
            song("b band", "Second", "Zed"),
            song("A Band", "Beta", "Mid"),
            song("A Band", "alpha", "Top"),
        ];
        sort_tracks(&mut all);
        let order: Vec<&str> = all.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(order, ["Top", "Mid", "Zed"]);
        assert!(
            is_audio_file(Path::new("/x/Song.FLAC")) && !is_audio_file(Path::new("/x/cover.jpg"))
        );
    }

    #[test]
    fn a_relative_or_network_path_is_refused_before_it_is_touched() {
        for key in [
            "file:relative/a.mp3",
            "file:a.mp3",
            r"file:\\attacker\share\a.mp3",
            "file://attacker/share/a.mp3",
            "file:",
        ] {
            assert!(
                matches!(LocalSource.resolve_stream(key), Err(SourceError::Failed(_))),
                "{key:?}"
            );
        }
    }
}
