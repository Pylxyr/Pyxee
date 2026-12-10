//! The engine's events, queued for the app to take one at a time ([`Events::next`]).
//!
//! A phone app is not always listening: in the background its UI stops asking, and only the playback service does. So
//! the queue is bounded and keeps only what is still news: each kind of snapshot (the player's state, the position,
//! the library, the audio quality, the song's shape, the lists kept offline, how far Refresh covers is) is held once, the newest replacing the one waiting; notices, which
//! each say something different, wait in order, at most [`MAX_NOTICES`] of them (the oldest go first).

use pyxee_runtime::state::POSITION_EVENT;
use pyxee_runtime::{Ui, UiEvent};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Notices kept waiting at most; more push the oldest out.
pub const MAX_NOTICES: usize = 32;

/// One event as the app receives it: `{"event": <name>, "data": <payload>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub name: &'static str,
    pub json: String,
}

impl Queued {
    fn of(event: &UiEvent) -> Option<Self> {
        let data = match event {
            UiEvent::State(s) => serde_json::to_string(s),
            UiEvent::Position(p) => serde_json::to_string(p),
            UiEvent::Library(l) => serde_json::to_string(l),
            UiEvent::Notice(n) => serde_json::to_string(n),
            UiEvent::Quality(q) => serde_json::to_string(q),
            UiEvent::Shape(s) => serde_json::to_string(s),
            UiEvent::Offline(o) => serde_json::to_string(o),
            UiEvent::CoverProgress(p) => serde_json::to_string(p),
        };
        match data {
            Ok(data) => Some(Self {
                name: event.name(),
                json: format!(r#"{{"event":"{}","data":{data}}}"#, event.name()),
            }),
            Err(e) => {
                log::error!("ffi: the {} event could not be written: {e}", event.name());
                None
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    queue: VecDeque<(bool, Queued)>,
    closed: bool,
}

/// The queue between the engine and the app.
#[derive(Default)]
pub struct Events {
    inner: Mutex<Inner>,
    ready: Condvar,
    /// Whether position events are wanted: only while a seek bar or the media session shows the position. Off, they
    /// are dropped here, before the JSON, the JNI hop and the app's parsing (about a third of a playing app's CPU in
    /// the background, measured in the bake-off). Snapshots of the player state carry the position either way.
    positions: AtomicBool,
}

impl Events {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Turns position events on or off. Off also drops one already waiting.
    pub fn set_positions(&self, on: bool) {
        self.positions.store(on, Ordering::Relaxed);
        if !on {
            self.lock().queue.retain(|(_, q)| q.name != POSITION_EVENT);
        }
    }

    /// Queues `event`: a snapshot replaces the waiting one of its kind, a notice joins the end. A position is dropped
    /// while nobody wants positions ([`Events::set_positions`]).
    pub fn push(&self, event: &UiEvent) {
        if matches!(event, UiEvent::Position(_)) && !self.positions.load(Ordering::Relaxed) {
            return;
        }
        let snapshot = !matches!(event, UiEvent::Notice(_));
        let Some(item) = Queued::of(event) else {
            return;
        };
        let mut inner = self.lock();
        if inner.closed {
            return;
        }
        if snapshot {
            if let Some(slot) = inner
                .queue
                .iter_mut()
                .find(|(s, q)| *s && q.name == item.name)
            {
                slot.1 = item;
            } else {
                inner.queue.push_back((true, item));
            }
        } else {
            let notices = inner.queue.iter().filter(|(s, _)| !*s).count();
            if notices >= MAX_NOTICES
                && let Some(i) = inner.queue.iter().position(|(s, _)| !*s)
            {
                inner.queue.remove(i);
            }
            inner.queue.push_back((false, item));
        }
        drop(inner);
        self.ready.notify_one();
    }

    /// The next event, waiting up to `timeout` for one. `None` when none came or the queue is closed.
    pub fn next(&self, timeout: Duration) -> Option<Queued> {
        let deadline = Instant::now() + timeout;
        let mut inner = self.lock();
        loop {
            if let Some((_, item)) = inner.queue.pop_front() {
                return Some(item);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            if inner.closed || left.is_zero() {
                return None;
            }
            inner = self
                .ready
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Wakes every waiting [`Events::next`] and drops what is queued; later events are ignored.
    pub fn close(&self) {
        let mut inner = self.lock();
        inner.closed = true;
        inner.queue.clear();
        drop(inner);
        self.ready.notify_all();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().queue.len()
    }
}

/// The runtime's [`Ui`] for the Android app: every event goes to the queue.
pub struct QueueUi(pub std::sync::Arc<Events>);

impl Ui for QueueUi {
    fn emit(&self, event: UiEvent) {
        self.0.push(&event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyxee_runtime::dto::{NoticeDto, PositionDto};

    fn position(ms: u64) -> UiEvent {
        UiEvent::Position(PositionDto {
            seq: ms,
            position_ms: ms,
        })
    }

    fn notice(text: &str) -> UiEvent {
        UiEvent::Notice(NoticeDto {
            message: text.to_string(),
        })
    }

    /// A queue that wants positions, as while a seek bar shows.
    fn listening() -> Events {
        let e = Events::default();
        e.set_positions(true);
        e
    }

    #[test]
    fn positions_are_dropped_until_wanted_and_again_once_not() {
        let e = Events::default();
        e.push(&position(1));
        assert_eq!(e.len(), 0, "nobody asked for positions");
        e.set_positions(true);
        e.push(&position(2));
        e.push(&notice("a"));
        assert_eq!(e.len(), 2);
        e.set_positions(false);
        assert_eq!(e.len(), 1, "the waiting position goes with the wish");
        assert_eq!(
            e.next(Duration::ZERO).unwrap().name,
            pyxee_runtime::state::NOTICE_EVENT
        );
        e.push(&position(3));
        assert_eq!(e.next(Duration::ZERO), None);
    }

    #[test]
    fn a_newer_snapshot_replaces_the_waiting_one_of_its_kind() {
        let e = listening();
        e.push(&position(1));
        e.push(&notice("a"));
        e.push(&position(2));
        assert_eq!(e.len(), 2);
        let first = e.next(Duration::ZERO).unwrap();
        assert_eq!(first.name, pyxee_runtime::state::POSITION_EVENT);
        assert!(first.json.contains(r#""positionMs":2"#), "{}", first.json);
        assert_eq!(
            e.next(Duration::ZERO).unwrap().name,
            pyxee_runtime::state::NOTICE_EVENT
        );
        assert_eq!(e.next(Duration::ZERO), None);
    }

    #[test]
    fn notices_wait_in_order_and_the_oldest_go_when_too_many_wait() {
        let e = Events::default();
        for i in 0..MAX_NOTICES + 3 {
            e.push(&notice(&i.to_string()));
        }
        assert_eq!(e.len(), MAX_NOTICES);
        assert!(
            e.next(Duration::ZERO)
                .unwrap()
                .json
                .contains(r#""message":"3""#)
        );
    }

    #[test]
    fn an_event_wakes_a_waiting_reader_and_closing_ends_the_wait() {
        let e = std::sync::Arc::new(listening());
        let reader = {
            let e = std::sync::Arc::clone(&e);
            std::thread::spawn(move || e.next(Duration::from_secs(10)))
        };
        e.push(&position(5));
        assert!(reader.join().unwrap().is_some());
        let reader = {
            let e = std::sync::Arc::clone(&e);
            std::thread::spawn(move || e.next(Duration::from_secs(10)))
        };
        std::thread::sleep(Duration::from_millis(20));
        e.close();
        assert_eq!(reader.join().unwrap(), None);
        e.push(&position(6));
        assert_eq!(e.next(Duration::ZERO), None);
    }

    #[test]
    fn the_event_is_wrapped_with_its_name() {
        let q = Queued::of(&notice("hi")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&q.json).unwrap();
        assert_eq!(v["event"], pyxee_runtime::state::NOTICE_EVENT);
        assert_eq!(v["data"]["message"], "hi");
    }
}
