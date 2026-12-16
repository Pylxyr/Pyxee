//! The user's library, stored in `SQLite`: liked songs, playlists, listening history, and the data
//! behind Home's quick picks. Every method takes the current time as an argument, so behaviour is
//! deterministic and testable; nothing here reads a clock.

mod backup;
pub use backup::{
    BACKUP_FORMAT, BACKUP_KIND, Backup, BackupEntry, BackupHidden, BackupLike, BackupPlay,
    BackupPlaylist, BackupRelease, BackupSummary,
};
use pyxee_core::{Album, Track};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use thiserror::Error;

pub const MAX_NAME_LEN: usize = 100;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Plays older than this no longer influence quick picks.
const QUICK_PICK_WINDOW_DAYS: i64 = 30;

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error("The library could not be read or written: {0}")]
    Db(#[from] rusqlite::Error),
    #[error(
        "This library was made by a newer Pyxee (database version {found}; this one understands up to {supported}). It was left exactly as it is; update Pyxee to use it."
    )]
    NewerVersion { found: i64, supported: i64 },
    #[error("Playlist names must be 1 to {MAX_NAME_LEN} characters.")]
    InvalidName,
    #[error("That {0} no longer exists.")]
    NotFound(&'static str),
    /// A backup file that is not one, is too new, or does not hold together (the text says which, for the listener).
    #[error("{0}")]
    InvalidBackup(String),
}

type Result<T> = std::result::Result<T, LibraryError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSummary {
    pub id: i64,
    pub name: String,
    pub track_count: usize,
    pub updated_at: i64,
    /// Artwork of the first track, used as the cover.
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistEntry {
    /// Identifies this occurrence of a track in this playlist (a track can appear twice).
    pub entry_id: i64,
    pub track: Track,
    /// When it was put in the playlist (ms since 1970); `None` for entries made before Pyxee kept the time.
    pub added_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub entries: Vec<PlaylistEntry>,
}

/// Everything needed to bring a deleted playlist back exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSnapshot {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Its entries in order, each with its id and the time it was added, so Undo brings back exactly what was there.
    pub entries: Vec<PlaylistEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedEntry {
    pub playlist_id: i64,
    /// The entry's own id, given back on Undo while no other entry has it.
    pub entry_id: i64,
    pub position: usize,
    pub track: Track,
    pub added_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddResult {
    pub added: usize,
    /// Already in the playlist (or repeated in the request).
    pub skipped: usize,
    /// The titles of added songs that look like another version of a song the playlist already holds (the same
    /// recording under another listing: a video of it, an upload), so the listener can tell before it plays twice.
    pub versions: Vec<String>,
}

/// A song kept in the library (liked or in a playlist) and when it came in (ms since 1970).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSong {
    pub track: Track,
    pub added_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryItem {
    pub track: Track,
    pub played_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeData {
    pub quick_picks: Vec<Track>,
    pub recent: Vec<Track>,
    pub liked_count: usize,
}

/// An album or playlist of `YouTube` Music kept in the library (Save on its page): what is needed to list it and open
/// it again. Its songs are not copied: the page asks for them each time it opens, so the release stays as its owner keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRelease {
    /// `YouTube` Music's id for its songs (`OLAK5uy_...` for an album, `PL...` / `VL...` for a playlist).
    pub id: String,
    pub title: String,
    pub artist: String,
    /// What the listing said under the title ("Album · 2024", "Playlist · 50 songs").
    pub subtitle: String,
    pub thumbnail: Option<String>,
    pub saved_at: i64,
}

/// The longest title, artist or subtitle a saved release keeps (longer ones are cut).
pub const RELEASE_TEXT_MAX: usize = 300;

/// A song, artist or album of a [`Review`] and how often it was played; `track` is the song itself, or for an artist or
/// an album its most played song (its cover, and a way to find it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    pub name: String,
    pub track: Track,
    pub plays: usize,
}

/// Plays and listening time in one stretch of a [`Review`] (a month).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stretch {
    pub plays: usize,
    /// The plays' lengths added up: each play counts as the whole song (the history keeps no more than that it was played).
    pub listened_ms: u64,
}

/// What the history says about a span of time ("Your year in music"), worked out on this device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    pub plays: usize,
    pub listened_ms: u64,
    /// Different songs played.
    pub songs: usize,
    pub top_songs: Vec<Ranked>,
    pub top_artists: Vec<Ranked>,
    pub top_albums: Vec<Ranked>,
    /// One entry per stretch between two of the bounds asked for.
    pub stretches: Vec<Stretch>,
    /// The first play the history holds at all (ms since 1970), so the years before it are not offered.
    pub first_play: Option<i64>,
}

/// How many songs, artists and albums a [`Review`] ranks.
pub const REVIEW_TOP: usize = 10;

/// A list made from the listener's own library and history, on this device (Library -> Playlists, "Made from your
/// listening"). Nothing is stored for them: they are read again whenever they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartList {
    /// The songs played most, at least [`MOST_PLAYED_MIN`] times each; the most played first.
    MostPlayed,
    /// The songs saved most recently (liked or put in a playlist).
    RecentlyAdded,
    /// Liked songs never played (since the history was last cleared); the newest like first.
    LikedUnplayed,
    /// Songs played at least [`FORGOTTEN_MIN`] times but not in the last [`FORGOTTEN_DAYS`] days; the most played first.
    Forgotten,
}

/// How many songs a [`SmartList`] holds at most.
pub const SMART_LIST_MAX: usize = 100;
/// Plays that make a song one of the most played: a song heard once is not a favourite yet.
pub const MOST_PLAYED_MIN: i64 = 2;
/// Plays that make a song worth bringing back, and how long it must have gone unplayed (about six months).
pub const FORGOTTEN_MIN: i64 = 3;
pub const FORGOTTEN_DAYS: i64 = 182;

pub struct Library {
    conn: Connection,
}

/// The schema version this build understands (`PRAGMA user_version`).
const SCHEMA_VERSION: i64 = 7;

const SCHEMA_V1: &str = "
CREATE TABLE tracks (
    key TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL,
    duration_ms INTEGER, thumbnail TEXT
);
CREATE TABLE likes (
    track_key TEXT PRIMARY KEY REFERENCES tracks(key), liked_at INTEGER NOT NULL
);
CREATE TABLE playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE playlist_entries (
    entry_id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    track_key TEXT NOT NULL REFERENCES tracks(key),
    position INTEGER NOT NULL
);
CREATE INDEX idx_playlist_entries ON playlist_entries(playlist_id, position);
CREATE TABLE history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    track_key TEXT NOT NULL REFERENCES tracks(key), played_at INTEGER NOT NULL
);
CREATE INDEX idx_history_time ON history(played_at);
";

/// Version 2: `home()` and `recent_tracks()` look history up by track. Without this index each lookup scans the whole
/// history, so `home()` took 13 s with 3,000 songs and 63,000 plays (19 ms with it).
const SCHEMA_V2: &str = "
CREATE INDEX IF NOT EXISTS idx_history_track ON history(track_key, played_at);
";

/// Version 3: the album each song is on (its title, and `YouTube` Music's id for the release), for the Albums view.
/// Songs saved before stay without one until it is learned (a refresh, or the song listed again with its album).
const SCHEMA_V3: &str = "
ALTER TABLE tracks ADD COLUMN album TEXT;
ALTER TABLE tracks ADD COLUMN album_id TEXT;
";

/// Version 4: when each playlist entry was added, so a playlist can be sorted by it (and the Albums view knows when a
/// song came in). Entries made before keep no time (`NULL`): they are older than any that has one.
const SCHEMA_V4: &str = "
ALTER TABLE playlist_entries ADD COLUMN added_at INTEGER;
";

/// Version 5: albums and playlists of `YouTube` Music saved to the library.
const SCHEMA_V5: &str = "
CREATE TABLE saved_releases (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL, subtitle TEXT NOT NULL,
    thumbnail TEXT, saved_at INTEGER NOT NULL
);
";

/// Version 6: songs the listener took out of the quick picks. They stay out (plays and likes do not bring them back)
/// until put back with Undo; the rows of songs the library forgets go with them.
const SCHEMA_V6: &str = "
CREATE TABLE picks_hidden (track_key TEXT PRIMARY KEY, hidden_at INTEGER NOT NULL);
";

/// Version 7: a portable random identity for each playlist. A restore also retains the displaced library's
/// mappings until the next replacement, so Undo can recover its local ids and offline selections.
const SCHEMA_V7: &str = "
CREATE TABLE playlist_identity (
    id INTEGER PRIMARY KEY, token TEXT NOT NULL UNIQUE DEFAULT (hex(randomblob(16)))
);
INSERT INTO playlist_identity (id) SELECT id FROM playlists;
";

fn track_from_row(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Track> {
    let album: Option<String> = r.get(at + 5)?;
    Ok(Track {
        key: r.get(at)?,
        title: r.get(at + 1)?,
        artist: r.get(at + 2)?,
        duration_ms: r.get::<_, Option<i64>>(at + 3)?.map(|v| v as u64),
        thumbnail: r.get(at + 4)?,
        album: match album {
            Some(title) => Some(Album {
                title,
                id: r.get(at + 6)?,
            }),
            None => None,
        },
    })
}

const TRACK_COLS: &str =
    "t.key, t.title, t.artist, t.duration_ms, t.thumbnail, t.album, t.album_id";
/// How many columns `TRACK_COLS` reads: what a query selects after them starts here.
const TRACK_COL_COUNT: usize = 7;

/// A song's album as stored: a blank title is no album.
fn album_cols(t: &Track) -> (Option<&str>, Option<&str>) {
    match t.album.as_ref().filter(|a| !a.title.trim().is_empty()) {
        Some(a) => (Some(a.title.trim()), a.id.as_deref()),
        None => (None, None),
    }
}

fn upsert_track(tx: &Transaction<'_>, t: &Track) -> rusqlite::Result<()> {
    let (album, album_id) = album_cols(t);
    // A song listed without its album (a video, a list that does not say) keeps the album it was saved with; one that
    // names an album brings both its title and id, so the two always belong together.
    tx.execute(
        "INSERT INTO tracks (key, title, artist, duration_ms, thumbnail, album, album_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?7, ?8)
         ON CONFLICT(key) DO UPDATE SET title = excluded.title,
            artist = CASE WHEN trim(excluded.artist) = '' OR lower(excluded.artist) = lower(?6)
                          THEN tracks.artist ELSE excluded.artist END,
            duration_ms = COALESCE(excluded.duration_ms, tracks.duration_ms),
            thumbnail = COALESCE(excluded.thumbnail, tracks.thumbnail),
            album_id = CASE WHEN excluded.album IS NULL THEN tracks.album_id ELSE excluded.album_id END,
            album = COALESCE(excluded.album, tracks.album)",
        params![
            t.key,
            t.title,
            t.artist,
            t.duration_ms.map(|v| v as i64),
            t.thumbnail,
            pyxee_core::UNKNOWN_ARTIST,
            album,
            album_id
        ],
    )?;
    Ok(())
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_LEN {
        return Err(LibraryError::InvalidName);
    }
    Ok(n.to_string())
}

fn remove_entry_in(tx: &Transaction<'_>, entry_id: i64, now: i64) -> Result<RemovedEntry> {
    let (pid, position, added_at, track) = tx
        .query_row(
            &format!(
                "SELECT e.playlist_id, e.position, e.added_at, {TRACK_COLS} FROM playlist_entries e
                 JOIN tracks t ON t.key = e.track_key WHERE e.entry_id = ?1"
            ),
            [entry_id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? as usize,
                    r.get::<_, Option<i64>>(2)?,
                    track_from_row(r, 3)?,
                ))
            },
        )
        .optional()?
        .ok_or(LibraryError::NotFound("playlist entry"))?;
    tx.execute(
        "DELETE FROM playlist_entries WHERE entry_id = ?1",
        [entry_id],
    )?;
    tx.execute(
        "UPDATE playlist_entries SET position = position - 1 WHERE playlist_id = ?1 AND position > ?2",
        params![pid, position as i64],
    )?;
    touch(tx, pid, now)?;
    Ok(RemovedEntry {
        playlist_id: pid,
        entry_id,
        position,
        track,
        added_at,
    })
}

fn restore_entry_in(tx: &Transaction<'_>, r: &RemovedEntry, now: i64) -> Result<i64> {
    touch(tx, r.playlist_id, now)?;
    let pos = r.position.min(playlist_len(tx, r.playlist_id)?);
    upsert_track(tx, &r.track)?;
    tx.execute(
        "UPDATE playlist_entries SET position = position + 1 WHERE playlist_id = ?1 AND position >= ?2",
        params![r.playlist_id, pos as i64],
    )?;
    insert_entry(
        tx,
        Some(r.entry_id),
        r.playlist_id,
        &r.track.key,
        pos,
        r.added_at,
    )
}

fn touch(tx: &Transaction<'_>, playlist_id: i64, now: i64) -> Result<()> {
    let n = tx.execute(
        "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
        params![playlist_id, now],
    )?;
    if n == 0 {
        return Err(LibraryError::NotFound("playlist"));
    }
    Ok(())
}

fn playlist_len(tx: &Transaction<'_>, id: i64) -> rusqlite::Result<usize> {
    tx.query_row(
        "SELECT COUNT(*) FROM playlist_entries WHERE playlist_id = ?1",
        [id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n as usize)
}

/// The [`REVIEW_TOP`] most played of whatever `group` puts songs under (a key and the name shown), each with its most
/// played song. Ties keep the order the groups were first heard in.
fn rank(
    songs: &[(Track, usize)],
    group: impl Fn(&Track) -> Option<(String, String)>,
) -> Vec<Ranked> {
    // Each group, and how often its most played song was played.
    let mut groups: Vec<(Ranked, usize)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (track, plays) in songs {
        let Some((key, name)) = group(track) else {
            continue;
        };
        if let Some(&i) = at.get(&key) {
            let (r, best) = &mut groups[i];
            r.plays += plays;
            if plays > best {
                *best = *plays;
                r.track = track.clone();
            }
        } else {
            at.insert(key, groups.len());
            let r = Ranked {
                name,
                track: track.clone(),
                plays: *plays,
            };
            groups.push((r, *plays));
        }
    }
    let mut ranked: Vec<Ranked> = groups.into_iter().map(|(r, _)| r).collect();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.plays));
    ranked.truncate(REVIEW_TOP);
    ranked
}

/// Inserts an entry at `position` (the caller makes room) and returns its id: `entry_id` when one is asked for and free
/// (Undo gives an entry its own id back), else a new one.
fn insert_entry(
    tx: &Transaction<'_>,
    entry_id: Option<i64>,
    playlist_id: i64,
    track_key: &str,
    position: usize,
    added_at: Option<i64>,
) -> Result<i64> {
    let free = match entry_id {
        Some(e) => tx
            .query_row(
                "SELECT 1 FROM playlist_entries WHERE entry_id = ?1",
                [e],
                |_| Ok(()),
            )
            .optional()?
            .is_none(),
        None => false,
    };
    tx.execute(
        "INSERT INTO playlist_entries (entry_id, playlist_id, track_key, position, added_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![entry_id.filter(|_| free), playlist_id, track_key, position as i64, added_at],
    )?;
    Ok(tx.last_insert_rowid())
}

impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| {
                LibraryError::Db(rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
            })?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // A writer that holds the file (another connection, an antivirus scan) is waited for, up to this long, instead of
        // failing at once with "database is locked".
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        // What is deleted (a cleared history, an unliked song) is overwritten, not just marked as free space.
        let _ = conn.pragma_update(None, "secure_delete", true);
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        // A database from a newer Pyxee may have tables and columns this one does not know: writing to it could
        // damage it, so it is not opened at all (the app then runs on an empty library and says why).
        if version > SCHEMA_VERSION {
            return Err(LibraryError::NewerVersion {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        let _ = conn.pragma_update(None, "journal_mode", "WAL"); // not supported for in-memory databases
        // With WAL, NORMAL cannot corrupt the file; a power cut can only lose the last few plays, not break the library.
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        for (target, schema) in [
            (1, SCHEMA_V1),
            (2, SCHEMA_V2),
            (3, SCHEMA_V3),
            (4, SCHEMA_V4),
            (5, SCHEMA_V5),
            (6, SCHEMA_V6),
            (7, SCHEMA_V7),
        ] {
            if version < target
                && let Err(e) = conn.execute_batch(&format!(
                    "BEGIN; {schema} PRAGMA user_version = {target}; COMMIT;"
                ))
            {
                // A batch that stops half way leaves its transaction open: close it, so nothing is half made.
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e.into());
            }
        }
        let mut library = Self { conn };
        // Not worth failing the whole library for: it is tried again at the next start.
        let _ = library.forget_unused_tracks();
        Ok(library)
    }

    /// Deletes the details of songs nothing refers to any more: not liked, in no playlist and not in the history. This
    /// is done when the library is opened, not when the last reference goes, so an Undo never has to bring one back
    /// from nowhere (every restore writes the song's details again anyway). Without it a cleared history still left the
    /// title and artist of every song ever played in the file.
    fn forget_unused_tracks(&mut self) -> Result<usize> {
        let forgotten = self.conn.execute(
            "DELETE FROM tracks WHERE NOT EXISTS (SELECT 1 FROM likes l WHERE l.track_key = tracks.key)
                AND NOT EXISTS (SELECT 1 FROM history h WHERE h.track_key = tracks.key)
                AND key NOT IN (SELECT track_key FROM playlist_entries)",
            [],
        )?;
        // A song the library no longer knows cannot be a quick pick: its "taken out" mark goes too.
        self.conn.execute(
            "DELETE FROM picks_hidden WHERE track_key NOT IN (SELECT key FROM tracks)",
            [],
        )?;
        Ok(forgotten)
    }

    /// Takes a song out of the quick picks for good (its plays and its like stay). True when it was in them before.
    pub fn hide_from_picks(&mut self, key: &str, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT OR IGNORE INTO picks_hidden (track_key, hidden_at) VALUES (?1, ?2)",
            rusqlite::params![key, now],
        )? > 0)
    }

    /// Puts a song taken out of the quick picks back (Undo).
    pub fn unhide_from_picks(&mut self, key: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM picks_hidden WHERE track_key = ?1", [key])?;
        Ok(())
    }

    /// A song already in the library learned its real artist, length or cover (from its stream's
    /// metadata): store that. Never adds a song; returns whether a row changed.
    ///
    /// An album it names is stored too; one it does not name leaves the stored album as it is.
    pub fn refresh_track(&mut self, t: &Track) -> Result<bool> {
        let (album, album_id) = album_cols(t);
        let n = self.conn.execute(
            "UPDATE tracks SET artist = ?2, duration_ms = ?3, thumbnail = ?4,
                album_id = CASE WHEN ?5 IS NULL THEN album_id ELSE ?6 END, album = COALESCE(?5, album)
             WHERE key = ?1 AND (artist IS NOT ?2 OR duration_ms IS NOT ?3 OR thumbnail IS NOT ?4
                OR (?5 IS NOT NULL AND (album IS NOT ?5 OR album_id IS NOT ?6)))",
            params![
                t.key,
                t.artist,
                t.duration_ms.map(|v| v as i64),
                t.thumbnail,
                album,
                album_id
            ],
        )?;
        Ok(n > 0)
    }

    /// Sets the album of the saved song `key` (title and id together). Returns whether it changed; an unknown key, or a
    /// blank title, changes nothing.
    pub fn set_album(&mut self, key: &str, album: &Album) -> Result<bool> {
        let title = album.title.trim();
        if title.is_empty() {
            return Ok(false);
        }
        let n = self.conn.execute(
            "UPDATE tracks SET album = ?2, album_id = ?3 WHERE key = ?1 AND (album IS NOT ?2 OR album_id IS NOT ?3)",
            params![key, title, album.id],
        )?;
        Ok(n > 0)
    }

    /// The songs kept in the library, liked or in a playlist (not those only played: a song heard once does not make
    /// its album yours), each once, with when it came in: when it was liked, or else when it was first put in a
    /// playlist (for entries older than that time, when the first playlist that holds it was made). The most recent first.
    pub fn saved_songs(&self) -> Result<Vec<SavedSong>> {
        let sql = format!(
            "SELECT {TRACK_COLS}, COALESCE(
                    (SELECT l.liked_at FROM likes l WHERE l.track_key = t.key),
                    (SELECT MIN(e.added_at) FROM playlist_entries e WHERE e.track_key = t.key),
                    (SELECT MIN(p.created_at) FROM playlist_entries e JOIN playlists p ON p.id = e.playlist_id
                        WHERE e.track_key = t.key)) AS added
             FROM tracks t
             WHERE EXISTS (SELECT 1 FROM likes l WHERE l.track_key = t.key)
                OR EXISTS (SELECT 1 FROM playlist_entries e WHERE e.track_key = t.key)
             ORDER BY added DESC, t.rowid DESC"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([], |r| {
            Ok(SavedSong {
                track: track_from_row(r, 0)?,
                added_at: r.get(TRACK_COL_COUNT)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every saved song whose key starts with `prefix` (`yt:` for the `YouTube` ones), the most recently saved first.
    pub fn tracks_with_prefix(&self, prefix: &str) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} FROM tracks t WHERE substr(t.key, 1, length(?1)) = ?1 ORDER BY t.rowid DESC"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([prefix], |r| track_from_row(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Sets the cover of the saved song `key`. Returns whether it changed (an unknown key changes nothing).
    pub fn set_cover(&mut self, key: &str, cover: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE tracks SET thumbnail = ?2 WHERE key = ?1 AND thumbnail IS NOT ?2",
            params![key, cover],
        )?;
        Ok(n > 0)
    }

    // ---------------------------------------------------------------- likes
    /// Returns true if the song was newly liked.
    pub fn like(&mut self, t: &Track, now: i64) -> Result<bool> {
        let tx = self.conn.transaction()?;
        upsert_track(&tx, t)?;
        let n = tx.execute(
            "INSERT OR IGNORE INTO likes (track_key, liked_at) VALUES (?1, ?2)",
            params![t.key, now],
        )?;
        tx.commit()?;
        Ok(n > 0)
    }

    /// Returns true if the song was liked before.
    pub fn unlike(&mut self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM likes WHERE track_key = ?1", [key])?
            > 0)
    }

    pub fn is_liked(&self, key: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM likes WHERE track_key = ?1)",
            [key],
            |r| r.get(0),
        )?)
    }

    /// Most recently liked first.
    pub fn liked(&self) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} FROM likes l JOIN tracks t ON t.key = l.track_key ORDER BY l.liked_at DESC, t.key"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([], |r| track_from_row(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn liked_keys(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT track_key FROM likes ORDER BY liked_at DESC, track_key")?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ------------------------------------------------------------ playlists
    /// A missing playlist with a known identity is set aside by a restore. Its offline pin can still be used by Undo.
    pub fn knows_playlist(&self, id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM playlist_identity WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?)
    }

    /// Creates a playlist, optionally filled with `tracks` (kept as given, repeats included).
    pub fn create_playlist(&mut self, name: &str, tracks: &[Track], now: i64) -> Result<i64> {
        let name = clean_name(name)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO playlists (name, created_at, updated_at) VALUES (?1, ?2, ?2)",
            params![name, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO playlist_identity (id) VALUES (?1)", [id])?;
        for (i, t) in tracks.iter().enumerate() {
            upsert_track(&tx, t)?;
            tx.execute(
                "INSERT INTO playlist_entries (playlist_id, track_key, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, t.key, i as i64, now],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str, now: i64) -> Result<()> {
        let name = clean_name(name)?;
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE playlists SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now],
        )?;
        if n == 0 {
            return Err(LibraryError::NotFound("playlist"));
        }
        tx.commit()?;
        Ok(())
    }

    /// Appends tracks that are not already in the playlist, and names those that look like another version of one
    /// that is (see [`AddResult::versions`]).
    pub fn add_to_playlist(&mut self, id: i64, tracks: &[Track], now: i64) -> Result<AddResult> {
        let tx = self.conn.transaction()?;
        touch(&tx, id, now)?;
        // What the playlist holds: each song's key, title and artist.
        let mut held: Vec<(String, String, String)> = {
            let mut st = tx.prepare(
                "SELECT t.key, t.title, t.artist FROM playlist_entries e JOIN tracks t ON t.key = e.track_key
                 WHERE e.playlist_id = ?1 ORDER BY e.position",
            )?;
            let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut present: HashSet<String> = held.iter().map(|(k, _, _)| k.clone()).collect();
        let mut pos = playlist_len(&tx, id)?;
        let (mut added, mut skipped, mut versions) = (0, 0, Vec::new());
        for t in tracks {
            if !present.insert(t.key.clone()) {
                skipped += 1;
                continue;
            }
            if held.iter().any(|(_, title, artist)| {
                pyxee_core::recording::same_recording((&t.title, &t.artist), (title, artist))
            }) {
                versions.push(t.title.clone());
            }
            upsert_track(&tx, t)?;
            tx.execute(
                "INSERT INTO playlist_entries (playlist_id, track_key, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, t.key, pos as i64, now],
            )?;
            held.push((t.key.clone(), t.title.clone(), t.artist.clone()));
            pos += 1;
            added += 1;
        }
        tx.commit()?;
        Ok(AddResult {
            added,
            skipped,
            versions,
        })
    }

    /// Deletes a playlist and returns what is needed to restore it (Undo).
    pub fn delete_playlist(&mut self, id: i64) -> Result<PlaylistSnapshot> {
        let p = self.playlist(id)?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM playlist_identity WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(PlaylistSnapshot {
            id: p.id,
            name: p.name,
            created_at: p.created_at,
            updated_at: p.updated_at,
            entries: p.entries,
        })
    }

    /// Brings a deleted playlist back with its original id, order and timestamps, its entries with their own ids.
    pub fn restore_playlist(&mut self, s: &PlaylistSnapshot) -> Result<()> {
        // The snapshot comes back from the UI: the name rule of `create_playlist` applies to it too.
        let name = clean_name(&s.name)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO playlists (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![s.id, name, s.created_at, s.updated_at],
        )?;
        tx.execute("INSERT INTO playlist_identity (id) VALUES (?1)", [s.id])?;
        for (i, e) in s.entries.iter().enumerate() {
            upsert_track(&tx, &e.track)?;
            insert_entry(&tx, Some(e.entry_id), s.id, &e.track.key, i, e.added_at)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Most recently changed first.
    pub fn playlists(&self) -> Result<Vec<PlaylistSummary>> {
        let mut st = self.conn.prepare(
            "SELECT p.id, p.name, p.updated_at,
                    (SELECT COUNT(*) FROM playlist_entries e WHERE e.playlist_id = p.id),
                    (SELECT t.thumbnail FROM playlist_entries e JOIN tracks t ON t.key = e.track_key
                      WHERE e.playlist_id = p.id ORDER BY e.position LIMIT 1)
             FROM playlists p ORDER BY p.updated_at DESC, p.id DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(PlaylistSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                updated_at: r.get(2)?,
                track_count: r.get::<_, i64>(3)? as usize,
                thumbnail: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn playlist(&self, id: i64) -> Result<Playlist> {
        let head = self
            .conn
            .query_row(
                "SELECT name, created_at, updated_at FROM playlists WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or(LibraryError::NotFound("playlist"))?;
        let sql = format!(
            "SELECT e.entry_id, {TRACK_COLS}, e.added_at FROM playlist_entries e JOIN tracks t ON t.key = e.track_key
             WHERE e.playlist_id = ?1 ORDER BY e.position"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([id], |r| {
            Ok(PlaylistEntry {
                entry_id: r.get(0)?,
                track: track_from_row(r, 1)?,
                added_at: r.get(1 + TRACK_COL_COUNT)?,
            })
        })?;
        Ok(Playlist {
            id,
            name: head.0,
            created_at: head.1,
            updated_at: head.2,
            entries: rows.collect::<rusqlite::Result<_>>()?,
        })
    }

    /// Removes one entry (undoable with `restore_entry`).
    pub fn remove_entry(&mut self, entry_id: i64, now: i64) -> Result<RemovedEntry> {
        let tx = self.conn.transaction()?;
        let r = remove_entry_in(&tx, entry_id, now)?;
        tx.commit()?;
        Ok(r)
    }

    /// Removes several entries together, in this order: all or none (one that is gone already fails it). Each says the
    /// place it had when it went, so `restore_entries` puts them back as they were.
    pub fn remove_entries(&mut self, entry_ids: &[i64], now: i64) -> Result<Vec<RemovedEntry>> {
        let tx = self.conn.transaction()?;
        let removed = entry_ids
            .iter()
            .map(|&id| remove_entry_in(&tx, id, now))
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(removed)
    }

    /// Puts a removed entry back at its old position (clamped if the playlist shrank meanwhile), with its own id and
    /// time; returns its id.
    pub fn restore_entry(&mut self, r: &RemovedEntry, now: i64) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let id = restore_entry_in(&tx, r, now)?;
        tx.commit()?;
        Ok(id)
    }

    /// Puts back what `remove_entries` took away, the last first, so each lands at its old place; returns their ids in
    /// the order given.
    pub fn restore_entries(&mut self, removed: &[RemovedEntry], now: i64) -> Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let mut ids = removed
            .iter()
            .rev()
            .map(|r| restore_entry_in(&tx, r, now))
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        ids.reverse();
        Ok(ids)
    }

    /// Moves an entry so it ends up at index `to` (clamped), like dragging in a list.
    pub fn move_entry(&mut self, entry_id: i64, to: usize, now: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (pid, from) = tx
            .query_row(
                "SELECT playlist_id, position FROM playlist_entries WHERE entry_id = ?1",
                [entry_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as usize)),
            )
            .optional()?
            .ok_or(LibraryError::NotFound("playlist entry"))?;
        let to = to.min(playlist_len(&tx, pid)?.saturating_sub(1));
        if to != from {
            // Park the entry, shift the ones in between, then drop it into place.
            tx.execute(
                "UPDATE playlist_entries SET position = -1 WHERE entry_id = ?1",
                [entry_id],
            )?;
            if to > from {
                tx.execute(
                    "UPDATE playlist_entries SET position = position - 1 WHERE playlist_id = ?1 AND position > ?2 AND position <= ?3",
                    params![pid, from as i64, to as i64],
                )?;
            } else {
                tx.execute(
                    "UPDATE playlist_entries SET position = position + 1 WHERE playlist_id = ?1 AND position >= ?2 AND position < ?3",
                    params![pid, to as i64, from as i64],
                )?;
            }
            tx.execute(
                "UPDATE playlist_entries SET position = ?2 WHERE entry_id = ?1",
                params![entry_id, to as i64],
            )?;
        }
        touch(&tx, pid, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Puts the playlist's entries in the order `entry_ids` gives (a sort the listener chose, or its Undo) and returns the
    /// order they had, for Undo. Ids that are not the playlist's, or come twice, are passed over; entries the list leaves
    /// out (added meanwhile) follow, in their order.
    pub fn set_playlist_order(&mut self, id: i64, entry_ids: &[i64], now: i64) -> Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        touch(&tx, id, now)?;
        let before: Vec<i64> = {
            let mut st = tx.prepare(
                "SELECT entry_id FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position",
            )?;
            let rows = st.query_map([id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mine: HashSet<i64> = before.iter().copied().collect();
        let mut placed = HashSet::new();
        let order: Vec<i64> = entry_ids
            .iter()
            .chain(&before)
            .copied()
            .filter(|e| mine.contains(e) && placed.insert(*e))
            .collect();
        {
            let mut st =
                tx.prepare("UPDATE playlist_entries SET position = ?2 WHERE entry_id = ?1")?;
            for (i, e) in order.iter().enumerate() {
                st.execute(params![e, i as i64])?;
            }
        }
        tx.commit()?;
        Ok(before)
    }

    // -------------------------------------------------------- saved releases
    /// Keeps an album or playlist of `YouTube` Music in the library; returns whether it was not kept already. Saving one
    /// again refreshes what is shown of it (its title, cover) and keeps when it was first saved.
    pub fn save_release(&mut self, r: &SavedRelease) -> Result<bool> {
        let cut = |t: &str| t.trim().chars().take(RELEASE_TEXT_MAX).collect::<String>();
        if r.id.trim().is_empty() || r.title.trim().is_empty() {
            return Err(LibraryError::InvalidName);
        }
        let new = self
            .conn
            .query_row(
                "SELECT 1 FROM saved_releases WHERE id = ?1",
                [&r.id],
                |_| Ok(()),
            )
            .optional()?
            .is_none();
        self.conn.execute(
            "INSERT INTO saved_releases (id, title, artist, subtitle, thumbnail, saved_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, artist = excluded.artist,
                subtitle = excluded.subtitle, thumbnail = COALESCE(excluded.thumbnail, saved_releases.thumbnail)",
            params![r.id, cut(&r.title), cut(&r.artist), cut(&r.subtitle), r.thumbnail, r.saved_at],
        )?;
        Ok(new)
    }

    /// Takes a release out of the library and returns it (Undo saves it again as it was); `None` if it was not kept.
    pub fn forget_release(&mut self, id: &str) -> Result<Option<SavedRelease>> {
        let found = self.saved_releases()?.into_iter().find(|r| r.id == id);
        if found.is_some() {
            self.conn
                .execute("DELETE FROM saved_releases WHERE id = ?1", [id])?;
        }
        Ok(found)
    }

    /// The saved releases, the most recently saved first.
    pub fn saved_releases(&self) -> Result<Vec<SavedRelease>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, artist, subtitle, thumbnail, saved_at FROM saved_releases ORDER BY saved_at DESC, id",
        )?;
        let rows = st.query_map([], |r| {
            Ok(SavedRelease {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                subtitle: r.get(3)?,
                thumbnail: r.get(4)?,
                saved_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // -------------------------------------------------------------- history
    pub fn record_play(&mut self, t: &Track, now: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        upsert_track(&tx, t)?;
        tx.execute(
            "INSERT INTO history (track_key, played_at) VALUES (?1, ?2)",
            params![t.key, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Every play, newest first.
    pub fn history(&self, limit: usize) -> Result<Vec<HistoryItem>> {
        let sql = format!(
            "SELECT {TRACK_COLS}, h.played_at FROM history h JOIN tracks t ON t.key = h.track_key
             ORDER BY h.played_at DESC, h.id DESC LIMIT ?1"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([limit as i64], |r| {
            Ok(HistoryItem {
                track: track_from_row(r, 0)?,
                played_at: r.get(TRACK_COL_COUNT)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Each track once, by its most recent play.
    pub fn recent_tracks(&self, limit: usize) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} FROM tracks t JOIN
                (SELECT track_key, MAX(played_at) AS last, MAX(id) AS lastid FROM history GROUP BY track_key) h
                ON h.track_key = t.key
             ORDER BY h.last DESC, h.lastid DESC LIMIT ?1"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([limit as i64], |r| track_from_row(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The history between the first and the last of `bounds` (ms since 1970, ascending; the caller picks them, so a year
    /// and its months are the listener's own, in their time zone), with plays and time for each stretch between two
    /// bounds. Artists are told apart without regard to case; songs without a known artist rank no artist, and songs
    /// without an album no album.
    pub fn review(&self, bounds: &[i64]) -> Result<Review> {
        let (Some(&from), Some(&to)) = (bounds.first(), bounds.last()) else {
            return Ok(Review::default());
        };
        let first_play = self
            .conn
            .query_row("SELECT MIN(played_at) FROM history", [], |r| r.get(0))?;
        let sql = format!(
            "SELECT {TRACK_COLS}, h.played_at FROM history h JOIN tracks t ON t.key = h.track_key
             WHERE h.played_at >= ?1 AND h.played_at < ?2 ORDER BY h.played_at"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map([from, to], |r| {
            Ok((track_from_row(r, 0)?, r.get::<_, i64>(TRACK_COL_COUNT)?))
        })?;
        let mut review = Review {
            first_play,
            stretches: vec![Stretch::default(); bounds.len().saturating_sub(1)],
            ..Review::default()
        };
        // Per song: the song and its plays, in the order first heard (so ties rank the earlier one first).
        let mut songs: Vec<(Track, usize)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for row in rows {
            let (track, played_at) = row?;
            let length = track.duration_ms.unwrap_or(0);
            review.plays += 1;
            review.listened_ms += length;
            // The stretch this play falls in: the last bound at or before it.
            let i = bounds
                .partition_point(|b| *b <= played_at)
                .saturating_sub(1);
            if let Some(s) = review.stretches.get_mut(i) {
                s.plays += 1;
                s.listened_ms += length;
            }
            if let Some(&i) = at.get(&track.key) {
                songs[i].1 += 1;
            } else {
                at.insert(track.key.clone(), songs.len());
                songs.push((track, 1));
            }
        }
        review.songs = songs.len();
        review.top_artists = rank(&songs, |t| {
            let a = t.artist.trim();
            (t.artist_known() && !a.is_empty()).then(|| (a.to_lowercase(), a.to_string()))
        });
        review.top_albums = rank(&songs, |t| {
            let album = t.album.as_ref().filter(|a| !a.title.trim().is_empty())?;
            let key = album.id.clone().unwrap_or_else(|| {
                format!(
                    "{}\u{1f}{}",
                    album.title.trim().to_lowercase(),
                    t.artist.trim().to_lowercase()
                )
            });
            Some((key, album.title.trim().to_string()))
        });
        review.top_songs = rank(&songs, |t| Some((t.key.clone(), t.title.clone())));
        Ok(review)
    }

    /// The songs of a [`SmartList`] as of `now` (ms since 1970), at most [`SMART_LIST_MAX`].
    pub fn smart_list(&self, which: SmartList, now: i64) -> Result<Vec<Track>> {
        // Plays per song and the last of them, for the two lists read from the history.
        let by_plays = |having: &str| {
            format!(
                "SELECT {TRACK_COLS} FROM tracks t JOIN
                    (SELECT track_key, COUNT(*) AS n, MAX(played_at) AS last, MAX(id) AS lastid
                     FROM history GROUP BY track_key HAVING {having}) h ON h.track_key = t.key
                 ORDER BY h.n DESC, h.last DESC, h.lastid DESC LIMIT ?1"
            )
        };
        let limit = SMART_LIST_MAX as i64;
        let (sql, params): (String, Vec<i64>) = match which {
            SmartList::RecentlyAdded => {
                let mut songs = self.saved_songs()?;
                songs.truncate(SMART_LIST_MAX);
                return Ok(songs.into_iter().map(|s| s.track).collect());
            }
            SmartList::MostPlayed => (by_plays("n >= ?2"), vec![limit, MOST_PLAYED_MIN]),
            SmartList::Forgotten => (
                by_plays("n >= ?2 AND last < ?3"),
                vec![limit, FORGOTTEN_MIN, now - FORGOTTEN_DAYS * DAY_MS],
            ),
            SmartList::LikedUnplayed => (
                format!(
                    "SELECT {TRACK_COLS} FROM likes l JOIN tracks t ON t.key = l.track_key
                     WHERE NOT EXISTS (SELECT 1 FROM history h WHERE h.track_key = l.track_key)
                     ORDER BY l.liked_at DESC, t.key LIMIT ?1"
                ),
                vec![limit],
            ),
        };
        let mut st = self.conn.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(params), |r| track_from_row(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn history_count(&self) -> Result<usize> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get::<_, i64>(0))?
            as usize)
    }

    /// Keep just the original ids, keys and times on this connection. Track metadata survives until next open.
    pub fn park_history(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DROP TABLE IF EXISTS temp.history_undo;
            CREATE TEMP TABLE history_undo AS SELECT id, track_key, played_at FROM history;
            DELETE FROM history;",
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn unpark_history(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "INSERT INTO history (id, track_key, played_at)
                          SELECT id, track_key, played_at FROM temp.history_undo;
                          DROP TABLE temp.history_undo;",
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Drops the copy kept for Undo, then writes the database through and empties its write-ahead log: until then the
    /// cleared rows can still be read from `library.db-wal`, `secure_delete` or not.
    pub fn discard_parked_history(&mut self) -> Result<()> {
        self.conn
            .execute_batch("DROP TABLE IF EXISTS temp.history_undo;")?;
        // In memory there is no log and this does nothing; a reader that holds the log open only delays it.
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Forgets every play of one song (it leaves Recently played and counts for nothing in the quick picks) and returns
    /// those plays so they can be restored (Undo). A song that is not in the history returns an empty list.
    pub fn remove_from_history(&mut self, key: &str) -> Result<Vec<HistoryItem>> {
        let sql = format!(
            "SELECT {TRACK_COLS}, h.played_at FROM history h JOIN tracks t ON t.key = h.track_key
             WHERE h.track_key = ?1 ORDER BY h.played_at DESC, h.id DESC"
        );
        let tx = self.conn.transaction()?;
        let removed = {
            let mut st = tx.prepare(&sql)?;
            let rows = st.query_map([key], |r| {
                Ok(HistoryItem {
                    track: track_from_row(r, 0)?,
                    played_at: r.get(TRACK_COL_COUNT)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.execute("DELETE FROM history WHERE track_key = ?1", [key])?;
        tx.commit()?;
        Ok(removed)
    }

    pub fn restore_history(&mut self, items: &[HistoryItem]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for it in items.iter().rev() {
            upsert_track(&tx, &it.track)?;
            tx.execute(
                "INSERT INTO history (track_key, played_at) VALUES (?1, ?2)",
                params![it.track.key, it.played_at],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ----------------------------------------------------------------- home
    /// Quick picks: songs you play a lot lately and songs you like, with a nudge for recency.
    pub fn home(&self, now: i64, limit: usize) -> Result<HomeData> {
        let since = now - QUICK_PICK_WINDOW_DAYS * DAY_MS;
        let sql = format!(
            "SELECT {TRACK_COLS},
                    COALESCE((SELECT COUNT(*) FROM history h WHERE h.track_key = t.key AND h.played_at >= ?1), 0),
                    COALESCE((SELECT MAX(played_at) FROM history h WHERE h.track_key = t.key), 0),
                    EXISTS(SELECT 1 FROM likes l WHERE l.track_key = t.key)
             FROM tracks t
             WHERE NOT EXISTS (SELECT 1 FROM picks_hidden p WHERE p.track_key = t.key)"
        );
        let mut st = self.conn.prepare(&sql)?;
        let mut scored: Vec<(f64, i64, Track)> = st
            .query_map([since], |r| {
                let track = track_from_row(r, 0)?;
                let plays: i64 = r.get(TRACK_COL_COUNT)?;
                let last: i64 = r.get(TRACK_COL_COUNT + 1)?;
                let liked: bool = r.get(TRACK_COL_COUNT + 2)?;
                let recency = if last >= since {
                    3.0 * (last - since) as f64 / (now - since).max(1) as f64
                } else {
                    0.0
                };
                let score = plays as f64 * 2.0
                    + if liked { 6.0 } else { 0.0 }
                    + if plays > 0 { recency } else { 0.0 };
                Ok((score, last, track))
            })?
            .collect::<rusqlite::Result<_>>()?;
        scored.retain(|(score, ..)| *score > 0.0);
        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then(b.1.cmp(&a.1))
                .then(a.2.key.cmp(&b.2.key))
        });
        let liked_count = self
            .conn
            .query_row("SELECT COUNT(*) FROM likes", [], |r| r.get::<_, i64>(0))?
            as usize;
        Ok(HomeData {
            quick_picks: scored.into_iter().take(limit).map(|(_, _, t)| t).collect(),
            recent: self.recent_tracks(limit)?,
            liked_count,
        })
    }
}
