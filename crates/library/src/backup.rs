//! A backup of the whole library as one JSON file: the songs it names, the likes, the playlists with their songs, the
//! listening history and the saved albums and playlists of `YouTube` Music, each with its time. It is plain text, so it
//! moves between computers and phones (and Android's document picker, which hands out no file path) and a person can
//! read it.
//!
//! Restoring replaces the library with the backup in one transaction: it is checked whole first, and a backup that does
//! not hold together (a like of a song it does not list, a playlist with no name) changes nothing. A portable token reconnects each playlist
//! to its local id and offline selection. Entries and previously unseen playlists receive new ids.

use crate::{
    LibraryError, MAX_NAME_LEN, RELEASE_TEXT_MAX, Result, TRACK_COLS, track_from_row, upsert_track,
};
use pyxee_core::Track;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The longest song key a backup may hold: a `YouTube` key is a few bytes, a file key is a path.
const MAX_KEY_BYTES: usize = 4096;

/// Whether `id` is a plain `YouTube` id (a release `MPREb_...`, a playlist `PL...`, `OLAK5uy_...`): letters, digits,
/// `-` and `_`, and not too long.
fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the file says it is.
pub const BACKUP_KIND: &str = "pyxee-library";
/// The version of the file's layout this build writes and reads (a later one is refused, never half read).
pub const BACKUP_FORMAT: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    pub kind: String,
    pub format: u32,
    /// When it was made (ms since 1970).
    pub made_at: i64,
    /// Every song the rest names, once.
    pub tracks: Vec<Track>,
    pub likes: Vec<BackupLike>,
    #[serde(default)]
    pub hidden_picks: Vec<BackupHidden>,
    pub playlists: Vec<BackupPlaylist>,
    pub history: Vec<BackupPlay>,
    #[serde(default)]
    pub saved_releases: Vec<BackupRelease>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupLike {
    pub key: String,
    pub liked_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupHidden {
    pub key: String,
    pub hidden_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPlaylist {
    #[serde(default)]
    pub token: Option<String>,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// In playing order.
    pub songs: Vec<BackupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupEntry {
    pub key: String,
    /// When it was added; none for an entry older than that was kept.
    #[serde(default)]
    pub added_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPlay {
    pub key: String,
    pub played_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRelease {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub subtitle: String,
    pub thumbnail: Option<String>,
    pub saved_at: i64,
}

/// How much a backup holds, to say before it replaces the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupSummary {
    pub made_at: i64,
    pub likes: usize,
    pub playlists: usize,
    /// Songs in all its playlists together.
    pub playlist_songs: usize,
    pub plays: usize,
    pub saved_releases: usize,
}

impl Backup {
    #[must_use]
    pub fn summary(&self) -> BackupSummary {
        BackupSummary {
            made_at: self.made_at,
            likes: self.likes.len(),
            playlists: self.playlists.len(),
            playlist_songs: self.playlists.iter().map(|p| p.songs.len()).sum(),
            plays: self.history.len(),
            saved_releases: self.saved_releases.len(),
        }
    }

    /// The file's text: one JSON document.
    ///
    /// # Panics
    /// Never: every part is plain data.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a backup is plain data")
    }

    /// Reads a backup file, checking it is one this build can restore (not yet that it holds together: `restore` does).
    pub fn from_json(text: &str) -> Result<Backup> {
        #[derive(Deserialize)]
        struct Head {
            kind: Option<String>,
            format: Option<u32>,
        }
        let not_one =
            || LibraryError::InvalidBackup("This file is not a backup of a Pyxee library.".into());
        let head: Head = serde_json::from_str(text).map_err(|_| not_one())?;
        if head.kind.as_deref() != Some(BACKUP_KIND) {
            return Err(not_one());
        }
        match head.format {
            Some(f) if f > BACKUP_FORMAT => {
                return Err(LibraryError::InvalidBackup(
                    "This backup was made by a newer Pyxee: update Pyxee to restore it.".into(),
                ));
            }
            Some(1..) => {}
            _ => return Err(not_one()),
        }
        serde_json::from_str(text).map_err(|e| {
            LibraryError::InvalidBackup(format!("This backup could not be read: {e}."))
        })
    }

    /// Makes a backup read from a file safe to keep, whoever wrote the file: text is cut to the lengths the library
    /// keeps, a picture address `is_cover` does not accept is dropped (the cover is filled in again when the song
    /// plays), and so is an album or saved release whose id is not a plain `YouTube` id. What would not hold together is
    /// left for `restore` to refuse.
    pub fn tidy(&mut self, is_cover: impl Fn(&str) -> bool) {
        let cut = |t: &mut String| {
            if t.chars().count() > RELEASE_TEXT_MAX {
                *t = t.chars().take(RELEASE_TEXT_MAX).collect();
            }
        };
        let picture = |t: &mut Option<String>| {
            if t.as_deref().is_some_and(|u| !is_cover(u)) {
                *t = None;
            }
        };
        for t in &mut self.tracks {
            cut(&mut t.title);
            cut(&mut t.artist);
            picture(&mut t.thumbnail);
            if let Some(album) = &mut t.album {
                cut(&mut album.title);
                if album.id.as_deref().is_some_and(|id| !plain_id(id)) {
                    album.id = None;
                }
            }
        }
        self.saved_releases.retain(|r| plain_id(r.id.trim()));
        for r in &mut self.saved_releases {
            picture(&mut r.thumbnail);
        }
    }

    /// Whether every part holds together; the first thing wrong, said plainly.
    fn check(&self) -> std::result::Result<(), String> {
        let mut keys = HashSet::new();
        for t in &self.tracks {
            if t.key.trim().is_empty() || t.title.trim().is_empty() {
                return Err("a song in it has no key or title".into());
            }
            if t.key.len() > MAX_KEY_BYTES {
                return Err("a song in it has a key too long to be one".into());
            }
            keys.insert(t.key.as_str());
        }
        let known = |key: &str, what: &str| {
            if keys.contains(key) {
                Ok(())
            } else {
                Err(format!("{what} names a song it does not list ({key})"))
            }
        };
        for l in &self.likes {
            known(&l.key, "a like")?;
        }
        for pick in &self.hidden_picks {
            known(&pick.key, "a hidden quick pick")?;
        }
        let mut tokens = HashSet::new();
        for p in &self.playlists {
            match (&p.token, self.format) {
                (None, 1) => {}
                (Some(token), BACKUP_FORMAT)
                    if token.len() == 32
                        && token
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())
                        && tokens.insert(token) => {}
                _ => return Err("a playlist identity is missing, invalid or repeated".into()),
            }
            let n = p.name.trim().chars().count();
            if n == 0 || n > MAX_NAME_LEN {
                return Err(format!(
                    "a playlist has a name that is empty or longer than {MAX_NAME_LEN} characters"
                ));
            }
            for s in &p.songs {
                known(&s.key, "a playlist")?;
            }
        }
        for h in &self.history {
            known(&h.key, "the history")?;
        }
        for r in &self.saved_releases {
            if r.id.trim().is_empty() || r.title.trim().is_empty() {
                return Err("a saved album or playlist has no id or title".into());
            }
        }
        Ok(())
    }
}

impl crate::Library {
    /// The whole library as a backup made at `now`.
    pub fn backup(&self, now: i64) -> Result<Backup> {
        let c = &self.conn;
        let tracks = c
            .prepare(&format!("SELECT {TRACK_COLS} FROM tracks t ORDER BY t.key"))?
            .query_map([], |r| track_from_row(r, 0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let likes = c
            .prepare("SELECT track_key, liked_at FROM likes ORDER BY liked_at, track_key")?
            .query_map([], |r| {
                Ok(BackupLike {
                    key: r.get(0)?,
                    liked_at: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let hidden_picks = c
            .prepare("SELECT track_key, hidden_at FROM picks_hidden JOIN tracks ON tracks.key = track_key ORDER BY track_key")?
            .query_map([], |r| Ok(BackupHidden { key: r.get(0)?, hidden_at: r.get(1)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut entries = c.prepare(
            "SELECT track_key, added_at FROM playlist_entries WHERE playlist_id = ?1 ORDER BY position",
        )?;
        let playlists = c
            .prepare("SELECT id, name, created_at, updated_at, token FROM playlists JOIN playlist_identity USING(id) ORDER BY id")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<(i64, String, i64, i64, String)>>>()?
            .into_iter()
            .map(|(id, name, created_at, updated_at, token)| {
                let songs = entries
                    .query_map([id], |r| {
                        Ok(BackupEntry {
                            key: r.get(0)?,
                            added_at: r.get(1)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(BackupPlaylist {
                    token: Some(token),
                    name,
                    created_at,
                    updated_at,
                    songs,
                })
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let history = c
            .prepare("SELECT track_key, played_at FROM history ORDER BY played_at, id")?
            .query_map([], |r| {
                Ok(BackupPlay {
                    key: r.get(0)?,
                    played_at: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let saved_releases = c
            .prepare(
                "SELECT id, title, artist, subtitle, thumbnail, saved_at FROM saved_releases ORDER BY saved_at, id",
            )?
            .query_map([], |r| {
                Ok(BackupRelease {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    subtitle: r.get(3)?,
                    thumbnail: r.get(4)?,
                    saved_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Backup {
            kind: BACKUP_KIND.into(),
            format: BACKUP_FORMAT,
            made_at: now,
            tracks,
            likes,
            hidden_picks,
            playlists,
            history,
            saved_releases,
        })
    }

    /// Replaces the whole library with `backup`, all or nothing: a backup that does not hold together changes nothing.
    pub fn restore(&mut self, backup: &Backup) -> Result<()> {
        backup.check().map_err(|why| {
            LibraryError::InvalidBackup(format!("This backup cannot be restored: {why}."))
        })?;
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DROP TABLE IF EXISTS temp.history_undo;
             CREATE TEMP TABLE displaced AS SELECT id FROM playlists;
             DELETE FROM picks_hidden; DELETE FROM likes; DELETE FROM playlist_entries; DELETE FROM playlists; DELETE FROM history;
             DELETE FROM saved_releases; DELETE FROM tracks;",
        )?;
        for t in &backup.tracks {
            upsert_track(&tx, t)?;
        }
        for l in &backup.likes {
            tx.execute(
                "INSERT OR IGNORE INTO likes (track_key, liked_at) VALUES (?1, ?2)",
                params![l.key, l.liked_at],
            )?;
        }
        for pick in &backup.hidden_picks {
            tx.execute(
                "INSERT INTO picks_hidden VALUES (?1, ?2)",
                params![pick.key, pick.hidden_at],
            )?;
        }
        for p in &backup.playlists {
            // A NULL id lets SQLite allocate a fresh one, including for v1 backups without tokens.
            tx.execute(
                "INSERT INTO playlists (id, name, created_at, updated_at)
                 VALUES ((SELECT id FROM playlist_identity WHERE token = ?1), ?2, ?3, ?4)",
                params![p.token, p.name.trim(), p.created_at, p.updated_at],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute("INSERT INTO playlist_identity (id, token) VALUES (?1, COALESCE(?2, hex(randomblob(16))))
                        ON CONFLICT(id) DO NOTHING", params![id, p.token])?;
            for (i, s) in p.songs.iter().enumerate() {
                tx.execute(
                    "INSERT INTO playlist_entries (playlist_id, track_key, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                    params![id, s.key, i as i64, s.added_at],
                )?;
            }
        }
        // Retain only this library and its immediate predecessor (the Undo snapshot).
        tx.execute_batch("DELETE FROM playlist_identity WHERE id NOT IN (SELECT id FROM playlists UNION SELECT id FROM displaced);
                          DROP TABLE displaced;")?;
        for h in &backup.history {
            tx.execute(
                "INSERT INTO history (track_key, played_at) VALUES (?1, ?2)",
                params![h.key, h.played_at],
            )?;
        }
        let cut = |t: &str| t.trim().chars().take(RELEASE_TEXT_MAX).collect::<String>();
        for r in &backup.saved_releases {
            tx.execute(
                "INSERT OR IGNORE INTO saved_releases (id, title, artist, subtitle, thumbnail, saved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    r.id.trim(),
                    cut(&r.title),
                    cut(&r.artist),
                    cut(&r.subtitle),
                    r.thumbnail,
                    r.saved_at
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
