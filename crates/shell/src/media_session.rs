//! When the system's media session (Android's notification, lock screen and Bluetooth controls) needs to hear from the
//! player. The player publishes its state four times a second; the session only needs the song when it changes, the
//! play state when it changes, and the position when it is no longer where the session's own clock puts it (a seek, a
//! stall, a song that was re-opened). Everything in between the session works out itself from the position, the time
//! it was given and the speed, so the phone is not woken four times a second for nothing.

use crate::progress::Phase;
use serde::{Deserialize, Serialize};

/// How far the session's own clock may be from the real position before it is corrected. A second is below what
/// anyone notices on a lock-screen seek bar, and well above the jitter of the four-a-second publishing.
pub const DRIFT_MS: u64 = 1_000;

/// The song as the session shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    /// The queue entry: the same song queued twice is two entries.
    pub entry: u64,
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    pub cover: Option<String>,
}

/// What the player is doing, as the session needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub position_ms: u64,
    pub song: Option<Song>,
    /// Whether "previous" and "next" lead anywhere (shown as buttons, or greyed out).
    pub has_previous: bool,
    pub has_next: bool,
}

/// What to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing the session would show differently.
    None,
    /// The play state or the position: the song is the same.
    Playback,
    /// The song (or the buttons around it): send everything.
    Song,
}

/// Remembers what the session was last told.
#[derive(Debug, Default)]
pub struct SessionSync {
    song: Option<Song>,
    edges: (bool, bool),
    phase: Option<Phase>,
    /// The position the session was given and when (milliseconds on the caller's monotonic clock).
    anchor: Option<(u64, u64)>,
}

impl SessionSync {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the session's clock puts the song at `now_ms`: it moves at normal speed while playing and stands still
    /// otherwise.
    fn expected(&self, now_ms: u64) -> Option<u64> {
        let (pos, at) = self.anchor?;
        Some(if self.phase == Some(Phase::Playing) {
            pos.saturating_add(now_ms.saturating_sub(at))
        } else {
            pos
        })
    }

    /// Looks at the player's state at `now_ms` and says what the session must be told; remembers it as told.
    pub fn observe(&mut self, now: &Snapshot, now_ms: u64) -> Change {
        let change = if self.song != now.song || self.edges != (now.has_previous, now.has_next) {
            Change::Song
        } else if self.phase != Some(now.phase)
            || self
                .expected(now_ms)
                .is_none_or(|e| e.abs_diff(now.position_ms) > DRIFT_MS)
        {
            Change::Playback
        } else {
            Change::None
        };
        if change != Change::None {
            self.song.clone_from(&now.song);
            self.edges = (now.has_previous, now.has_next);
            self.phase = Some(now.phase);
            self.anchor = Some((now.position_ms, now_ms));
        }
        change
    }

    /// Forgets what was sent, so the next state is sent in full (the session was created again).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Whether the session should exist at all: a song is loaded. With nothing to play the notification goes away and
/// the service stops, so an idle player holds no foreground service.
#[must_use]
pub fn wants_session(now: &Snapshot) -> bool {
    now.song.is_some() && now.phase != Phase::Idle
}

/// What the session is told (JSON for the Kotlin side, `PlaybackBridge.update`). Field names are part of that
/// contract: `crates/app/gen/android/app/src/main/java/dev/pyxee/app/SessionUpdate.kt` reads them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUpdate {
    /// False: take the session down (stop the service, remove the notification).
    pub active: bool,
    /// `playing`, `paused`, `buffering`, `failed` or `idle`.
    pub state: &'static str,
    pub position_ms: u64,
    /// The song's details; `None` when only the play state or the position changed.
    pub song: Option<SessionSong>,
}

/// The song in a [`SessionUpdate`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSong {
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    /// An `https` picture the system loads itself.
    pub artwork_url: Option<String>,
    /// A picture read by the app (a song on the phone), base64.
    pub artwork_data: Option<String>,
    pub has_previous: bool,
    pub has_next: bool,
}

/// The name the session gives a phase.
#[must_use]
pub fn state_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Playing => "playing",
        Phase::Paused => "paused",
        Phase::Loading => "buffering",
        Phase::Failed => "failed",
        Phase::Idle => "idle",
    }
}

/// What the system asks of the player, or tells it: the buttons of the notification, the lock screen, a Bluetooth or
/// wired headset, audio focus (a call, a navigation prompt), the headphones coming out, the network changing.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SystemEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    /// The notification was swiped away or the system stopped the session: pause, and keep the queue.
    Stop,
    #[serde(rename_all = "camelCase")]
    Seek {
        position_ms: u64,
    },
    /// Lower the music under something else (0..1 of the volume) until `Unduck`.
    Duck {
        gain: f32,
    },
    Unduck,
    /// The app's screen went away (the phone was locked, another app came to the front) or came back.
    Visible {
        visible: bool,
    },
    /// The default network: whether there is one, whether it is metered, and which it is (a new id is a new network).
    Network {
        online: bool,
        metered: bool,
        id: Option<String>,
    },
}

impl SystemEvent {
    /// Reads an event from the JSON the Kotlin side sends. Anything else (a newer app's event, garbage) is `None`.
    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_events_are_read_and_unknown_ones_ignored() {
        assert_eq!(
            SystemEvent::from_json(r#"{"kind":"play"}"#),
            Some(SystemEvent::Play)
        );
        assert_eq!(
            SystemEvent::from_json(r#"{"kind":"seek","positionMs":61000}"#),
            Some(SystemEvent::Seek {
                position_ms: 61_000
            })
        );
        assert_eq!(
            SystemEvent::from_json(r#"{"kind":"duck","gain":0.2}"#),
            Some(SystemEvent::Duck { gain: 0.2 })
        );
        assert_eq!(
            SystemEvent::from_json(r#"{"kind":"network","online":true,"metered":true,"id":"101"}"#),
            Some(SystemEvent::Network {
                online: true,
                metered: true,
                id: Some("101".into())
            })
        );
        assert_eq!(
            SystemEvent::from_json(
                r#"{"kind":"network","online":false,"metered":false,"id":null}"#
            ),
            Some(SystemEvent::Network {
                online: false,
                metered: false,
                id: None
            })
        );
        assert_eq!(
            SystemEvent::from_json(r#"{"kind":"visible","visible":false}"#),
            Some(SystemEvent::Visible { visible: false })
        );
        assert_eq!(SystemEvent::from_json(r#"{"kind":"rewind"}"#), None);
        assert_eq!(SystemEvent::from_json(r#"{"kind":"seek"}"#), None);
        assert_eq!(SystemEvent::from_json("not json"), None);
    }

    #[test]
    fn the_update_is_the_json_the_kotlin_side_reads() {
        let u = SessionUpdate {
            active: true,
            state: state_name(Phase::Loading),
            position_ms: 1500,
            song: Some(SessionSong {
                title: "T".into(),
                artist: "A".into(),
                duration_ms: Some(180_000),
                artwork_url: Some("https://lh3.googleusercontent.com/x".into()),
                artwork_data: None,
                has_previous: false,
                has_next: true,
            }),
        };
        assert_eq!(
            serde_json::to_value(&u).unwrap(),
            serde_json::json!({
                "active": true, "state": "buffering", "positionMs": 1500,
                "song": {"title": "T", "artist": "A", "durationMs": 180_000,
                    "artworkUrl": "https://lh3.googleusercontent.com/x", "artworkData": null,
                    "hasPrevious": false, "hasNext": true}
            })
        );
    }

    fn song(entry: u64) -> Song {
        Song {
            entry,
            title: "Title".into(),
            artist: "Artist".into(),
            duration_ms: Some(200_000),
            cover: Some("https://lh3.googleusercontent.com/x".into()),
        }
    }

    fn snap(phase: Phase, position_ms: u64, entry: Option<u64>) -> Snapshot {
        Snapshot {
            phase,
            position_ms,
            song: entry.map(song),
            has_previous: true,
            has_next: true,
        }
    }

    #[test]
    fn the_first_state_is_sent_in_full() {
        let mut s = SessionSync::new();
        assert_eq!(
            s.observe(&snap(Phase::Playing, 0, Some(1)), 0),
            Change::Song
        );
    }

    #[test]
    fn a_song_that_plays_on_normally_sends_nothing_however_often_it_is_published() {
        let mut s = SessionSync::new();
        s.observe(&snap(Phase::Playing, 10_000, Some(1)), 50_000);
        for step in 1..=240 {
            let t = step * 250;
            assert_eq!(
                s.observe(&snap(Phase::Playing, 10_000 + t, Some(1)), 50_000 + t),
                Change::None,
                "at {t} ms"
            );
        }
    }

    #[test]
    fn a_seek_or_a_stall_corrects_the_position() {
        let mut s = SessionSync::new();
        s.observe(&snap(Phase::Playing, 10_000, Some(1)), 0);
        // A seek forward.
        assert_eq!(
            s.observe(&snap(Phase::Playing, 90_000, Some(1)), 1_000),
            Change::Playback
        );
        // The stream stalled: the clock moved on, the song did not.
        assert_eq!(
            s.observe(&snap(Phase::Playing, 90_500, Some(1)), 4_000),
            Change::Playback
        );
        // Just inside the allowance: nothing.
        assert_eq!(
            s.observe(&snap(Phase::Playing, 91_400 + DRIFT_MS, Some(1)), 4_900),
            Change::None
        );
    }

    #[test]
    fn a_paused_song_does_not_move_on_the_sessions_clock() {
        let mut s = SessionSync::new();
        s.observe(&snap(Phase::Playing, 5_000, Some(1)), 0);
        assert_eq!(
            s.observe(&snap(Phase::Paused, 6_000, Some(1)), 1_000),
            Change::Playback
        );
        assert_eq!(
            s.observe(&snap(Phase::Paused, 6_000, Some(1)), 60_000),
            Change::None
        );
        assert_eq!(
            s.observe(&snap(Phase::Playing, 6_000, Some(1)), 61_000),
            Change::Playback
        );
    }

    #[test]
    fn a_new_song_or_new_buttons_resend_everything() {
        let mut s = SessionSync::new();
        s.observe(&snap(Phase::Playing, 0, Some(1)), 0);
        assert_eq!(
            s.observe(&snap(Phase::Loading, 0, Some(2)), 10),
            Change::Song
        );
        let mut last = snap(Phase::Loading, 0, Some(2));
        last.has_next = false;
        assert_eq!(s.observe(&last, 20), Change::Song);
        // The cover arriving later (the song's own artwork found while it plays) is a new picture to show.
        let mut covered = last.clone();
        if let Some(song) = covered.song.as_mut() {
            song.cover = Some("https://lh3.googleusercontent.com/y".into());
        }
        assert_eq!(s.observe(&covered, 30), Change::Song);
    }

    #[test]
    fn after_a_reset_the_same_state_is_sent_again() {
        let mut s = SessionSync::new();
        let now = snap(Phase::Paused, 1_000, Some(1));
        s.observe(&now, 0);
        assert_eq!(s.observe(&now, 10), Change::None);
        s.reset();
        assert_eq!(s.observe(&now, 20), Change::Song);
    }

    #[test]
    fn only_a_loaded_song_keeps_a_session() {
        assert!(wants_session(&snap(Phase::Paused, 0, Some(1))));
        assert!(wants_session(&snap(Phase::Failed, 0, Some(1))));
        assert!(!wants_session(&snap(Phase::Idle, 0, Some(1))));
        assert!(!wants_session(&snap(Phase::Paused, 0, None)));
    }

    #[test]
    fn a_clock_that_goes_backwards_does_not_panic_or_wrap() {
        let mut s = SessionSync::new();
        s.observe(&snap(Phase::Playing, 5_000, Some(1)), 10_000);
        assert_eq!(
            s.observe(&snap(Phase::Playing, 5_000, Some(1)), 9_000),
            Change::None
        );
    }
}
