//! State machine scenarios. The engine is simulated by feeding `EngineEvent`s by hand.

use pyxee_core::{
    Command, Effect, EngineEvent as E, EntryId, Failure, Persisted, Player, Repeat, Track,
    TrackDetails, Transport, UNKNOWN_ARTIST,
};

fn tr(n: &str) -> Track {
    Track::new(n, n, "artist")
}

/// Player with tracks a..(n) queued, first one loading. Returns the ids in order.
fn started(n: usize) -> (Player, Vec<EntryId>, Vec<Effect>) {
    let mut p = Player::new(7);
    let tracks: Vec<Track> = (0..n)
        .map(|i| tr(&((b'a' + i as u8) as char).to_string()))
        .collect();
    let fx = p.command(Command::PlayTracks { tracks, start: 0 });
    let ids = p.queue().entries().iter().map(|e| e.id).collect();
    (p, ids, fx)
}

fn start_id(fx: &[Effect]) -> Option<EntryId> {
    fx.iter().find_map(|e| match e {
        Effect::StartTrack { id, .. } => Some(*id),
        _ => None,
    })
}
fn prefetch_id(fx: &[Effect]) -> Option<EntryId> {
    fx.iter().find_map(|e| match e {
        Effect::Prefetch { id, .. } => Some(*id),
        _ => None,
    })
}
fn has(fx: &[Effect], f: impl Fn(&Effect) -> bool) -> bool {
    fx.iter().any(f)
}

#[test]
fn play_tracks_requests_the_first_track_and_waits_until_it_is_audible() {
    let (p, ids, fx) = started(3);
    assert_eq!(start_id(&fx), Some(ids[0]));
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[0] });
    assert_eq!(p.snapshot().audible, None, "requested is not audible");
    assert_eq!(p.snapshot().loading, Some(ids[0]));
}

#[test]
fn audible_starts_playing_and_prefetches_the_next_track() {
    let (mut p, ids, _) = started(3);
    let fx = p.engine(E::Audible { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Playing { id: ids[0] });
    assert_eq!(
        prefetch_id(&fx),
        Some(ids[1]),
        "resolve the next track while this one plays"
    );
    assert!(has(&fx, |e| *e == Effect::Persist));
}

#[test]
fn gapless_advance_changes_now_playing_only_when_the_next_track_is_heard() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });

    // The decoder has already crossed into track b, but the user still hears the end of a.
    assert_eq!(p.snapshot().audible, Some(ids[0]));

    let fx = p.engine(E::Ended { id: ids[0] });
    assert!(
        fx.is_empty(),
        "gapless: nothing to do, the engine continues by itself"
    );
    assert_eq!(p.snapshot().audible, Some(ids[0]));

    let fx = p.engine(E::Audible { id: ids[1] });
    assert_eq!(p.snapshot().audible, Some(ids[1]));
    assert_eq!(p.queue().current_id(), Some(ids[1]));
    assert_eq!(prefetch_id(&fx), Some(ids[2]));
}

#[test]
fn ending_while_the_next_track_is_still_preparing_shows_loading() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.engine(E::Ended { id: ids[0] });
    assert!(
        start_id(&fx).is_none(),
        "the engine starts the prefetched track itself"
    );
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[1] });
    p.engine(E::Audible { id: ids[1] });
    assert_eq!(p.snapshot().audible, Some(ids[1]));
}

#[test]
fn ending_with_no_usable_prefetch_cold_starts_the_next_track() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: Failure::Offline,
    });
    let fx = p.engine(E::Ended { id: ids[0] });
    assert_eq!(start_id(&fx), Some(ids[1]));
}

#[test]
fn unavailable_track_is_skipped_automatically() {
    let (mut p, ids, _) = started(3);
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Unavailable,
    });
    assert_eq!(start_id(&fx), Some(ids[1]));
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[1] });
}

#[test]
fn prefetch_failure_of_an_unavailable_track_skips_it_for_the_following_advance() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: Failure::Unavailable,
    });
    assert_eq!(
        prefetch_id(&fx),
        Some(ids[2]),
        "re-plans around the dead track"
    );
}

#[test]
fn skipping_gives_up_after_three_consecutive_failures() {
    let (mut p, ids, _) = started(6);
    let mut last = ids[0];
    for i in 1..=3 {
        let fx = p.engine(E::LoadFailed {
            id: last,
            failure: Failure::Unavailable,
        });
        last = start_id(&fx).unwrap_or_else(|| panic!("skip {i} should start the next track"));
    }
    let fx = p.engine(E::LoadFailed {
        id: last,
        failure: Failure::Unavailable,
    });
    assert!(start_id(&fx).is_none());
    assert!(matches!(p.snapshot().transport, Transport::Failed { .. }));
}

#[test]
fn offline_does_not_burn_through_the_queue_and_retry_works() {
    let (mut p, ids, _) = started(3);
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    assert!(start_id(&fx).is_none());
    assert_eq!(
        p.snapshot().transport,
        Transport::Failed {
            id: ids[0],
            failure: Failure::Offline
        }
    );
    let fx = p.command(Command::Retry);
    assert_eq!(start_id(&fx), Some(ids[0]));
}

#[test]
fn expired_url_re_resolves_at_the_same_position_up_to_twice() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 61_000,
    });
    for _ in 0..2 {
        let fx = p.engine(E::UrlExpired { id: ids[0] });
        assert!(has(&fx, |e| matches!(
            e,
            Effect::StartTrack {
                start_ms: 61_000,
                ..
            }
        )));
    }
    let fx = p.engine(E::UrlExpired { id: ids[0] });
    assert!(start_id(&fx).is_none());
    assert_eq!(
        p.snapshot().transport,
        Transport::Failed {
            id: ids[0],
            failure: Failure::Expired(None)
        }
    );
}

#[test]
fn a_url_the_server_keeps_rejecting_after_each_resume_still_ends_in_expired() {
    // Each re-resolve reaches "audible" for a moment, then the server refuses again. Reaching
    // audible must not hand out a fresh retry budget, or this would loop forever.
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 61_000,
    });
    for n in 1..=2 {
        let fx = p.engine(E::UrlExpired { id: ids[0] });
        assert!(start_id(&fx).is_some(), "retry {n} re-resolves");
        p.engine(E::Audible { id: ids[0] }); // the new URL plays for a moment...
        p.engine(E::Position {
            id: ids[0],
            ms: 62_000 + n * 1_000, // ...but well under a minute
        });
    }
    let fx = p.engine(E::UrlExpired { id: ids[0] });
    assert!(start_id(&fx).is_none(), "no third re-resolve");
    assert_eq!(
        p.snapshot().transport,
        Transport::Failed {
            id: ids[0],
            failure: Failure::Expired(None)
        }
    );
}

#[test]
fn a_long_stream_that_outlives_its_url_again_gets_a_fresh_budget_after_playing_a_minute() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    let mut at = 100_000;
    // Three expiries, each after the re-resolved URL had played for a good while: all re-resolve.
    for _ in 0..3 {
        p.engine(E::Position { id: ids[0], ms: at });
        let fx = p.engine(E::UrlExpired { id: ids[0] });
        assert!(start_id(&fx).is_some(), "expiry at {at} ms re-resolves");
        p.engine(E::Audible { id: ids[0] });
        at += 6 * 3_600_000; // six hours of music, then the URL expires again
    }
}

#[test]
fn another_song_becoming_audible_clears_the_previous_songs_retries() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::UrlExpired { id: ids[0] });
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::UrlExpired { id: ids[0] });
    p.engine(E::Audible { id: ids[1] }); // moved on (gapless advance)
    for _ in 0..2 {
        let fx = p.engine(E::UrlExpired { id: ids[1] });
        assert!(
            start_id(&fx).is_some(),
            "the new song has its own two retries"
        );
        p.engine(E::Audible { id: ids[1] });
    }
}

#[test]
fn a_song_that_expires_before_it_is_audible_has_its_own_two_retries() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::UrlExpired { id: ids[0] });
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::UrlExpired { id: ids[0] });
    p.engine(E::Audible { id: ids[0] });
    // Both retries of the first song are spent. It ends and the next one (prefetched) is loading, not yet heard.
    p.engine(E::Ended { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[1] });
    for _ in 0..2 {
        let fx = p.engine(E::UrlExpired { id: ids[1] });
        assert!(
            start_id(&fx).is_some(),
            "the next song has its own two retries, even before it is audible"
        );
    }
}

#[test]
fn pause_and_resume_a_loaded_track() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    assert!(has(&p.command(Command::Pause), |e| *e == Effect::Pause));
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: true
        }
    );
    assert!(has(&p.command(Command::Toggle), |e| *e == Effect::Resume));
    assert_eq!(p.snapshot().transport, Transport::Playing { id: ids[0] });
}

#[test]
fn pausing_while_loading_cancels_the_load() {
    let (mut p, ids, _) = started(2);
    assert!(has(&p.command(Command::Pause), |e| *e == Effect::Stop));
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
    let fx = p.command(Command::Resume);
    assert_eq!(start_id(&fx), Some(ids[0]));
}

#[test]
fn previous_restarts_after_three_seconds_otherwise_goes_back() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Next);
    p.engine(E::Audible { id: ids[1] });

    p.engine(E::Position {
        id: ids[1],
        ms: 5_000,
    });
    let fx = p.command(Command::Previous);
    assert!(has(&fx, |e| *e == Effect::Seek { ms: 0 }), "{fx:?}");
    assert_eq!(start_id(&fx), None);

    p.engine(E::Position {
        id: ids[1],
        ms: 1_000,
    });
    let fx = p.command(Command::Previous);
    assert_eq!(start_id(&fx), Some(ids[0]));
}

#[test]
fn previous_at_the_very_first_track_restarts_it() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::Previous);
    assert!(has(&fx, |e| *e == Effect::Seek { ms: 0 }));
}

#[test]
fn seek_is_clamped_to_the_track_duration() {
    let mut p = Player::new(1);
    let mut t = tr("a");
    t.duration_ms = Some(200_000);
    p.command(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    let id = p.queue().entries()[0].id;
    p.engine(E::Audible { id });
    let fx = p.command(Command::Seek(900_000));
    assert!(has(&fx, |e| *e == Effect::Seek { ms: 200_000 }));
}

#[test]
fn next_at_the_end_without_autoplay_stops() {
    let (mut p, ids, _) = started(1);
    p.command(Command::SetAutoplay(false));
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::Next);
    assert!(has(&fx, |e| *e == Effect::Stop));
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn autoplay_asks_for_radio_once_the_queue_is_nearly_empty() {
    let (mut p, ids, _) = started(2);
    let fx = p.engine(E::Audible { id: ids[0] });
    assert!(
        has(&fx, |e| matches!(e, Effect::NeedRadio { .. })),
        "one track left: ask for more"
    );
    let fx = p.engine(E::Position {
        id: ids[0],
        ms: 1000,
    });
    assert!(
        !has(&fx, |e| matches!(e, Effect::NeedRadio { .. })),
        "only asks once"
    );
}

#[test]
fn radio_tracks_are_appended_and_dont_repeat_queue_tracks() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::AppendRadio(vec![tr("a"), tr("r1"), tr("r2")]));
    let keys: Vec<_> = p
        .queue()
        .entries()
        .iter()
        .map(|e| e.track.key.clone())
        .collect();
    assert_eq!(keys, ["a", "b", "r1", "r2"], "'a' is already queued");
}

#[test]
fn next_at_the_end_with_autoplay_waits_for_radio_then_continues() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::Next);
    assert!(
        has(&fx, |e| matches!(e, Effect::NeedRadio { .. }))
            || p.snapshot().transport == Transport::Playing { id: ids[0] }
    );
    assert_eq!(
        p.snapshot().transport,
        Transport::Playing { id: ids[0] },
        "keeps playing meanwhile"
    );
    let fx = p.command(Command::AppendRadio(vec![tr("r1")]));
    let r1 = p.queue().entries()[1].id;
    assert_eq!(start_id(&fx), Some(r1));
}

#[test]
fn empty_radio_result_stops_instead_of_looping() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Next);
    let fx = p.command(Command::AppendRadio(vec![]));
    assert!(has(&fx, |e| *e == Effect::Stop));
    let fx = p.engine(E::Position { id: ids[0], ms: 5 });
    assert!(!has(&fx, |e| matches!(e, Effect::NeedRadio { .. })));
}

#[test]
fn removing_the_playing_track_moves_on_immediately() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::Remove(ids[0]));
    assert_eq!(start_id(&fx), Some(ids[1]));
}

#[test]
fn removing_the_prefetched_track_replans_and_undo_brings_it_back() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::Remove(ids[1]));
    assert!(has(&fx, |e| *e == Effect::CancelPrefetch));
    assert_eq!(prefetch_id(&fx), Some(ids[2]));
    assert!(p.snapshot().can_undo);
    let fx = p.command(Command::Undo);
    assert_eq!(
        prefetch_id(&fx),
        Some(ids[1]),
        "restored track is next again"
    );
}

#[test]
fn play_next_replaces_the_prefetch_target() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::PlayNext(tr("x")));
    assert!(has(&fx, |e| *e == Effect::CancelPrefetch));
    let x = p.queue().entries()[1].id;
    assert_eq!(prefetch_id(&fx), Some(x));
}

#[test]
fn several_songs_go_next_in_their_order_or_to_the_end_in_one_command() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::PlayAllNext(vec![tr("x"), tr("y")]));
    assert!(has(&fx, |e| *e == Effect::CancelPrefetch));
    p.command(Command::AddAllToQueue(vec![tr("z"), tr("w")]));
    let keys: Vec<&str> = p
        .queue()
        .entries()
        .iter()
        .map(|e| e.track.key.as_str())
        .collect();
    assert_eq!(keys[1..3], [tr("x").key.as_str(), tr("y").key.as_str()]);
    assert_eq!(
        keys[keys.len() - 2..],
        [tr("z").key.as_str(), tr("w").key.as_str()]
    );
    // Nothing to add changes nothing.
    assert_eq!(p.command(Command::PlayAllNext(vec![])), vec![]);
}

#[test]
fn shuffle_toggle_replans_the_prefetch() {
    let (mut p, ids, _) = started(8);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::SetShuffle(true));
    let next = p.queue().next_candidate(true, &|_| false).unwrap();
    if next != ids[1] {
        assert_eq!(prefetch_id(&fx), Some(next));
    }
    assert!(p.queue().shuffle());
}

#[test]
fn repeat_one_prefetches_the_same_track_and_resets_position() {
    let (mut p, ids, _) = started(2);
    p.command(Command::SetRepeat(Repeat::One));
    let fx = p.engine(E::Audible { id: ids[0] });
    assert_eq!(prefetch_id(&fx), Some(ids[0]));
    p.engine(E::Prefetched { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 180_000,
    });
    assert_eq!(
        p.engine(E::Ended { id: ids[0] }),
        [] as [pyxee_core::Effect; 0]
    );
    p.engine(E::Audible { id: ids[0] });
    assert_eq!(p.snapshot().audible, Some(ids[0]));
    assert_eq!(p.snapshot().position_ms, 0);
}

#[test]
fn clear_stops_playback_and_undo_restores_the_selection() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::Clear);
    assert!(has(&fx, |e| *e == Effect::Stop));
    assert_eq!(p.snapshot().transport, Transport::Idle);
    p.command(Command::Undo);
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
}

#[test]
fn stalled_and_recovered_toggle_the_transport() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Stalled { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Stalled { id: ids[0] });
    assert_eq!(
        p.snapshot().audible,
        Some(ids[0]),
        "the old audio is still what the user last heard"
    );
    p.engine(E::Recovered { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Playing { id: ids[0] });
}

#[test]
fn stale_engine_events_are_ignored() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Next);
    p.engine(E::Audible { id: ids[1] });
    // Late event from the track we skipped:
    assert_eq!(
        p.engine(E::Ended { id: ids[0] }),
        [] as [pyxee_core::Effect; 0]
    );
    assert_eq!(p.snapshot().audible, Some(ids[1]));
}

#[test]
fn session_survives_a_restart_and_resumes_where_it_left_off() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Next);
    p.engine(E::Audible { id: ids[1] });
    p.engine(E::Position {
        id: ids[1],
        ms: 83_000,
    });
    p.command(Command::SetRepeat(Repeat::All));

    let json = serde_json::to_string(&p.persisted()).unwrap();
    let saved: Persisted = serde_json::from_str(&json).unwrap();
    let mut q = Player::restore(saved);

    assert_eq!(
        q.snapshot().transport,
        Transport::Paused {
            id: ids[1],
            loaded: false
        }
    );
    assert_eq!(q.snapshot().position_ms, 83_000);
    assert_eq!(q.snapshot().repeat, Repeat::All);
    assert_eq!(q.queue().entries().len(), 3);
    let fx = q.command(Command::Resume);
    assert!(has(
        &fx,
        |e| matches!(e, Effect::StartTrack { id, start_ms: 83_000, .. } if *id == ids[1])
    ));
}

#[test]
fn every_queue_edit_asks_to_persist() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    for c in [
        Command::AddToQueue(tr("x")),
        Command::Move { id: ids[1], to: 0 },
        Command::SetRepeat(Repeat::All),
    ] {
        assert!(has(&p.command(c), |e| *e == Effect::Persist));
    }
}

#[test]
fn a_pause_saves_where_the_song_is() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 50_000,
    });
    assert!(has(&p.command(Command::Pause), |e| *e == Effect::Persist));
    assert_eq!(p.persisted().position_ms, 50_000);
    // Restored after the process is gone, playing starts there.
    let mut back = Player::restore(p.persisted());
    let fx = back.command(Command::Resume);
    assert!(has(&fx, |e| matches!(
        e,
        Effect::StartTrack {
            start_ms: 50_000,
            ..
        }
    )));
}

fn details(artist: Option<&str>, ms: Option<u64>, thumb: Option<&str>) -> TrackDetails {
    TrackDetails {
        artist: artist.map(str::to_string),
        duration_ms: ms,
        thumbnail: thumb.map(str::to_string),
        version: None,
    }
}

#[test]
fn resolver_details_fill_an_unknown_artist_and_a_missing_length_in_the_queue_entry() {
    let mut p = Player::new(7);
    let mut t = Track::new("yt:x", "Neon Harbor", UNKNOWN_ARTIST);
    t.thumbnail = Some("https://i.ytimg.com/vi/x/hqdefault.jpg".into());
    p.command(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    let id = p.queue().entries()[0].id;
    p.engine(E::TrackDetails {
        id,
        details: details(
            Some("Lowtide"),
            Some(213_500),
            Some("https://big/cover.jpg"),
        ),
    });
    let t = &p.queue().get(id).unwrap().track;
    assert_eq!(t.artist, "Lowtide");
    assert_eq!(t.duration_ms, Some(213_500));
    assert_eq!(t.thumbnail.as_deref(), Some("https://big/cover.jpg"));
    assert_eq!(t.title, "Neon Harbor", "the title is never touched");
}

#[test]
fn resolver_details_keep_the_album_cover_a_song_was_listed_with() {
    let mut p = Player::new(7);
    let mut t = Track::new("yt:abcdefghijk", "A Thousand Miles", "Vanessa Carlton");
    t.thumbnail = Some("https://lh3.googleusercontent.com/album=w544-h544".into());
    p.command(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    let id = p.queue().entries()[0].id;
    p.engine(E::TrackDetails {
        id,
        details: details(
            None,
            Some(238_000),
            Some("https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg"),
        ),
    });
    let t = &p.queue().get(id).unwrap().track;
    assert_eq!(
        t.thumbnail.as_deref(),
        Some("https://lh3.googleusercontent.com/album=w544-h544"),
        "the video's thumbnail replaced the album art"
    );
    assert_eq!(t.duration_ms, Some(238_000), "the rest is still filled in");
}

#[test]
fn an_entry_that_plays_its_song_version_becomes_that_song_in_the_queue() {
    let (mut p, ids, _) = started(2);
    let mut song = Track::new("yt:songversion", "A Thousand Miles", "Vanessa Carlton");
    song.thumbnail = Some("https://lh3.googleusercontent.com/art=w544-h544".into());
    p.engine(E::TrackDetails {
        id: ids[0],
        details: TrackDetails {
            version: Some(song.clone()),
            ..TrackDetails::default()
        },
    });
    assert_eq!(p.queue().get(ids[0]).unwrap().track, song);
    assert_eq!(
        p.queue().current().map(|e| e.id),
        Some(ids[0]),
        "the same entry keeps playing"
    );
    assert_ne!(
        p.queue().get(ids[1]).unwrap().track.key,
        song.key,
        "no other entry is touched"
    );
}

#[test]
fn resolver_details_never_overwrite_a_known_artist_or_length() {
    let mut t = Track::new("yt:x", "S", "Curated Artist");
    t.duration_ms = Some(200_000);
    let mut p = Player::new(7);
    p.command(Command::PlayTracks {
        tracks: vec![t],
        start: 0,
    });
    let id = p.queue().entries()[0].id;
    p.engine(E::TrackDetails {
        id,
        details: details(Some("Channel Name"), Some(199_000), None),
    });
    let t = &p.queue().get(id).unwrap().track;
    assert_eq!(
        (t.artist.as_str(), t.duration_ms),
        ("Curated Artist", Some(200_000))
    );
}

#[test]
fn details_for_an_entry_that_left_the_queue_are_ignored_and_empty_details_change_nothing() {
    let (mut p, ids, _) = started(1);
    p.engine(E::TrackDetails {
        id: EntryId(9_999),
        details: details(Some("A"), Some(1), None),
    });
    p.engine(E::TrackDetails {
        id: ids[0],
        details: details(Some("  "), Some(0), Some("")),
    });
    let t = &p.queue().get(ids[0]).unwrap().track;
    assert_eq!(
        (t.artist.as_str(), t.duration_ms, t.thumbnail.as_deref()),
        ("artist", None, None)
    );
}

fn upcoming(p: &Player) -> Vec<EntryId> {
    p.queue().upcoming()
}

#[test]
fn an_upcoming_song_can_be_moved_to_play_next_and_the_visible_list_follows() {
    let (mut p, ids, _) = started(4); // a (current), b, c, d
    p.command(Command::MoveUpcoming { id: ids[3], to: 0 });
    assert_eq!(upcoming(&p), vec![ids[3], ids[1], ids[2]]);
    let shown: Vec<EntryId> = p.queue().entries().iter().map(|e| e.id).collect();
    assert_eq!(shown, vec![ids[0], ids[3], ids[1], ids[2]]);
    // And down again, to the end (an index past the end clamps).
    p.command(Command::MoveUpcoming { id: ids[3], to: 99 });
    assert_eq!(upcoming(&p), vec![ids[1], ids[2], ids[3]]);
}

#[test]
fn the_current_song_and_played_songs_cannot_be_moved_in_up_next() {
    let (mut p, ids, _) = started(3);
    p.command(Command::PlayEntry(ids[1])); // b is current; a is behind us
    let before = upcoming(&p);
    p.command(Command::MoveUpcoming { id: ids[1], to: 0 });
    p.command(Command::MoveUpcoming { id: ids[0], to: 0 });
    p.command(Command::MoveUpcoming {
        id: EntryId(999),
        to: 0,
    });
    assert_eq!(upcoming(&p), before);
}

#[test]
fn under_shuffle_up_next_reorders_play_order_but_not_the_list_the_user_arranged() {
    let (mut p, ids, _) = started(6);
    p.command(Command::SetShuffle(true));
    let shown_before: Vec<EntryId> = p.queue().entries().iter().map(|e| e.id).collect();
    let last = *upcoming(&p).last().unwrap();
    p.command(Command::MoveUpcoming { id: last, to: 0 });
    assert_eq!(upcoming(&p)[0], last, "it plays next now");
    let shown_after: Vec<EntryId> = p.queue().entries().iter().map(|e| e.id).collect();
    assert_eq!(shown_before, shown_after);
    assert_eq!(ids.len(), 6);
}

#[test]
fn moving_a_song_to_play_next_changes_what_is_prefetched() {
    let (mut p, ids, _) = started(4);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::MoveUpcoming { id: ids[3], to: 0 });
    assert!(has(&fx, |e| matches!(e, Effect::CancelPrefetch)), "{fx:?}");
    assert_eq!(prefetch_id(&fx), Some(ids[3]), "{fx:?}");
}

#[test]
fn stop_after_current_parks_on_the_next_song_instead_of_starting_it() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::StopAfterCurrent(true));
    let fx = p.engine(E::Ended { id: ids[0] });
    assert!(has(&fx, |e| matches!(e, Effect::Stop)), "{fx:?}");
    assert!(
        !has(&fx, |e| matches!(e, Effect::StartTrack { .. })),
        "{fx:?}"
    );
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[1],
            loaded: false
        }
    );
    assert_eq!(p.queue().current_id(), Some(ids[1]));
    // Play starts the parked song; the flag is spent.
    let fx = p.command(Command::Resume);
    assert!(
        has(&fx, |e| matches!(e, Effect::StartTrack { .. })),
        "{fx:?}"
    );
}

#[test]
fn stop_after_current_prefetches_nothing_and_turning_it_off_prefetches_again() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    let fx = p.command(Command::StopAfterCurrent(true));
    assert!(has(&fx, |e| matches!(e, Effect::CancelPrefetch)), "{fx:?}");
    assert_eq!(prefetch_id(&fx), None, "{fx:?}");
    let fx = p.command(Command::StopAfterCurrent(false));
    assert_eq!(prefetch_id(&fx), Some(ids[1]), "{fx:?}");
}

#[test]
fn stop_after_current_on_the_last_song_just_stops() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::SetAutoplay(false));
    p.command(Command::StopAfterCurrent(true));
    let fx = p.engine(E::Ended { id: ids[0] });
    assert!(has(&fx, |e| matches!(e, Effect::Stop)), "{fx:?}");
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn a_stale_end_event_does_not_spend_stop_after_current() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::StopAfterCurrent(true));
    p.engine(E::Ended { id: EntryId(999) }); // not the current song
    let fx = p.engine(E::Ended { id: ids[0] });
    assert!(
        has(&fx, |e| matches!(e, Effect::Stop)),
        "still armed: {fx:?}"
    );
}

#[test]
fn a_prefetch_that_fails_while_the_player_waits_for_it_at_the_boundary_does_not_leave_loading_forever()
 {
    // Permanent: the song is skipped and the next one starts.
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Ended { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[1] });
    let fx = p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: Failure::Unavailable,
    });
    assert_eq!(start_id(&fx), Some(ids[2]));
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[2] });

    // Transient: the player stays on the song with a Retry that works.
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Ended { id: ids[0] });
    let fx = p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: Failure::Offline,
    });
    assert!(
        start_id(&fx).is_none(),
        "offline must not burn through the queue"
    );
    assert_eq!(
        p.snapshot().transport,
        Transport::Failed {
            id: ids[1],
            failure: Failure::Offline
        }
    );
    assert_eq!(p.queue().current_id(), Some(ids[1]));
    let fx = p.command(Command::Retry);
    assert_eq!(start_id(&fx), Some(ids[1]));
}

#[test]
fn removing_the_song_that_is_loading_at_the_boundary_moves_on_to_the_one_after_it() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Ended { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[1] });
    let fx = p.command(Command::Remove(ids[1]));
    assert_eq!(start_id(&fx), Some(ids[2]));
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[2] });
}

#[test]
fn clearing_while_waiting_for_radio_ignores_the_answer_when_it_comes() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] }); // asks for radio: nothing follows
    p.command(Command::Next); // the last song: now waiting for that radio
    p.command(Command::Clear);
    let fx = p.command(Command::AppendRadio(vec![tr("x")]));
    assert!(start_id(&fx).is_none(), "{fx:?}");
    assert!(p.queue().is_empty());
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn pausing_at_the_end_of_the_queue_cancels_the_wait_for_radio() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Ended { id: ids[0] });
    assert_eq!(
        p.snapshot().transport,
        Transport::Loading { id: ids[0] },
        "nothing is audible while waiting for radio"
    );
    p.command(Command::Pause);
    let fx = p.command(Command::AppendRadio(vec![tr("x")]));
    assert!(start_id(&fx).is_none(), "{fx:?}");
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
}

#[test]
fn a_radio_answer_that_arrives_after_the_queue_was_replaced_is_ignored() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] }); // one song upcoming: radio is requested
    p.command(Command::PlayTracks {
        tracks: vec![tr("x"), tr("y")],
        start: 0,
    });
    let before = p.queue().len();
    let fx = p.command(Command::AppendRadio(vec![tr("late")]));
    assert!(start_id(&fx).is_none(), "{fx:?}");
    assert_eq!(p.queue().len(), before, "the old radio answer adds nothing");
}

#[test]
fn a_broken_or_missing_tool_is_not_the_songs_fault_so_nothing_is_skipped() {
    let tool = || Failure::Tool("yt-dlp was not found".into());
    // Loading: the player stays on the song with a Retry, the queue does not advance.
    let (mut p, ids, _) = started(3);
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: tool(),
    });
    assert!(start_id(&fx).is_none(), "{fx:?}");
    assert_eq!(
        p.snapshot().transport,
        Transport::Failed {
            id: ids[0],
            failure: tool()
        }
    );
    // Prefetching: the song is not marked as one to skip, so it is still the next song when this one ends.
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: tool(),
    });
    let fx = p.engine(E::Ended { id: ids[0] });
    assert_eq!(start_id(&fx), Some(ids[1]));
}

#[test]
fn a_missing_audio_output_does_not_skip_through_the_queue() {
    let gone = || Failure::Output("No audio output device.".into());
    let (mut p, ids, _) = started(5);
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: gone(),
    });
    assert!(start_id(&fx).is_none(), "{fx:?}");
    assert_eq!(p.queue().current_id(), Some(ids[0]));
    // Once a device is back, pressing play loads the very same song.
    let fx = p.command(Command::Resume);
    assert_eq!(start_id(&fx), Some(ids[0]));
}

#[test]
fn a_failed_radio_request_does_not_mark_radio_as_dry_and_ends_the_wait() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] }); // asks for radio
    let fx = p.command(Command::RadioFailed(Failure::Offline));
    assert!(
        !has(&fx, |e| matches!(e, Effect::NeedRadio { .. })),
        "no immediate retry"
    );
    // Not dry: reaching the end of the queue asks again instead of stopping.
    let fx = p.command(Command::Next);
    assert!(
        has(&fx, |e| matches!(e, Effect::NeedRadio { .. })),
        "{fx:?}"
    );
    // The player was waiting for that answer; its failure ends the wait.
    let fx = p.command(Command::RadioFailed(Failure::Offline));
    assert!(start_id(&fx).is_none());
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn sound_from_an_old_stream_does_not_revive_a_stopped_or_failed_player() {
    // Paused without a loaded song (a cleared queue that was brought back).
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Undo); // nothing to undo: still playing
    p.command(Command::Clear);
    p.command(Command::Undo);
    p.command(Command::Pause);
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
    p.engine(E::Audible { id: ids[0] });
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        },
        "an unloaded pause stays paused"
    );
    // Failed.
    let (mut p, ids, _) = started(1);
    p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    p.engine(E::Audible { id: ids[0] });
    assert!(matches!(p.snapshot().transport, Transport::Failed { .. }));
    // Idle.
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Clear);
    assert_eq!(p.snapshot().transport, Transport::Idle);
    p.engine(E::Audible { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn an_expired_url_while_paused_unloads_the_song_and_keeps_the_position() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 42_000,
    });
    p.command(Command::Pause);
    let fx = p.engine(E::UrlExpired { id: ids[0] });
    assert!(has(&fx, |e| *e == Effect::Stop), "{fx:?}");
    assert!(start_id(&fx).is_none());
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
    assert_eq!(p.snapshot().position_ms, 42_000);
    let fx = p.command(Command::Resume);
    assert_eq!(start_id(&fx), Some(ids[0]), "resume loads a fresh address");
}

#[test]
fn something_the_listener_asks_for_gets_a_fresh_url_retry_budget() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    assert!(start_id(&p.engine(E::UrlExpired { id: ids[0] })).is_some());
    assert!(start_id(&p.engine(E::UrlExpired { id: ids[0] })).is_some());
    // Both retries are spent; playing the song again by hand starts over.
    p.command(Command::PlayEntry(ids[0]));
    let fx = p.engine(E::UrlExpired { id: ids[0] });
    assert!(start_id(&fx).is_some(), "{fx:?}");
}

#[test]
fn a_song_the_listener_plays_again_or_that_becomes_audible_is_no_longer_skipped() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::PrefetchFailed {
        id: ids[1],
        failure: Failure::Unavailable,
    });
    // Played by hand, it is tried again; once heard, it is an ordinary song.
    p.command(Command::PlayEntry(ids[1]));
    p.engine(E::Audible { id: ids[1] });
    p.command(Command::PlayEntry(ids[0]));
    let fx = p.engine(E::Audible { id: ids[0] });
    assert_eq!(prefetch_id(&fx), Some(ids[1]), "b is no longer skipped");
}

#[test]
fn playing_an_empty_list_changes_nothing() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    let fx = p.command(Command::PlayTracks {
        tracks: Vec::new(),
        start: 0,
    });
    assert!(
        start_id(&fx).is_none() && !has(&fx, |e| *e == Effect::Stop),
        "{fx:?}"
    );
    assert_eq!(p.queue().len(), 2);
    assert_eq!(p.snapshot().transport, Transport::Playing { id: ids[0] });
}

#[test]
fn a_late_audible_after_pause_leaves_the_player_paused_on_the_new_song() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Prefetched { id: ids[1] });
    // The gapless hand-over was already reported by the pipeline when the listener paused.
    p.command(Command::Pause);
    p.engine(E::Audible { id: ids[1] });
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[1],
            loaded: true
        },
        "the audio is paused, so the player must not claim to be playing"
    );
    assert_eq!(p.snapshot().audible, Some(ids[1]));
    // Resume really resumes the engine.
    let fx = p.command(Command::Resume);
    assert!(has(&fx, |e| *e == Effect::Resume));
    assert_eq!(p.snapshot().transport, Transport::Playing { id: ids[1] });
}

#[test]
fn seeking_or_restarting_a_song_that_is_still_loading_loads_it_from_there() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 60_000,
    });
    p.engine(E::UrlExpired { id: ids[0] }); // loading again, at 60 s
    let start_at = |fx: &[Effect]| {
        fx.iter().find_map(|e| match e {
            Effect::StartTrack { id, start_ms, .. } => Some((*id, *start_ms)),
            _ => None,
        })
    };
    let fx = p.command(Command::Seek(5_000));
    assert_eq!(start_at(&fx), Some((ids[0], 5_000)));
    let fx = p.command(Command::Previous);
    assert_eq!(start_at(&fx), Some((ids[0], 0)));
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[0] });
}

#[test]
fn a_song_the_listener_picks_gets_its_own_skip_budget() {
    let (mut p, ids, _) = started(8);
    let mut current = ids[0];
    while let Some(next) = start_id(&p.engine(E::LoadFailed {
        id: current,
        failure: Failure::Unavailable,
    })) {
        current = next;
    }
    p.command(Command::PlayEntry(ids[5]));
    let fx = p.engine(E::LoadFailed {
        id: ids[5],
        failure: Failure::Unavailable,
    });
    assert_eq!(start_id(&fx), Some(ids[6]), "the one after it is tried");
}

#[test]
fn removing_the_current_song_while_paused_stays_paused() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Pause);
    let fx = p.command(Command::Remove(ids[0]));
    assert_eq!(start_id(&fx), None, "{fx:?}");
    assert!(has(&fx, |e| *e == Effect::Stop));
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[1],
            loaded: false
        }
    );
    // The last one: it just stops, without asking for similar songs that would start playing.
    p.command(Command::Remove(ids[2]));
    let fx = p.command(Command::Remove(ids[1]));
    assert!(
        !has(&fx, |e| matches!(e, Effect::NeedRadio { .. })),
        "{fx:?}"
    );
    assert_eq!(p.snapshot().transport, Transport::Idle);
}

#[test]
fn removing_the_current_song_while_stopped_does_not_start_playing() {
    let (mut p, ids, _) = started(2);
    p.command(Command::SetAutoplay(false));
    p.command(Command::SetRepeat(Repeat::All));
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Pause);
    p.command(Command::Remove(ids[0]));
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[1],
            loaded: false
        }
    );
}

#[test]
fn switching_autoplay_off_while_waiting_for_similar_songs_stops_the_wait() {
    let (mut p, ids, _) = started(1);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Ended { id: ids[0] });
    assert_eq!(p.snapshot().transport, Transport::Loading { id: ids[0] });
    p.command(Command::SetAutoplay(false));
    assert_eq!(p.snapshot().transport, Transport::Idle);
    let fx = p.command(Command::AppendRadio(vec![tr("late")]));
    assert_eq!(start_id(&fx), None, "{fx:?}");
    assert_eq!(p.queue().len(), 1);
}

#[test]
fn giving_up_on_an_expired_address_stops_the_song_queued_behind_it() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    for _ in 0..2 {
        p.engine(E::UrlExpired { id: ids[0] });
        p.engine(E::Audible { id: ids[0] });
        p.engine(E::Prefetched { id: ids[1] });
    }
    let fx = p.engine(E::UrlExpired { id: ids[0] });
    assert!(has(&fx, |e| *e == Effect::Stop), "{fx:?}");
    assert!(matches!(p.snapshot().transport, Transport::Failed { .. }));
}

// ---- revival: a song that failed for a reason that passes is tried again by itself ---------------------------

fn revival_of(fx: &[Effect]) -> Option<(EntryId, u8, u64)> {
    fx.iter().find_map(|e| match e {
        Effect::ScheduleRevival {
            id,
            attempt,
            after_ms,
        } => Some((*id, *attempt, *after_ms)),
        _ => None,
    })
}

#[test]
fn an_offline_start_is_tried_again_after_2_4_8_16_then_30_seconds() {
    let (mut p, ids, _) = started(3);
    let mut waits = Vec::new();
    for attempt in 1..=7u8 {
        let fx = p.engine(E::LoadFailed {
            id: ids[0],
            failure: Failure::Offline,
        });
        let (id, n, after) = revival_of(&fx).expect("an attempt is scheduled");
        assert_eq!((id, n), (ids[0], attempt));
        waits.push(after / 1000);
        assert_eq!(
            p.snapshot().revival.map(|r| r.attempt),
            Some(attempt),
            "the window can say that it will try again"
        );
        let fx = p.command(Command::Revive { id, attempt: n });
        assert_eq!(start_id(&fx), Some(ids[0]), "the same song, not the next");
        assert_eq!(p.snapshot().revival, None);
    }
    assert_eq!(waits, [2, 4, 8, 16, 30, 30, 30]);
}

#[test]
fn a_song_interrupted_mid_song_is_opened_again_where_it_stopped() {
    let (mut p, ids, _) = started(3);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Position {
        id: ids[0],
        ms: 61_000,
    });
    let fx = p.engine(E::Interrupted {
        id: ids[0],
        failure: Failure::Offline,
        at_ms: 61_480,
    });
    assert!(
        has(&fx, |e| *e == Effect::Stop),
        "the song queued behind it must not play under the failure"
    );
    assert_eq!(revival_of(&fx), Some((ids[0], 1, 2_000)));
    assert!(
        matches!(p.snapshot().transport, Transport::Failed { id, failure: Failure::Offline } if id == ids[0])
    );
    let fx = p.command(Command::Revive {
        id: ids[0],
        attempt: 1,
    });
    assert!(
        has(
            &fx,
            |e| matches!(e, Effect::StartTrack { id, start_ms: 61_480, .. } if *id == ids[0])
        ),
        "{fx:?}"
    );
    // It fails again: the wait grows.
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    assert_eq!(revival_of(&fx), Some((ids[0], 2, 4_000)));
    p.command(Command::Revive {
        id: ids[0],
        attempt: 2,
    });
    // Heard again: the next failure starts over at 2 s.
    p.engine(E::Audible { id: ids[0] });
    let fx = p.engine(E::Interrupted {
        id: ids[0],
        failure: Failure::RateLimited,
        at_ms: 90_000,
    });
    assert_eq!(revival_of(&fx), Some((ids[0], 1, 2_000)));
}

#[test]
fn a_stale_or_mistimed_revival_does_nothing() {
    let (mut p, ids, _) = started(3);
    p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    // Not the attempt that was scheduled, or another song.
    assert!(
        start_id(&p.command(Command::Revive {
            id: ids[0],
            attempt: 2
        }))
        .is_none()
    );
    assert!(
        start_id(&p.command(Command::Revive {
            id: ids[1],
            attempt: 1
        }))
        .is_none()
    );
    // The listener moved on: the scheduled attempt is stale.
    p.command(Command::Next);
    assert!(
        start_id(&p.command(Command::Revive {
            id: ids[0],
            attempt: 1
        }))
        .is_none()
    );
}

#[test]
fn pausing_while_it_waits_to_try_again_stops_trying_and_play_resumes_at_the_place() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.engine(E::Interrupted {
        id: ids[0],
        failure: Failure::Offline,
        at_ms: 30_000,
    });
    p.command(Command::Pause);
    assert_eq!(
        p.snapshot().transport,
        Transport::Paused {
            id: ids[0],
            loaded: false
        }
    );
    assert_eq!(p.snapshot().revival, None);
    assert!(
        start_id(&p.command(Command::Revive {
            id: ids[0],
            attempt: 1
        }))
        .is_none()
    );
    let fx = p.command(Command::Resume);
    assert!(has(&fx, |e| matches!(
        e,
        Effect::StartTrack {
            start_ms: 30_000,
            ..
        }
    )));
}

#[test]
fn failures_that_do_not_pass_by_waiting_are_not_tried_again() {
    for failure in [
        Failure::Tool("yt-dlp is missing".into()),
        Failure::Output("no audio device".into()),
    ] {
        let (mut p, ids, _) = started(2);
        let fx = p.engine(E::LoadFailed {
            id: ids[0],
            failure: failure.clone(),
        });
        assert_eq!(revival_of(&fx), None, "{failure:?}");
        assert!(matches!(p.snapshot().transport, Transport::Failed { .. }));
    }
}

#[test]
fn revival_gives_up_after_the_last_attempt_and_waits_for_retry() {
    let (mut p, ids, _) = started(1);
    for attempt in 1..=pyxee_core::MAX_REVIVALS {
        p.engine(E::LoadFailed {
            id: ids[0],
            failure: Failure::Offline,
        });
        p.command(Command::Revive {
            id: ids[0],
            attempt,
        });
    }
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    assert_eq!(revival_of(&fx), None);
    assert!(matches!(p.snapshot().transport, Transport::Failed { .. }));
    // Retry by hand starts the count over.
    p.command(Command::Retry);
    let fx = p.engine(E::LoadFailed {
        id: ids[0],
        failure: Failure::Offline,
    });
    assert_eq!(revival_of(&fx), Some((ids[0], 1, 2_000)));
}

#[test]
fn an_interruption_while_paused_unloads_and_keeps_the_place() {
    let (mut p, ids, _) = started(2);
    p.engine(E::Audible { id: ids[0] });
    p.command(Command::Pause);
    let fx = p.engine(E::Interrupted {
        id: ids[0],
        failure: Failure::Offline,
        at_ms: 12_000,
    });
    assert!(has(&fx, |e| *e == Effect::Stop));
    assert_eq!(revival_of(&fx), None, "nothing is tried while paused");
    let fx = p.command(Command::Resume);
    assert!(has(&fx, |e| matches!(
        e,
        Effect::StartTrack {
            start_ms: 12_000,
            ..
        }
    )));
}
