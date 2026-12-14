//! The library as the UI sees it: DTOs in and out, one revision counter, and no Tauri types, so it can
//! be tested without a window. Commands wrap this, then tell the UI the library changed.

use crate::dto::{
    AddResultDto, HistoryItemDto, HomeDto, LibrarySnapshotDto, PlaylistDto, PlaylistEntryDto,
    PlaylistSnapshotDto, PlaylistSummaryDto, RankedDto, RemovedEntryDto, ReviewDto,
    SavedReleaseDto, SmartListDto, SmartListIdDto, StretchDto, TrackDto,
};
use pyxee_core::Track;
use pyxee_library::{HistoryItem, Library, PlaylistEntry, PlaylistSnapshot, RemovedEntry};

const HOME_ITEMS: usize = 12;
/// The most bounds a review takes (a year by weeks is 53 stretches).
const REVIEW_BOUNDS_MAX: usize = 400;

pub struct LibraryService {
    lib: Library,
    revision: u64,
    parked: Option<(u64, std::time::Instant)>,
    /// Why the on-disk library could not be used (the service then runs in memory).
    pub error: Option<String>,
}

type Res<T> = Result<T, String>;

// Used as `.map_err(err)`, which hands the error over by value.
#[allow(clippy::needless_pass_by_value)]
fn err(e: pyxee_library::LibraryError) -> String {
    e.to_string()
}

fn track(t: &Track) -> TrackDto {
    t.into()
}

fn release_dto(r: pyxee_library::SavedRelease) -> SavedReleaseDto {
    SavedReleaseDto {
        id: r.id,
        title: r.title,
        artist: r.artist,
        subtitle: r.subtitle,
        thumbnail: r.thumbnail,
        saved_at: r.saved_at,
    }
}

fn entry(e: &PlaylistEntry) -> PlaylistEntryDto {
    PlaylistEntryDto {
        entry_id: e.entry_id,
        track: track(&e.track),
        added_at: e.added_at,
    }
}

fn tracks(list: &[TrackDto]) -> Vec<Track> {
    list.iter().cloned().map(Track::from).collect()
}

impl LibraryService {
    pub fn new(lib: Library, error: Option<String>) -> Self {
        Self {
            lib,
            revision: 1,
            parked: None,
            error,
        }
    }

    /// Opens the library file; if that fails, runs in memory and remembers why.
    pub fn open_or_memory(path: Option<&std::path::Path>) -> Self {
        match path.map(Library::open) {
            Some(Ok(lib)) => Self::new(lib, None),
            Some(Err(e)) => Self::in_memory(Some(e.to_string())),
            None => Self::in_memory(Some("No place to store the library was found.".into())),
        }
    }

    fn in_memory(error: Option<String>) -> Self {
        Self::new(
            Library::open_in_memory().expect("in-memory SQLite is always available"),
            error,
        )
    }

    fn changed<T>(&mut self, r: Res<T>) -> Res<T> {
        if r.is_ok() {
            self.revision += 1;
        }
        r
    }

    pub fn snapshot(&self) -> Res<LibrarySnapshotDto> {
        Ok(LibrarySnapshotDto {
            revision: self.revision,
            liked_keys: self.lib.liked_keys().map_err(err)?,
            playlists: self
                .lib
                .playlists()
                .map_err(err)?
                .into_iter()
                .map(|p| PlaylistSummaryDto {
                    id: p.id,
                    name: p.name,
                    track_count: p.track_count,
                    updated_at: p.updated_at,
                    thumbnail: p.thumbnail,
                })
                .collect(),
            history_count: self.lib.history_count().map_err(err)?,
            saved_releases: self
                .lib
                .saved_releases()
                .map_err(err)?
                .into_iter()
                .map(release_dto)
                .collect(),
            error: self.error.clone(),
        })
    }

    /// Every saved `YouTube` song, the most recently saved first (for refreshing their covers).
    pub fn youtube_songs(&self) -> Res<Vec<Track>> {
        self.lib.tracks_with_prefix("yt:").map_err(err)
    }

    /// Sets the cover of the saved song `key`; whether it changed.
    pub fn set_cover(&mut self, key: &str, cover: &str) -> Res<bool> {
        let r = self.lib.set_cover(key, cover).map_err(err);
        if matches!(r, Ok(true)) {
            self.revision += 1;
        }
        r
    }

    /// Sets the album of the saved song `key`; whether it changed.
    pub fn set_album(&mut self, key: &str, album: &pyxee_core::Album) -> Res<bool> {
        let r = self.lib.set_album(key, album).map_err(err);
        if matches!(r, Ok(true)) {
            self.revision += 1;
        }
        r
    }

    /// The songs kept in the library (liked or in a playlist), newest first, with when each came in.
    pub fn saved_songs(&self) -> Res<Vec<pyxee_library::SavedSong>> {
        self.lib.saved_songs().map_err(err)
    }

    pub fn set_liked(&mut self, t: &TrackDto, liked: bool, now: i64) -> Res<()> {
        let r = if liked {
            self.lib.like(&Track::from(t.clone()), now).map(drop)
        } else {
            self.lib.unlike(&t.key).map(drop)
        };
        let r = r.map_err(err);
        self.changed(r)
    }

    pub fn liked(&self) -> Res<Vec<TrackDto>> {
        Ok(self.lib.liked().map_err(err)?.iter().map(track).collect())
    }

    /// The songs of a list kept offline (see `crate::offline`); `None` when it is a playlist that is gone.
    pub fn offline_songs(&self, list: crate::offline::List) -> Res<Option<Vec<Track>>> {
        match list {
            crate::offline::List::Liked => self.lib.liked().map(Some).map_err(err),
            crate::offline::List::Playlist(id) => match self.lib.playlist(id) {
                Ok(p) => Ok(Some(p.entries.into_iter().map(|e| e.track).collect())),
                Err(pyxee_library::LibraryError::NotFound(_)) => {
                    // Suspend a displaced pin until Undo. A real deletion drops its mapping.
                    Ok(self.lib.knows_playlist(id).map_err(err)?.then(Vec::new))
                }
                Err(e) => Err(err(e)),
            },
        }
    }

    pub fn create_playlist(&mut self, name: &str, list: &[TrackDto], now: i64) -> Res<i64> {
        let r = self
            .lib
            .create_playlist(name, &tracks(list), now)
            .map_err(err);
        self.changed(r)
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str, now: i64) -> Res<()> {
        let r = self.lib.rename_playlist(id, name, now).map_err(err);
        self.changed(r)
    }

    pub fn add_to_playlist(&mut self, id: i64, list: &[TrackDto], now: i64) -> Res<AddResultDto> {
        let r = self
            .lib
            .add_to_playlist(id, &tracks(list), now)
            .map(|a| AddResultDto {
                added: a.added,
                skipped: a.skipped,
                versions: a.versions,
            })
            .map_err(err);
        self.changed(r)
    }

    pub fn delete_playlist(&mut self, id: i64) -> Res<PlaylistSnapshotDto> {
        let r = self
            .lib
            .delete_playlist(id)
            .map(|s| PlaylistSnapshotDto {
                id: s.id,
                name: s.name,
                created_at: s.created_at,
                updated_at: s.updated_at,
                entries: s.entries.iter().map(entry).collect(),
            })
            .map_err(err);
        self.changed(r)
    }

    pub fn restore_playlist(&mut self, s: &PlaylistSnapshotDto) -> Res<()> {
        let snap = PlaylistSnapshot {
            id: s.id,
            name: s.name.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at,
            entries: s
                .entries
                .iter()
                .map(|e| PlaylistEntry {
                    entry_id: e.entry_id,
                    track: e.track.clone().into(),
                    added_at: e.added_at,
                })
                .collect(),
        };
        let r = self.lib.restore_playlist(&snap).map_err(err);
        self.changed(r)
    }

    pub fn playlist(&self, id: i64) -> Res<PlaylistDto> {
        let p = self.lib.playlist(id).map_err(err)?;
        Ok(PlaylistDto {
            id: p.id,
            name: p.name,
            created_at: p.created_at,
            updated_at: p.updated_at,
            entries: p.entries.iter().map(entry).collect(),
        })
    }

    pub fn remove_entry(&mut self, entry_id: i64, now: i64) -> Res<RemovedEntryDto> {
        let r = self
            .lib
            .remove_entry(entry_id, now)
            .map(|r| removed_dto(&r))
            .map_err(err);
        self.changed(r)
    }

    pub fn restore_entry(&mut self, r: &RemovedEntryDto, now: i64) -> Res<i64> {
        let res = self.lib.restore_entry(&removed_entry(r), now).map_err(err);
        self.changed(res)
    }

    /// Removes the selected entries of a playlist together (one Undo puts them all back).
    pub fn remove_entries(&mut self, entry_ids: &[i64], now: i64) -> Res<Vec<RemovedEntryDto>> {
        let r = self
            .lib
            .remove_entries(entry_ids, now)
            .map(|all| all.iter().map(removed_dto).collect())
            .map_err(err);
        self.changed(r)
    }

    pub fn restore_entries(&mut self, removed: &[RemovedEntryDto], now: i64) -> Res<Vec<i64>> {
        let all: Vec<RemovedEntry> = removed.iter().map(removed_entry).collect();
        let res = self.lib.restore_entries(&all, now).map_err(err);
        self.changed(res)
    }

    /// The whole library, for a backup file.
    pub fn backup(&self, now: i64) -> Res<pyxee_library::Backup> {
        self.lib.backup(now).map_err(err)
    }

    /// Replaces the whole library with a backup (all or nothing).
    pub fn restore(&mut self, backup: &pyxee_library::Backup) -> Res<()> {
        let r = self.lib.restore(backup).map_err(err);
        if r.is_ok() {
            self.parked = None;
        }
        self.changed(r)
    }

    pub fn move_entry(&mut self, entry_id: i64, to: usize, now: i64) -> Res<()> {
        let r = self.lib.move_entry(entry_id, to, now).map_err(err);
        self.changed(r)
    }

    /// Puts a playlist in the order given (a sort, or its Undo); returns the order it had.
    pub fn set_playlist_order(&mut self, id: i64, entry_ids: &[i64], now: i64) -> Res<Vec<i64>> {
        let r = self.lib.set_playlist_order(id, entry_ids, now).map_err(err);
        self.changed(r)
    }

    /// A saved song learned its real artist, length or cover.
    pub fn refresh_track(&mut self, t: &Track) -> Res<bool> {
        let r = self.lib.refresh_track(t).map_err(err);
        if matches!(r, Ok(true)) {
            self.revision += 1;
        }
        r
    }

    pub fn record_play(&mut self, t: &Track, now: i64) -> Res<()> {
        let r = self.lib.record_play(t, now).map_err(err);
        self.changed(r)
    }

    pub fn history(&self, limit: usize) -> Res<Vec<HistoryItemDto>> {
        Ok(self
            .lib
            .history(limit)
            .map_err(err)?
            .iter()
            .map(|h| HistoryItemDto {
                track: track(&h.track),
                played_at: h.played_at,
            })
            .collect())
    }

    pub fn park_history(&mut self) -> Res<u64> {
        self.lib.park_history().map_err(err)?;
        self.revision += 1;
        self.parked = Some((self.revision, std::time::Instant::now()));
        Ok(self.revision)
    }

    pub fn discard_parked(&mut self, token: u64) -> Res<()> {
        if self.parked.is_some_and(|(id, _)| id == token) {
            self.lib.discard_parked_history().map_err(err)?;
            self.parked = None;
        }
        Ok(())
    }

    pub fn undo_history_clear(&mut self, token: u64) -> Res<()> {
        if !self
            .parked
            .is_some_and(|(id, start)| id == token && start.elapsed().as_secs() < 60)
        {
            return Err("History Undo has expired.".into());
        }
        self.lib.unpark_history().map_err(err)?;
        self.parked = None;
        self.revision += 1;
        Ok(())
    }

    pub fn clear_history(&mut self) -> Res<Vec<HistoryItemDto>> {
        let r = self
            .lib
            .clear_history()
            .map(|all| {
                all.iter()
                    .map(|h| HistoryItemDto {
                        track: track(&h.track),
                        played_at: h.played_at,
                    })
                    .collect()
            })
            .map_err(err);
        self.changed(r)
    }

    pub fn remove_from_history(&mut self, key: &str) -> Res<Vec<HistoryItemDto>> {
        let r = self
            .lib
            .remove_from_history(key)
            .map(|removed| {
                removed
                    .iter()
                    .map(|h| HistoryItemDto {
                        track: track(&h.track),
                        played_at: h.played_at,
                    })
                    .collect()
            })
            .map_err(err);
        self.changed(r)
    }

    /// Takes a song out of the quick picks (see `Library::hide_from_picks`).
    pub fn hide_from_picks(&mut self, key: &str, now: i64) -> Res<bool> {
        let r = self.lib.hide_from_picks(key, now).map_err(err);
        self.changed(r)
    }

    /// Puts a song taken out of the quick picks back.
    pub fn unhide_from_picks(&mut self, key: &str) -> Res<()> {
        let r = self.lib.unhide_from_picks(key).map_err(err);
        self.changed(r)
    }

    pub fn restore_history(&mut self, items: &[HistoryItemDto]) -> Res<()> {
        let items: Vec<HistoryItem> = items
            .iter()
            .map(|h| HistoryItem {
                track: h.track.clone().into(),
                played_at: h.played_at,
            })
            .collect();
        let r = self.lib.restore_history(&items).map_err(err);
        self.changed(r)
    }

    /// Keeps an album or playlist of `YouTube` Music in the library (as it was, `saved_at` included, for Undo); returns
    /// whether it was not kept already. Only a playlist id is taken: the page opens its songs by it.
    pub fn save_release(&mut self, r: &SavedReleaseDto) -> Res<bool> {
        pyxee_sources::ytmusic::check_playlist_id(&r.id)
            .map_err(|_| "That is not an album or playlist of YouTube Music.".to_string())?;
        let saved = pyxee_library::SavedRelease {
            id: r.id.clone(),
            title: r.title.clone(),
            artist: r.artist.clone(),
            subtitle: r.subtitle.clone(),
            thumbnail: r.thumbnail.clone(),
            saved_at: r.saved_at,
        };
        let res = self.lib.save_release(&saved).map_err(err);
        self.changed(res)
    }

    /// Takes a saved release out of the library and hands it back for Undo; `None` when it was not kept.
    pub fn forget_release(&mut self, id: &str) -> Res<Option<SavedReleaseDto>> {
        let res = self
            .lib
            .forget_release(id)
            .map(|r| r.map(release_dto))
            .map_err(err);
        self.changed(res)
    }

    /// The history between the first and last of `bounds` (ascending, at most [`REVIEW_BOUNDS_MAX`]), by stretch.
    pub fn review(&self, bounds: &[i64]) -> Res<ReviewDto> {
        if bounds.len() > REVIEW_BOUNDS_MAX || bounds.windows(2).any(|w| w[0] >= w[1]) {
            return Err("A review needs its dates in order.".into());
        }
        let r = self.lib.review(bounds).map_err(err)?;
        let ranked = |v: &[pyxee_library::Ranked]| {
            v.iter()
                .map(|x| RankedDto {
                    name: x.name.clone(),
                    track: track(&x.track),
                    plays: x.plays,
                })
                .collect()
        };
        Ok(ReviewDto {
            plays: r.plays,
            listened_ms: r.listened_ms,
            songs: r.songs,
            top_songs: ranked(&r.top_songs),
            top_artists: ranked(&r.top_artists),
            top_albums: ranked(&r.top_albums),
            stretches: r
                .stretches
                .iter()
                .map(|s| StretchDto {
                    plays: s.plays,
                    listened_ms: s.listened_ms,
                })
                .collect(),
            first_play: r.first_play,
        })
    }

    /// Every list made from the listener's own listening, in the order Library shows them.
    pub fn smart_lists(&self, now: i64) -> Res<Vec<SmartListDto>> {
        use pyxee_library::SmartList;
        [
            (SmartListIdDto::MostPlayed, SmartList::MostPlayed),
            (SmartListIdDto::RecentlyAdded, SmartList::RecentlyAdded),
            (SmartListIdDto::LikedUnplayed, SmartList::LikedUnplayed),
            (SmartListIdDto::Forgotten, SmartList::Forgotten),
        ]
        .into_iter()
        .map(|(id, which)| {
            Ok(SmartListDto {
                id,
                tracks: self
                    .lib
                    .smart_list(which, now)
                    .map_err(err)?
                    .iter()
                    .map(track)
                    .collect(),
            })
        })
        .collect()
    }

    pub fn home(&self, now: i64) -> Res<HomeDto> {
        let h = self.lib.home(now, HOME_ITEMS).map_err(err)?;
        Ok(HomeDto {
            quick_picks: h.quick_picks.iter().map(track).collect(),
            recent: h.recent.iter().map(track).collect(),
            liked_count: h.liked_count,
        })
    }
}

fn removed_dto(r: &RemovedEntry) -> RemovedEntryDto {
    RemovedEntryDto {
        playlist_id: r.playlist_id,
        entry_id: r.entry_id,
        position: r.position,
        track: track(&r.track),
        added_at: r.added_at,
    }
}

fn removed_entry(r: &RemovedEntryDto) -> RemovedEntry {
    RemovedEntry {
        playlist_id: r.playlist_id,
        entry_id: r.entry_id,
        position: r.position,
        track: r.track.clone().into(),
        added_at: r.added_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(n: &str) -> TrackDto {
        TrackDto {
            key: format!("yt:{n}"),
            title: format!("Title {n}"),
            artist: "A".into(),
            duration_ms: Some(1000),
            thumbnail: None,
            album: None,
        }
    }
    fn svc() -> LibraryService {
        LibraryService::new(Library::open_in_memory().unwrap(), None)
    }

    #[test]
    fn every_successful_change_bumps_the_revision_and_failures_do_not() {
        let mut s = svc();
        let r0 = s.snapshot().unwrap().revision;
        s.set_liked(&t("a"), true, 1).unwrap();
        let r1 = s.snapshot().unwrap().revision;
        assert!(r1 > r0);
        assert!(s.create_playlist("  ", &[], 2).is_err());
        assert_eq!(
            s.snapshot().unwrap().revision,
            r1,
            "a rejected change is not a change"
        );
        assert_eq!(s.snapshot().unwrap().liked_keys, ["yt:a"]);
    }

    #[test]
    fn errors_are_plain_sentences_for_the_ui() {
        let mut s = svc();
        assert_eq!(
            s.create_playlist("", &[], 1).unwrap_err(),
            "Playlist names must be 1 to 100 characters."
        );
        assert_eq!(
            s.playlist(404).unwrap_err(),
            "That playlist no longer exists."
        );
    }

    #[test]
    fn a_deleted_playlist_comes_back_through_the_dto_round_trip() {
        let mut s = svc();
        let id = s.create_playlist("Mix", &[t("a"), t("b")], 5).unwrap();
        let snap = s.delete_playlist(id).unwrap();
        let json = serde_json::to_string(&snap).unwrap(); // what the UI holds for Undo
        s.restore_playlist(&serde_json::from_str(&json).unwrap())
            .unwrap();
        let p = s.playlist(id).unwrap();
        assert_eq!(
            p.entries
                .iter()
                .map(|e| e.track.key.as_str())
                .collect::<Vec<_>>(),
            ["yt:a", "yt:b"]
        );
        assert_eq!(p.created_at, 5);
    }

    #[test]
    fn removing_and_restoring_an_entry_goes_through_the_dto_too() {
        let mut s = svc();
        let id = s
            .create_playlist("Mix", &[t("a"), t("b"), t("c")], 1)
            .unwrap();
        let mid = s.playlist(id).unwrap().entries[1].entry_id;
        let removed = s.remove_entry(mid, 2).unwrap();
        assert_eq!(removed.position, 1);
        s.restore_entry(&removed, 3).unwrap();
        let keys: Vec<_> = s
            .playlist(id)
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.track.key)
            .collect();
        assert_eq!(keys, ["yt:a", "yt:b", "yt:c"]);
    }

    #[test]
    fn a_saved_release_is_in_the_snapshot_and_comes_back_on_undo() {
        let mut s = svc();
        let r = SavedReleaseDto {
            id: "OLAK5uy_abc".into(),
            title: "OK Computer".into(),
            artist: "Radiohead".into(),
            subtitle: "Album".into(),
            thumbnail: None,
            saved_at: 5,
        };
        let before = s.snapshot().unwrap().revision;
        assert!(s.save_release(&r).unwrap());
        let snap = s.snapshot().unwrap();
        assert_eq!(
            (snap.saved_releases.clone(), snap.revision),
            (vec![r.clone()], before + 1)
        );
        let gone = s.forget_release("OLAK5uy_abc").unwrap().unwrap();
        assert_eq!(s.snapshot().unwrap().saved_releases, vec![]);
        s.save_release(&gone).unwrap();
        assert_eq!(s.snapshot().unwrap().saved_releases, vec![r.clone()]);
        // Only a playlist id: anything else could not be opened again.
        let bad = SavedReleaseDto {
            id: "../x".into(),
            ..r
        };
        assert!(s.save_release(&bad).is_err());
    }

    #[test]
    fn a_review_wants_its_dates_in_order() {
        let s = svc();
        assert!(s.review(&[3, 2]).is_err());
        assert!(s.review(&[1, 1]).is_err());
        assert!(s.review(&vec![0; 401]).is_err());
        let r = s.review(&[1, 2, 3]).unwrap();
        assert_eq!((r.plays, r.stretches.len(), r.first_play), (0, 2, None));
    }

    #[test]
    fn the_smart_lists_come_in_library_order() {
        let mut s = svc();
        s.set_liked(&t("a"), true, 1).unwrap();
        let lists = s.smart_lists(2).unwrap();
        let ids: Vec<_> = lists.iter().map(|l| l.id).collect();
        assert_eq!(
            ids,
            [
                SmartListIdDto::MostPlayed,
                SmartListIdDto::RecentlyAdded,
                SmartListIdDto::LikedUnplayed,
                SmartListIdDto::Forgotten
            ]
        );
        assert_eq!(lists[2].tracks.len(), 1);
    }

    #[test]
    fn adding_reports_how_many_were_new() {
        let mut s = svc();
        let id = s.create_playlist("Mix", &[t("a")], 1).unwrap();
        assert_eq!(
            s.add_to_playlist(id, &[t("a"), t("b")], 2).unwrap(),
            AddResultDto {
                added: 1,
                skipped: 1,
                versions: vec![],
            }
        );
    }

    #[test]
    fn snapshot_lists_playlists_with_counts_and_history_size() {
        let mut s = svc();
        s.create_playlist("One", &[t("a"), t("b")], 1).unwrap();
        s.record_play(&t("a").into(), 2).unwrap();
        let snap = s.snapshot().unwrap();
        assert_eq!(
            (
                snap.playlists[0].name.as_str(),
                snap.playlists[0].track_count,
                snap.history_count
            ),
            ("One", 2, 1)
        );
    }

    #[test]
    fn history_undo_is_single_use_and_preserves_new_plays() {
        let mut s = svc();
        s.record_play(&t("a").into(), 10).unwrap();
        let first = s.park_history().unwrap();
        assert_eq!(s.snapshot().unwrap().history_count, 0);
        s.record_play(&t("b").into(), 20).unwrap();
        s.undo_history_clear(first).unwrap();
        assert_eq!(s.snapshot().unwrap().history_count, 2);
        assert!(s.undo_history_clear(first).is_err());
        let second = s.park_history().unwrap();
        s.discard_parked(first).unwrap();
        assert!(s.undo_history_clear(first).is_err());
        s.discard_parked(second).unwrap();
        assert!(s.undo_history_clear(second).is_err());
    }

    #[test]
    #[ignore = "synthetic history benchmark"]
    fn history_undo_sizes() {
        for size in [1000, 10000, 50000] {
            let mut s = svc();
            let rows: Vec<_> = (0..size)
                .map(|i| HistoryItemDto {
                    track: t(&(i % 1000).to_string()),
                    played_at: i,
                })
                .collect();
            s.restore_history(&rows).unwrap();
            for _ in 0..3 {
                let now = std::time::Instant::now();
                let handle = s.park_history().unwrap();
                let clear = now.elapsed();
                let now = std::time::Instant::now();
                s.undo_history_clear(handle).unwrap();
                println!("{size} rows: clear {clear:?}, undo {:?}", now.elapsed());
                assert_eq!(
                    s.snapshot().unwrap().history_count,
                    usize::try_from(size).unwrap()
                );
            }
        }
    }

    #[test]
    fn clearing_history_hands_back_what_it_removed_for_undo() {
        let mut s = svc();
        s.record_play(&t("a").into(), 10).unwrap();
        s.record_play(&t("b").into(), 20).unwrap();
        let cleared = s.clear_history().unwrap();
        assert_eq!(s.snapshot().unwrap().history_count, 0);
        s.restore_history(&cleared).unwrap();
        assert_eq!(
            s.history(10)
                .unwrap()
                .iter()
                .map(|h| h.played_at)
                .collect::<Vec<_>>(),
            [20, 10]
        );
    }

    #[test]
    fn an_unopenable_library_falls_back_to_memory_and_says_so() {
        let dir = std::env::temp_dir().join(format!("pyxee-svc-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.db");
        std::fs::write(
            &path,
            b"not a database, just text that is long enough to not look like an empty file",
        )
        .unwrap();
        let mut s = LibraryService::open_or_memory(Some(&path));
        assert!(s.error.as_deref().unwrap().contains("could not be read"));
        s.set_liked(&t("a"), true, 1).unwrap(); // still usable this session
        assert_eq!(s.snapshot().unwrap().error, s.error);
        assert!(LibraryService::open_or_memory(None).error.is_some());
    }

    #[test]
    fn home_surfaces_liked_and_played_songs() {
        let mut s = svc();
        s.set_liked(&t("liked"), true, 100).unwrap();
        s.record_play(&t("played").into(), 200).unwrap();
        let h = s.home(300).unwrap();
        assert_eq!(h.liked_count, 1);
        assert!(h.quick_picks.iter().any(|t| t.key == "yt:liked"));
        assert_eq!(h.recent[0].key, "yt:played");
    }
}
