use pyxee_core::{Album, Track};
use pyxee_library::{HistoryItem, Library, LibraryError, MAX_NAME_LEN, SmartList};

const DAY: i64 = 24 * 60 * 60 * 1000;

fn t(n: &str) -> Track {
    let mut t = Track::new(
        &format!("yt:{n}"),
        &format!("Title {n}"),
        &format!("Artist {n}"),
    );
    t.duration_ms = Some(200_000);
    t.thumbnail = Some(format!("https://img/{n}.jpg"));
    t
}
fn lib() -> Library {
    Library::open_in_memory().unwrap()
}
fn titles(l: &Library, id: i64) -> Vec<String> {
    l.playlist(id)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.track.title.clone())
        .collect()
}
fn names(tracks: &[Track]) -> Vec<String> {
    tracks.iter().map(|t| t.title.clone()).collect()
}

// ---------------------------------------------------------------- likes
#[test]
fn liking_is_idempotent_and_listed_newest_first() {
    let mut l = lib();
    assert!(l.like(&t("a"), 100).unwrap());
    assert!(l.like(&t("b"), 200).unwrap());
    assert!(!l.like(&t("a"), 300).unwrap(), "already liked");
    assert_eq!(
        names(&l.liked().unwrap()),
        ["Title b", "Title a"],
        "order is by when it was first liked"
    );
    assert!(l.is_liked("yt:a").unwrap());
    assert_eq!(l.liked_keys().unwrap(), ["yt:b", "yt:a"]);
}

#[test]
fn unliking_removes_only_that_song() {
    let mut l = lib();
    l.like(&t("a"), 1).unwrap();
    l.like(&t("b"), 2).unwrap();
    assert!(l.unlike("yt:a").unwrap());
    assert!(!l.unlike("yt:a").unwrap(), "second unlike is a no-op");
    assert!(!l.is_liked("yt:a").unwrap());
    assert_eq!(names(&l.liked().unwrap()), ["Title b"]);
}

#[test]
fn liking_remembers_the_song_details() {
    let mut l = lib();
    l.like(&t("a"), 1).unwrap();
    assert_eq!(l.liked().unwrap()[0], t("a"));
}

#[test]
fn a_better_later_description_of_a_song_updates_it_without_losing_known_fields() {
    let mut l = lib();
    l.like(&t("a"), 1).unwrap();
    let mut sparse = Track::new("yt:a", "Title a (remaster)", "Artist a");
    sparse.duration_ms = None;
    sparse.thumbnail = None;
    l.record_play(&sparse, 2).unwrap();
    let got = &l.liked().unwrap()[0];
    assert_eq!(got.title, "Title a (remaster)");
    assert_eq!(got.duration_ms, Some(200_000), "kept the known duration");
    assert!(got.thumbnail.is_some(), "kept the known artwork");
}

#[test]
fn saved_youtube_songs_are_listed_newest_first_and_a_cover_can_be_replaced() {
    let mut l = lib();
    l.like(&t("a"), 1).unwrap();
    l.record_play(&t("b"), 2).unwrap();
    l.record_play(&Track::new("file:/music/c.flac", "c", "C"), 3)
        .unwrap();
    let keys: Vec<String> = l
        .tracks_with_prefix("yt:")
        .unwrap()
        .into_iter()
        .map(|t| t.key)
        .collect();
    assert_eq!(
        keys,
        ["yt:b", "yt:a"],
        "only YouTube songs, the newest first"
    );
    assert!(
        l.set_cover("yt:a", "https://lh3.googleusercontent.com/new")
            .unwrap()
    );
    assert!(
        !l.set_cover("yt:a", "https://lh3.googleusercontent.com/new")
            .unwrap(),
        "unchanged"
    );
    assert!(
        !l.set_cover("yt:nothing", "https://x").unwrap(),
        "an unknown song is not added"
    );
    assert_eq!(
        l.liked().unwrap()[0].thumbnail.as_deref(),
        Some("https://lh3.googleusercontent.com/new")
    );
    // A prefix is matched literally, not as a pattern.
    assert_eq!(l.tracks_with_prefix("%").unwrap(), Vec::<Track>::new());
}

// ------------------------------------------------------------ playlists
#[test]
fn creating_a_playlist_keeps_the_given_order_and_repeats() {
    let mut l = lib();
    let id = l
        .create_playlist("  Road trip  ", &[t("a"), t("b"), t("a")], 10)
        .unwrap();
    let p = l.playlist(id).unwrap();
    assert_eq!(p.name, "Road trip", "name is trimmed");
    assert_eq!(titles(&l, id), ["Title a", "Title b", "Title a"]);
    assert_eq!((p.created_at, p.updated_at), (10, 10));
}

#[test]
fn names_must_be_one_to_one_hundred_characters() {
    let mut l = lib();
    assert!(matches!(
        l.create_playlist("   ", &[], 1),
        Err(LibraryError::InvalidName)
    ));
    assert!(matches!(
        l.create_playlist(&"x".repeat(MAX_NAME_LEN + 1), &[], 1),
        Err(LibraryError::InvalidName)
    ));
    assert!(
        l.create_playlist(&"é".repeat(MAX_NAME_LEN), &[], 1).is_ok(),
        "limit counts characters, not bytes"
    );
    let id = l.create_playlist("ok", &[], 1).unwrap();
    assert!(matches!(
        l.rename_playlist(id, "", 2),
        Err(LibraryError::InvalidName)
    ));
    assert_eq!(l.playlist(id).unwrap().name, "ok");
}

#[test]
fn renaming_changes_the_name_and_bumps_the_update_time() {
    let mut l = lib();
    let id = l.create_playlist("Old", &[], 10).unwrap();
    l.rename_playlist(id, "日本の音楽", 99).unwrap();
    let p = l.playlist(id).unwrap();
    assert_eq!((p.name.as_str(), p.updated_at), ("日本の音楽", 99));
    assert!(matches!(
        l.rename_playlist(777, "x", 1),
        Err(LibraryError::NotFound("playlist"))
    ));
}

#[test]
fn adding_skips_songs_already_there_and_repeats_in_the_request() {
    let mut l = lib();
    let id = l.create_playlist("P", &[t("a")], 1).unwrap();
    let r = l
        .add_to_playlist(id, &[t("a"), t("b"), t("b"), t("c")], 2)
        .unwrap();
    assert_eq!((r.added, r.skipped), (2, 2));
    assert_eq!(titles(&l, id), ["Title a", "Title b", "Title c"]);
    assert!(matches!(
        l.add_to_playlist(42, &[t("a")], 3),
        Err(LibraryError::NotFound("playlist"))
    ));
}

#[test]
fn the_playlist_list_shows_counts_covers_and_most_recent_first() {
    let mut l = lib();
    let old = l.create_playlist("Old", &[t("a"), t("b")], 10).unwrap();
    let new = l.create_playlist("New", &[], 20).unwrap();
    let list = l.playlists().unwrap();
    assert_eq!(list.iter().map(|p| p.id).collect::<Vec<_>>(), [new, old]);
    assert_eq!(list[1].track_count, 2);
    assert_eq!(
        list[1].thumbnail.as_deref(),
        Some("https://img/a.jpg"),
        "cover = first track"
    );
    assert_eq!(list[0].thumbnail, None);
    l.add_to_playlist(old, &[t("z")], 30).unwrap();
    assert_eq!(
        l.playlists().unwrap()[0].id,
        old,
        "editing moves it to the top"
    );
}

#[test]
fn deleting_then_restoring_brings_back_everything() {
    let mut l = lib();
    let id = l
        .create_playlist("Keep me", &[t("a"), t("b"), t("c")], 5)
        .unwrap();
    l.add_to_playlist(id, &[t("d")], 6).unwrap();
    let snap = l.delete_playlist(id).unwrap();
    assert!(matches!(
        l.playlist(id),
        Err(LibraryError::NotFound("playlist"))
    ));
    assert_eq!(
        l.playlists().unwrap(),
        [] as [pyxee_library::PlaylistSummary; 0]
    );
    l.restore_playlist(&snap).unwrap();
    let p = l.playlist(id).unwrap();
    assert_eq!(
        (p.name.as_str(), p.created_at, p.updated_at),
        ("Keep me", 5, 6)
    );
    assert_eq!(titles(&l, id), ["Title a", "Title b", "Title c", "Title d"]);
    assert!(matches!(
        l.delete_playlist(999),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn removing_an_entry_closes_the_gap_and_undo_puts_it_back_in_place() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("c"), t("d")], 1)
        .unwrap();
    let b = l.playlist(id).unwrap().entries[1].entry_id;
    let removed = l.remove_entry(b, 2).unwrap();
    assert_eq!(
        (removed.position, removed.track.title.as_str()),
        (1, "Title b")
    );
    assert_eq!(titles(&l, id), ["Title a", "Title c", "Title d"]);
    l.restore_entry(&removed, 3).unwrap();
    assert_eq!(titles(&l, id), ["Title a", "Title b", "Title c", "Title d"]);
    assert!(matches!(
        l.remove_entry(123_456, 4),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn several_entries_go_together_all_or_none_and_undo_puts_each_back_in_place() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("c"), t("d"), t("e")], 1)
        .unwrap();
    let ids: Vec<i64> = l
        .playlist(id)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.entry_id)
        .collect();
    let removed = l.remove_entries(&[ids[3], ids[1], ids[4]], 2).unwrap();
    assert_eq!(titles(&l, id), ["Title a", "Title c"]);
    let back = l.restore_entries(&removed, 3).unwrap();
    assert_eq!(back, [ids[3], ids[1], ids[4]]);
    assert_eq!(
        titles(&l, id),
        ["Title a", "Title b", "Title c", "Title d", "Title e"]
    );
    // One that is gone fails them all: nothing is removed.
    assert!(matches!(
        l.remove_entries(&[ids[0], 123_456], 4),
        Err(LibraryError::NotFound(_))
    ));
    assert_eq!(titles(&l, id).len(), 5);
}

#[test]
fn restoring_an_entry_clamps_if_the_playlist_shrank_meanwhile() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("c")], 1)
        .unwrap();
    let c = l.playlist(id).unwrap().entries[2].entry_id;
    let removed = l.remove_entry(c, 2).unwrap();
    let a = l.playlist(id).unwrap().entries[0].entry_id;
    l.remove_entry(a, 3).unwrap();
    l.restore_entry(&removed, 4).unwrap();
    assert_eq!(titles(&l, id), ["Title b", "Title c"]);
}

#[test]
fn the_same_song_twice_is_two_independent_entries() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("a")], 1)
        .unwrap();
    let last = l.playlist(id).unwrap().entries[2].entry_id;
    l.remove_entry(last, 2).unwrap();
    assert_eq!(titles(&l, id), ["Title a", "Title b"]);
}

#[test]
fn moving_entries_matches_dragging_in_a_list() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("c"), t("d")], 1)
        .unwrap();
    let e = |l: &Library, i: usize| l.playlist(id).unwrap().entries[i].entry_id;
    l.move_entry(e(&l, 0), 2, 2).unwrap();
    assert_eq!(titles(&l, id), ["Title b", "Title c", "Title a", "Title d"]);
    l.move_entry(e(&l, 3), 0, 3).unwrap();
    assert_eq!(titles(&l, id), ["Title d", "Title b", "Title c", "Title a"]);
    l.move_entry(e(&l, 1), 1, 4).unwrap(); // no-op
    assert_eq!(titles(&l, id), ["Title d", "Title b", "Title c", "Title a"]);
    l.move_entry(e(&l, 0), 99, 5).unwrap(); // clamped to the end
    assert_eq!(titles(&l, id), ["Title b", "Title c", "Title a", "Title d"]);
}

#[test]
fn entries_keep_when_they_were_added_and_undo_gives_back_their_ids_and_times() {
    let mut l = lib();
    let id = l.create_playlist("P", &[t("a"), t("b")], 10).unwrap();
    l.add_to_playlist(id, &[t("c")], 20).unwrap();
    let before = l.playlist(id).unwrap().entries;
    let added: Vec<_> = before.iter().map(|e| e.added_at).collect();
    assert_eq!(added, [Some(10), Some(10), Some(20)]);
    // A removed entry comes back as itself.
    let removed = l.remove_entry(before[1].entry_id, 30).unwrap();
    l.restore_entry(&removed, 31).unwrap();
    assert_eq!(l.playlist(id).unwrap().entries, before);
    // So does a deleted playlist.
    let snap = l.delete_playlist(id).unwrap();
    l.restore_playlist(&snap).unwrap();
    assert_eq!(l.playlist(id).unwrap().entries, before);
    // A song first put in a playlist came into the library then.
    let saved = l.saved_songs().unwrap();
    assert_eq!(saved[0].track.key, "yt:c");
    assert_eq!(saved[0].added_at, 20);
}

#[test]
fn an_entry_id_taken_meanwhile_is_not_reused_on_undo() {
    let mut l = lib();
    let id = l.create_playlist("P", &[t("a")], 1).unwrap();
    let a = l.playlist(id).unwrap().entries[0].clone();
    let removed = l.remove_entry(a.entry_id, 2).unwrap();
    l.restore_entry(&removed, 3).unwrap();
    // Undo pressed twice: the second copy gets an id of its own.
    let again = l.restore_entry(&removed, 4).unwrap();
    assert_ne!(again, a.entry_id);
    assert_eq!(titles(&l, id), ["Title a", "Title a"]);
}

#[test]
fn a_playlist_takes_a_new_order_and_gives_back_the_old_one() {
    let mut l = lib();
    let id = l
        .create_playlist("P", &[t("a"), t("b"), t("c"), t("d")], 1)
        .unwrap();
    let ids: Vec<i64> = l
        .playlist(id)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.entry_id)
        .collect();
    let old = l
        .set_playlist_order(id, &[ids[3], ids[1], 999, ids[3], ids[0]], 2)
        .unwrap();
    assert_eq!(old, ids);
    // Unknown and repeated ids are passed over; the one left out follows.
    assert_eq!(titles(&l, id), ["Title d", "Title b", "Title a", "Title c"]);
    assert_eq!(l.playlist(id).unwrap().updated_at, 2);
    l.set_playlist_order(id, &old, 3).unwrap();
    assert_eq!(titles(&l, id), ["Title a", "Title b", "Title c", "Title d"]);
    // Positions stay usable for the edits that rely on them.
    let d = l.playlist(id).unwrap().entries[3].entry_id;
    l.move_entry(d, 0, 4).unwrap();
    assert_eq!(titles(&l, id), ["Title d", "Title a", "Title b", "Title c"]);
    assert!(matches!(
        l.set_playlist_order(999, &[], 5),
        Err(LibraryError::NotFound(_))
    ));
}

#[test]
fn adding_another_version_of_a_song_is_named_but_still_added() {
    let mut l = lib();
    let song = Track::new("yt:song", "A Thousand Miles", "Vanessa Carlton");
    let id = l.create_playlist("P", &[song], 1).unwrap();
    let video = Track::new(
        "yt:video",
        "Vanessa Carlton - A Thousand Miles (Official Video)",
        "VanessaCarltonVEVO",
    );
    let live = Track::new("yt:live", "A Thousand Miles (Live)", "Vanessa Carlton");
    let r = l.add_to_playlist(id, &[video.clone(), live], 2).unwrap();
    assert_eq!(r.added, 2);
    assert_eq!(r.versions, std::slice::from_ref(&video.title));
    // The same listing again is a repeat, not a version.
    let r = l.add_to_playlist(id, &[video], 3).unwrap();
    assert_eq!((r.added, r.skipped, r.versions.len()), (0, 1, 0));
}

#[test]
fn positions_stay_contiguous_after_many_edits() {
    let mut l = lib();
    let id = l
        .create_playlist(
            "P",
            &(0..8).map(|i| t(&i.to_string())).collect::<Vec<_>>(),
            1,
        )
        .unwrap();
    for step in 0..30usize {
        let entries = l.playlist(id).unwrap().entries;
        let pick = entries[step * 7 % entries.len()].entry_id;
        if step % 3 == 0 {
            let r = l.remove_entry(pick, step as i64).unwrap();
            l.restore_entry(&r, step as i64).unwrap();
        } else {
            l.move_entry(pick, step * 5 % entries.len(), step as i64)
                .unwrap();
        }
    }
    let mut got = titles(&l, id);
    got.sort();
    let mut want: Vec<String> = (0..8).map(|i| format!("Title {i}")).collect();
    want.sort();
    assert_eq!(got, want, "nothing lost or duplicated");
}

// -------------------------------------------------------------- history
#[test]
fn history_lists_every_play_newest_first_and_recent_tracks_are_distinct() {
    let mut l = lib();
    for (n, at) in [("a", 1), ("b", 2), ("a", 3), ("c", 4)] {
        l.record_play(&t(n), at).unwrap();
    }
    let h = l.history(10).unwrap();
    assert_eq!(
        h.iter().map(|i| i.track.title.as_str()).collect::<Vec<_>>(),
        ["Title c", "Title a", "Title b", "Title a"]
    );
    assert_eq!(
        names(&l.recent_tracks(10).unwrap()),
        ["Title c", "Title a", "Title b"]
    );
    assert_eq!(l.history(2).unwrap().len(), 2);
    assert_eq!(l.history_count().unwrap(), 4);
}

#[test]
fn clearing_history_can_be_undone_with_original_times() {
    let mut l = lib();
    l.record_play(&t("a"), 100).unwrap();
    l.record_play(&t("b"), 200).unwrap();
    let before = l.history(10).unwrap();
    l.park_history().unwrap();
    assert_eq!(l.history_count().unwrap(), 0);
    l.unpark_history().unwrap();
    assert_eq!(l.history(10).unwrap(), before);
    assert_eq!(
        l.history(10)
            .unwrap()
            .iter()
            .map(|h: &HistoryItem| h.played_at)
            .collect::<Vec<_>>(),
        [200, 100]
    );
}

#[test]
fn cleared_history_does_not_stay_in_the_write_ahead_log() {
    let dir = std::env::temp_dir().join(format!("pyxee-wal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.db");
    let wal = dir.join("library.db-wal");
    let mut l = Library::open(&path).unwrap();
    for i in 0..50 {
        l.record_play(&t(&i.to_string()), i).unwrap();
    }
    l.park_history().unwrap();
    assert!(
        std::fs::metadata(&wal).unwrap().len() > 0,
        "the plays went through the log"
    );
    l.discard_parked_history().unwrap();
    assert_eq!(
        std::fs::metadata(&wal).map_or(0, |m| m.len()),
        0,
        "the log was emptied"
    );
    assert_eq!(l.history_count().unwrap(), 0);
    drop(l);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn removing_one_song_from_history_forgets_all_its_plays_and_can_be_undone() {
    let mut l = lib();
    for (n, at) in [("a", 1), ("b", 2), ("a", 3), ("c", 4)] {
        l.record_play(&t(n), at).unwrap();
    }
    let before = l.history(10).unwrap();
    let removed = l.remove_from_history("yt:a").unwrap();
    assert_eq!(
        removed.iter().map(|h| h.played_at).collect::<Vec<_>>(),
        [3, 1]
    );
    assert_eq!(names(&l.recent_tracks(10).unwrap()), ["Title c", "Title b"]);
    assert_eq!(l.history_count().unwrap(), 2);
    assert_eq!(
        l.remove_from_history("yt:a").unwrap(),
        [] as [pyxee_library::HistoryItem; 0]
    );
    l.restore_history(&removed).unwrap();
    assert_eq!(l.history(10).unwrap(), before);
}

// ----------------------------------------------------------------- home
// ---------------------------------------------------------------- made from your listening
#[test]
fn smart_lists_come_from_the_library_and_the_history() {
    let mut l = lib();
    let now = 400 * DAY;
    // a: played 3 times long ago; b: played twice lately; c: once; d: liked, never played; e: in a playlist.
    for at in [1, 2, 3] {
        l.record_play(&t("a"), at * DAY).unwrap();
    }
    l.record_play(&t("b"), now - DAY).unwrap();
    l.record_play(&t("b"), now - 2 * DAY).unwrap();
    l.record_play(&t("c"), now - DAY).unwrap();
    l.like(&t("a"), 10 * DAY).unwrap();
    l.like(&t("d"), 20 * DAY).unwrap();
    l.create_playlist("P", &[t("e")], 30 * DAY).unwrap();
    let list = |l: &Library, which| names(&l.smart_list(which, now).unwrap());
    assert_eq!(list(&l, SmartList::MostPlayed), ["Title a", "Title b"]);
    assert_eq!(list(&l, SmartList::Forgotten), ["Title a"]);
    assert_eq!(list(&l, SmartList::LikedUnplayed), ["Title d"]);
    assert_eq!(
        list(&l, SmartList::RecentlyAdded),
        ["Title e", "Title d", "Title a"]
    );
    // Played again: no longer forgotten, and no longer unplayed.
    l.record_play(&t("a"), now).unwrap();
    l.record_play(&t("d"), now).unwrap();
    assert_eq!(list(&l, SmartList::Forgotten), Vec::<String>::new());
    assert_eq!(list(&l, SmartList::LikedUnplayed), Vec::<String>::new());
    assert_eq!(list(&l, SmartList::MostPlayed)[0], "Title a");
}

#[test]
fn a_review_ranks_songs_artists_and_albums_and_counts_each_month() {
    let mut l = lib();
    let song = |n: &str, artist: &str, album: Option<&str>| {
        let mut x = t(n);
        x.artist = artist.into();
        x.album = album.map(|a| Album {
            title: a.into(),
            id: None,
        });
        x
    };
    let a1 = song("a1", "Ann", Some("Blue"));
    let a2 = song("a2", "ann", Some("Blue"));
    let b1 = song("b1", "Bob", None);
    let u1 = song("u1", "Unknown artist", Some("Ghost"));
    // Bounds: three "months" of 10 days each, from day 10 to day 40.
    let bounds = [10 * DAY, 20 * DAY, 30 * DAY, 40 * DAY];
    l.record_play(&a1, 5 * DAY).unwrap(); // before the span
    for (track, day) in [
        (&b1, 11),
        (&a1, 12),
        (&a2, 13),
        (&a2, 21),
        (&a2, 22),
        (&u1, 35),
    ] {
        l.record_play(track, day * DAY).unwrap();
    }
    l.record_play(&b1, 40 * DAY).unwrap(); // the end is not in it
    let r = l.review(&bounds).unwrap();
    assert_eq!((r.plays, r.songs, r.listened_ms), (6, 4, 6 * 200_000));
    assert_eq!(r.first_play, Some(5 * DAY));
    let months: Vec<usize> = r.stretches.iter().map(|s| s.plays).collect();
    assert_eq!(months, [3, 2, 1]);
    let ranked = |v: &[pyxee_library::Ranked]| -> Vec<(String, usize, String)> {
        v.iter()
            .map(|x| (x.name.clone(), x.plays, x.track.key.clone()))
            .collect()
    };
    assert_eq!(
        ranked(&r.top_songs),
        [
            ("Title a2".into(), 3, "yt:a2".into()),
            ("Title b1".into(), 1, "yt:b1".into()),
            ("Title a1".into(), 1, "yt:a1".into()),
            ("Title u1".into(), 1, "yt:u1".into()),
        ]
    );
    // "Ann" and "ann" are one artist, shown as first heard, with her most played song; an unknown artist ranks nowhere.
    assert_eq!(
        ranked(&r.top_artists),
        [
            ("Ann".into(), 4, "yt:a2".into()),
            ("Bob".into(), 1, "yt:b1".into())
        ]
    );
    // An album is the same title by the same artist; a song with no album is in none.
    assert_eq!(
        ranked(&r.top_albums),
        [
            ("Blue".into(), 4, "yt:a2".into()),
            ("Ghost".into(), 1, "yt:u1".into())
        ]
    );
    assert_eq!(l.review(&[]).unwrap(), pyxee_library::Review::default());
}

// ---------------------------------------------------------------- saved releases
fn release(id: &str, title: &str, at: i64) -> pyxee_library::SavedRelease {
    pyxee_library::SavedRelease {
        id: id.into(),
        title: title.into(),
        artist: "Radiohead".into(),
        subtitle: "Album · 1997".into(),
        thumbnail: Some(format!("https://img/{id}.jpg")),
        saved_at: at,
    }
}

#[test]
fn a_release_is_saved_once_listed_newest_first_and_undo_brings_it_back_as_it_was() {
    let mut l = lib();
    assert!(
        l.save_release(&release("OLAK5uy_ok", "OK Computer", 10))
            .unwrap()
    );
    assert!(l.save_release(&release("PLmix", "Mix", 20)).unwrap());
    // Saved again with a new title and no cover: the title changes, the cover and the first time stay.
    let mut again = release("OLAK5uy_ok", "OK Computer OKNOTOK", 30);
    again.thumbnail = None;
    assert!(!l.save_release(&again).unwrap());
    let saved = l.saved_releases().unwrap();
    let shown: Vec<_> = saved
        .iter()
        .map(|r| (r.title.as_str(), r.saved_at))
        .collect();
    assert_eq!(shown, [("Mix", 20), ("OK Computer OKNOTOK", 10)]);
    assert_eq!(
        saved[1].thumbnail.as_deref(),
        Some("https://img/OLAK5uy_ok.jpg")
    );
    let gone = l.forget_release("OLAK5uy_ok").unwrap().unwrap();
    assert_eq!(l.saved_releases().unwrap().len(), 1);
    assert_eq!(l.forget_release("OLAK5uy_ok").unwrap(), None);
    l.save_release(&gone).unwrap();
    assert_eq!(l.saved_releases().unwrap()[1], gone);
    // Nothing nameless; long text is cut.
    assert!(l.save_release(&release("PLx", "  ", 1)).is_err());
    l.save_release(&release("PLlong", &"x".repeat(400), 40))
        .unwrap();
    assert_eq!(l.saved_releases().unwrap()[0].title.chars().count(), 300);
}

#[test]
fn quick_picks_favour_often_played_and_liked_songs_and_ignore_the_rest() {
    let mut l = lib();
    let now = 100 * DAY;
    for _ in 0..5 {
        l.record_play(&t("often"), now - DAY).unwrap();
    }
    l.record_play(&t("once"), now - 2 * DAY).unwrap();
    l.like(&t("liked-only"), now - 50 * DAY).unwrap();
    l.record_play(&t("ancient"), now - 90 * DAY).unwrap(); // outside the window, not liked
    let h = l.home(now, 10).unwrap();
    let keys: Vec<_> = h.quick_picks.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["yt:often", "yt:liked-only", "yt:once"]);
    assert_eq!(h.liked_count, 1);
    assert!(
        h.recent.iter().any(|t| t.key == "yt:ancient"),
        "recently played is just the latest plays"
    );
}

#[test]
fn quick_picks_respect_the_limit_and_are_empty_for_a_new_library() {
    let mut l = lib();
    assert_eq!(
        l.home(10 * DAY, 5).unwrap().quick_picks,
        [] as [pyxee_core::Track; 0]
    );
    for i in 0..10 {
        l.record_play(&t(&i.to_string()), 9 * DAY + i).unwrap();
    }
    assert_eq!(l.home(10 * DAY, 4).unwrap().quick_picks.len(), 4);
}

#[test]
fn a_recent_play_outranks_an_equally_played_old_one() {
    let mut l = lib();
    let now = 60 * DAY;
    l.record_play(&t("old"), now - 29 * DAY).unwrap();
    l.record_play(&t("new"), now - DAY).unwrap();
    let keys: Vec<_> = l
        .home(now, 5)
        .unwrap()
        .quick_picks
        .into_iter()
        .map(|t| t.key)
        .collect();
    assert_eq!(keys, ["yt:new", "yt:old"]);
}

// ---------------------------------------------------------- persistence
#[test]
fn everything_survives_closing_and_reopening_the_file() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("nested").join("library.db");
    {
        let mut l = Library::open(&path).unwrap();
        l.like(&t("a"), 1).unwrap();
        let id = l.create_playlist("Mine", &[t("a"), t("b")], 2).unwrap();
        l.record_play(&t("b"), 3).unwrap();
        assert_eq!(id, 1);
    }
    let l = Library::open(&path).unwrap();
    assert_eq!(names(&l.liked().unwrap()), ["Title a"]);
    assert_eq!(titles(&l, 1), ["Title a", "Title b"]);
    assert_eq!(l.history_count().unwrap(), 1);
    let again = Library::open(&path).unwrap(); // opening again must not re-run migrations or fail
    assert_eq!(again.playlists().unwrap().len(), 1);
}

#[test]
fn a_library_from_a_newer_version_is_refused_and_left_untouched() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-newer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("library.db");
    {
        let mut l = Library::open(&path).unwrap();
        l.like(&t("a"), 1).unwrap();
    }
    {
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.pragma_update(None, "user_version", 99).unwrap();
    }
    let err = Library::open(&path).err().expect("must not open");
    assert!(
        matches!(err, LibraryError::NewerVersion { found: 99, .. }),
        "{err}"
    );
    assert!(err.to_string().contains("newer Pyxee"), "{err}");
    let raw = rusqlite::Connection::open(&path).unwrap();
    let v: i64 = raw
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 99, "the file must not be changed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_is_not_a_database_is_a_clear_error_not_a_panic() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.db");
    std::fs::write(
        &path,
        b"this is definitely not sqlite, it is just some text padding it out to be long enough",
    )
    .unwrap();
    let err = Library::open(&path).err().expect("must not open");
    assert!(
        err.to_string().contains("library could not be read"),
        "{err}"
    );
}

#[test]
fn a_liked_song_saved_as_unknown_artist_learns_its_artist_length_and_cover() {
    let mut l = lib();
    let mut song = Track::new("yt:u", "Neon Harbor", pyxee_core::UNKNOWN_ARTIST);
    song.duration_ms = None;
    l.like(&song, 1).unwrap();
    let mut known = song.clone();
    known.artist = "Lowtide".into();
    known.duration_ms = Some(213_500);
    known.thumbnail = Some("https://big/cover.jpg".into());
    assert!(l.refresh_track(&known).unwrap());
    assert!(
        !l.refresh_track(&known).unwrap(),
        "second time nothing changes"
    );
    let back = &l.liked().unwrap()[0];
    assert_eq!(back, &known);
}

#[test]
fn refreshing_never_adds_a_song_and_a_later_unknown_artist_never_erases_a_known_one() {
    let mut l = lib();
    let ghost = t("ghost");
    assert!(!l.refresh_track(&ghost).unwrap());
    assert_eq!(l.liked().unwrap(), [] as [pyxee_core::Track; 0]);

    l.like(&t("a"), 1).unwrap();
    let mut again = t("a");
    again.artist = pyxee_core::UNKNOWN_ARTIST.into(); // e.g. liked again from a search row
    l.record_play(&again, 2).unwrap();
    assert_eq!(l.liked().unwrap()[0].artist, "Artist a");
}

#[test]
fn a_version_1_library_gains_the_history_index_and_keeps_its_data() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-v1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.db");
    {
        let mut l = Library::open(&path).unwrap();
        l.record_play(&t("a"), 5).unwrap();
    }
    {
        // Take it back to what a 0.4.7 build wrote: version 1 and no index.
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.execute_batch(
            "DROP INDEX idx_history_track;
             ALTER TABLE tracks DROP COLUMN album; ALTER TABLE tracks DROP COLUMN album_id;
             ALTER TABLE playlist_entries DROP COLUMN added_at; DROP TABLE saved_releases;
             DROP TABLE picks_hidden; DROP TABLE playlist_identity;",
        )
        .unwrap();
        raw.pragma_update(None, "user_version", 1).unwrap();
    }
    let l = Library::open(&path).unwrap();
    assert_eq!(l.history_count().unwrap(), 1, "nothing is lost");
    drop(l);
    let raw = rusqlite::Connection::open(&path).unwrap();
    let v: i64 = raw
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 7);
    let n: i64 = raw
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'idx_history_track'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1, "the index exists after the upgrade");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restored_playlist_keeps_the_name_rule_of_a_created_one() {
    let mut l = lib();
    let id = l.create_playlist("Keep me", &[t("a")], 5).unwrap();
    let good = l.delete_playlist(id).unwrap();
    for bad in ["", "   ", &"x".repeat(MAX_NAME_LEN + 1)] {
        let mut snap = good.clone();
        snap.name = bad.to_string();
        assert!(
            matches!(l.restore_playlist(&snap), Err(LibraryError::InvalidName)),
            "{bad:?}"
        );
    }
    assert!(
        l.playlists().unwrap().is_empty(),
        "a refused restore adds nothing"
    );
    let mut padded = good;
    padded.name = "  Keep me  ".into();
    l.restore_playlist(&padded).unwrap();
    assert_eq!(l.playlist(id).unwrap().name, "Keep me");
}

#[test]
fn opening_the_library_forgets_songs_nothing_refers_to_and_keeps_the_rest() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-prune-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("library.db");
    let titles = |path: &std::path::Path| -> Vec<String> {
        let c = rusqlite::Connection::open(path).unwrap();
        let mut st = c.prepare("SELECT key FROM tracks ORDER BY key").unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let mut lib = Library::open(&path).unwrap();
    lib.record_play(&t("played"), 1).unwrap();
    lib.like(&t("liked"), 2).unwrap();
    lib.create_playlist("Mix", &[t("listed")], 3).unwrap();
    lib.record_play(&t("kept"), 4).unwrap();
    let cleared = lib.remove_from_history(&t("played").key).unwrap();
    // Still there for the Undo of this session.
    assert_eq!(titles(&path).len(), 4);
    drop(lib);
    let mut lib = Library::open(&path).unwrap();
    assert_eq!(
        titles(&path),
        [t("kept").key, t("liked").key, t("listed").key]
    );
    // An Undo held across a restart still works: it writes the song's details again.
    lib.restore_history(&cleared).unwrap();
    assert_eq!(titles(&path).len(), 4);
    drop(lib);
    let _ = std::fs::remove_dir_all(&dir);
}

fn on(t: Track, title: &str, id: Option<&str>) -> Track {
    Track {
        album: Some(Album {
            title: title.into(),
            id: id.map(str::to_string),
        }),
        ..t
    }
}

#[test]
fn a_version_2_library_gains_albums_and_keeps_its_songs() {
    let dir = std::env::temp_dir().join(format!("pyxee-lib-v2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.db");
    {
        let mut l = Library::open(&path).unwrap();
        l.like(&t("a"), 5).unwrap();
    }
    {
        // What 0.9.4 wrote: version 2, no album columns.
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.execute_batch(
            "ALTER TABLE tracks DROP COLUMN album; ALTER TABLE tracks DROP COLUMN album_id;
             ALTER TABLE playlist_entries DROP COLUMN added_at; DROP TABLE saved_releases;
             DROP TABLE picks_hidden; DROP TABLE playlist_identity;",
        )
        .unwrap();
        raw.pragma_update(None, "user_version", 2).unwrap();
    }
    let mut l = Library::open(&path).unwrap();
    let liked = l.liked().unwrap();
    assert_eq!(names(&liked), ["Title a"], "nothing is lost");
    assert_eq!(liked[0].album, None, "an old song has no album yet");
    assert!(
        l.set_album(
            "yt:a",
            &Album {
                title: "First".into(),
                id: Some("MPREb_1".into())
            }
        )
        .unwrap()
    );
    assert_eq!(
        l.liked().unwrap()[0]
            .album
            .as_ref()
            .map(|a| a.title.as_str()),
        Some("First")
    );
    drop(l);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_songs_album_is_kept_and_only_replaced_by_another_named_one() {
    let mut l = lib();
    l.like(&on(t("a"), "Kid A", Some("MPREb_kida")), 1).unwrap();
    // Listed again without its album (a radio row, a video): the album stays.
    l.record_play(&t("a"), 2).unwrap();
    let a = l.liked().unwrap()[0].album.clone().unwrap();
    assert_eq!(
        (a.title.as_str(), a.id.as_deref()),
        ("Kid A", Some("MPREb_kida"))
    );
    // Listed with another album (the song version's release): both title and id move together.
    l.record_play(&on(t("a"), "Kid A Mnesia", None), 3).unwrap();
    let a = l.liked().unwrap()[0].album.clone().unwrap();
    assert_eq!((a.title.as_str(), a.id.as_deref()), ("Kid A Mnesia", None));
    // A blank title is no album.
    l.record_play(&on(t("a"), "  ", Some("MPREb_x")), 4)
        .unwrap();
    assert_eq!(
        l.liked().unwrap()[0].album.as_ref().unwrap().title,
        "Kid A Mnesia"
    );
    assert!(
        !l.set_album(
            "yt:a",
            &Album {
                title: " ".into(),
                id: None
            }
        )
        .unwrap()
    );
    assert!(
        !l.set_album(
            "yt:nobody",
            &Album {
                title: "X".into(),
                id: None
            }
        )
        .unwrap()
    );
}

#[test]
fn refreshing_a_song_learns_its_album_but_never_forgets_one() {
    let mut l = lib();
    l.like(&t("a"), 1).unwrap();
    assert!(
        l.refresh_track(&on(t("a"), "Amnesiac", Some("MPREb_am")))
            .unwrap()
    );
    assert!(
        !l.refresh_track(&on(t("a"), "Amnesiac", Some("MPREb_am")))
            .unwrap(),
        "nothing new"
    );
    assert!(
        !l.refresh_track(&t("a")).unwrap(),
        "no album named: the stored one stays"
    );
    assert_eq!(
        l.liked().unwrap()[0].album.as_ref().unwrap().id.as_deref(),
        Some("MPREb_am")
    );
}

#[test]
fn saved_songs_are_the_liked_and_playlisted_ones_newest_first() {
    let mut l = lib();
    l.like(&t("liked"), 300).unwrap();
    l.create_playlist("Road", &[t("listed"), t("liked")], 100)
        .unwrap();
    l.create_playlist("Later", &[t("listed")], 200).unwrap();
    l.record_play(&t("played"), 400).unwrap();
    let saved = l.saved_songs().unwrap();
    let got: Vec<(&str, i64)> = saved
        .iter()
        .map(|s| (s.track.key.as_str(), s.added_at))
        .collect();
    // Liked: when it was liked. In playlists only: when the first playlist holding it was made. Only played: absent.
    assert_eq!(got, [("yt:liked", 300), ("yt:listed", 100)]);
}

// ---------------------------------------------------------------- backup

fn filled() -> Library {
    let mut l = lib();
    let mut with_album = t("a");
    with_album.album = Some(Album {
        title: "OK Computer".into(),
        id: Some("MPREb_ok".into()),
    });
    l.like(&with_album, 10).unwrap();
    l.like(&t("b"), 20).unwrap();
    let id = l.create_playlist("Road", &[t("c"), t("a")], 30).unwrap();
    l.create_playlist("Empty", &[], 31).unwrap();
    l.add_to_playlist(id, &[t("d")], 40).unwrap();
    l.record_play(&t("b"), 50).unwrap();
    l.record_play(&t("b"), 60).unwrap();
    l.record_play(&t("e"), 70).unwrap();
    l.save_release(&release("OLAK5uy_x", "Kid A", 80)).unwrap();
    l
}

#[test]
fn a_backup_restored_elsewhere_is_the_same_library() {
    let from = filled();
    let backup = from.backup(1_000).unwrap();
    let s = backup.summary();
    assert_eq!(
        (
            s.made_at,
            s.likes,
            s.playlists,
            s.playlist_songs,
            s.plays,
            s.saved_releases
        ),
        (1_000, 2, 2, 3, 3, 1)
    );
    // Through its file, as it travels.
    let read = pyxee_library::Backup::from_json(&backup.to_json()).unwrap();
    assert_eq!(read, backup);

    let mut to = lib();
    to.like(&t("z"), 5).unwrap();
    to.create_playlist("Old", &[t("z")], 6).unwrap();
    to.restore(&read).unwrap();
    let again = to.backup(1_000).unwrap();
    assert_eq!(again, backup);
    // What the pages read agrees: the likes, the playlists in order with their songs, the albums, the history.
    assert_eq!(to.liked_keys().unwrap(), from.liked_keys().unwrap());
    let names: Vec<String> = to
        .playlists()
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"Road".to_string()) && names.contains(&"Empty".to_string()));
    assert_eq!(to.history(10).unwrap().len(), 3);
    assert_eq!(to.saved_releases().unwrap()[0].title, "Kid A");
}

#[test]
fn backup_preserves_duplicate_playlist_identities_hidden_picks_and_undo_across_restart() {
    let path = std::env::temp_dir().join(format!("pyxee-restore-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut l = Library::open(&path).unwrap();
    let a = l.create_playlist("Same", &[t("a")], 1).unwrap();
    let b = l.create_playlist("Same", &[t("b")], 1).unwrap();
    let before = l.backup(2).unwrap();
    l.hide_from_picks("yt:a", 3).unwrap();
    let hidden = l.backup(4).unwrap();
    assert_eq!(hidden.hidden_picks.len(), 1);
    l.restore(&before).unwrap();
    assert_eq!(l.backup(5).unwrap().hidden_picks, []);
    assert_eq!(titles(&l, a), ["Title a"]);
    assert_eq!(titles(&l, b), ["Title b"]);
    let mut foreign = lib();
    foreign.create_playlist("Same", &[t("x")], 1).unwrap();
    l.restore(&foreign.backup(6).unwrap()).unwrap();
    assert!(l.playlist(a).is_err() && l.knows_playlist(a).unwrap());
    assert!(l.playlist(b).is_err() && l.knows_playlist(b).unwrap());
    drop(l);
    let mut l = Library::open(&path).unwrap();
    l.restore(&hidden).unwrap();
    assert_eq!(titles(&l, a), ["Title a"]);
    assert_eq!(titles(&l, b), ["Title b"]);
    assert_eq!(l.backup(4).unwrap(), hidden);
    let mut invalid = hidden.clone();
    invalid.playlists[0].token = invalid.playlists[1].token.clone();
    assert!(l.restore(&invalid).is_err());
    assert_eq!(l.backup(4).unwrap(), hidden);
    // Old backups have no stable identity. Never guess from a matching name.
    let mut legacy = serde_json::to_value(&before).unwrap();
    legacy["format"] = 1.into();
    legacy.as_object_mut().unwrap().remove("hidden_picks");
    for p in legacy["playlists"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("token");
    }
    l.restore(&pyxee_library::Backup::from_json(&legacy.to_string()).unwrap())
        .unwrap();
    assert!(l.playlist(a).is_err());
    assert_eq!(l.playlists().unwrap().len(), 2);
    drop(l);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_backup_that_does_not_hold_together_changes_nothing() {
    let mut l = filled();
    let before = l.backup(1).unwrap();
    let mut bad = before.clone();
    bad.likes.push(pyxee_library::BackupLike {
        key: "yt:nowhere".into(),
        liked_at: 1,
    });
    let e = l.restore(&bad).unwrap_err().to_string();
    assert!(
        e.contains("a like names a song it does not list (yt:nowhere)"),
        "{e}"
    );
    let mut unnamed = before.clone();
    unnamed.playlists[0].name = "  ".into();
    assert!(matches!(
        l.restore(&unnamed),
        Err(LibraryError::InvalidBackup(_))
    ));
    assert_eq!(l.backup(1).unwrap(), before);
}

#[test]
fn a_backup_from_a_file_keeps_only_what_can_be_trusted() {
    let mut backup = filled().backup(1).unwrap();
    let good = "https://i.ytimg.com/vi/a/hqdefault.jpg";
    backup.tracks[0].thumbnail = Some(good.into());
    backup.tracks[1].thumbnail = Some("file://evil-host/share/x.jpg".into());
    backup.tracks[2].title = "x".repeat(5000);
    if let Some(album) = backup.tracks.iter_mut().find_map(|t| t.album.as_mut()) {
        album.id = Some("MPREb_ok\"/../x".into());
    }
    backup.saved_releases[0].thumbnail = Some("javascript:alert(1)".into());
    let mut odd = backup.saved_releases[0].clone();
    odd.id = "../../etc".into();
    backup.saved_releases.push(odd);

    backup.tidy(|u| u.starts_with("https://i.ytimg.com/"));

    assert_eq!(backup.tracks[0].thumbnail.as_deref(), Some(good));
    assert_eq!(backup.tracks[1].thumbnail, None);
    assert_eq!(backup.tracks[2].title.chars().count(), 300);
    let album = backup.tracks.iter().find_map(|t| t.album.as_ref()).unwrap();
    assert_eq!(album.title, "OK Computer");
    assert_eq!(album.id, None);
    assert_eq!(backup.saved_releases.len(), 1);
    assert_eq!(backup.saved_releases[0].thumbnail, None);
}

#[test]
fn a_backup_with_a_key_too_long_to_be_one_changes_nothing() {
    let mut l = filled();
    let before = l.backup(1).unwrap();
    let mut bad = before.clone();
    bad.tracks[0].key = format!("file:/{}", "a".repeat(5000));
    assert!(matches!(
        l.restore(&bad),
        Err(LibraryError::InvalidBackup(_))
    ));
    assert_eq!(l.backup(1).unwrap(), before);
}

#[test]
fn only_a_backup_of_a_library_this_pyxee_can_read_is_read() {
    let words = |text: &str| {
        pyxee_library::Backup::from_json(text)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        words("{\"name\": \"Road\", \"songs\": []}"),
        "This file is not a backup of a Pyxee library."
    );
    assert_eq!(
        words("not json"),
        "This file is not a backup of a Pyxee library."
    );
    assert!(words("{\"kind\": \"pyxee-library\", \"format\": 3}").contains("newer Pyxee"));
    assert!(
        words("{\"kind\": \"pyxee-library\", \"format\": 1}")
            .starts_with("This backup could not be read")
    );
}

#[test]
fn a_song_taken_out_of_the_quick_picks_stays_out_until_put_back() {
    let mut l = lib();
    let now = 400 * DAY;
    l.record_play(&t("a"), now - DAY).unwrap();
    l.record_play(&t("b"), now - DAY).unwrap();
    let picks = |l: &Library| names(&l.home(now, 10).unwrap().quick_picks);
    assert_eq!(picks(&l).len(), 2);

    assert!(l.hide_from_picks(&t("a").key, now).unwrap());
    assert!(!l.hide_from_picks(&t("a").key, now).unwrap(), "already out");
    assert_eq!(picks(&l), ["Title b"]);
    // Played again and liked, it still stays out; Played lately still has it.
    l.record_play(&t("a"), now).unwrap();
    l.like(&t("a"), now).unwrap();
    assert_eq!(picks(&l), ["Title b"]);
    assert!(names(&l.home(now, 10).unwrap().recent).contains(&"Title a".to_string()));

    l.unhide_from_picks(&t("a").key).unwrap();
    assert_eq!(picks(&l).len(), 2);
}
