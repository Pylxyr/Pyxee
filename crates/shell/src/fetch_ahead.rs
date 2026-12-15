//! What Pyxee does ahead of the listener on a metered connection (mobile data, a phone's hotspot): downloading the
//! next song before it is reached, measuring songs for automix, and the video behind Now Playing. Each costs data the
//! listener may pay for, so on a metered connection they wait, unless the listener allowed them (Settings > Phone; off
//! by default). On an unmetered one (Wi-Fi, a wired connection, and always on the desktop, which reports no metering)
//! nothing changes.
//!
//! Shared between the threads that ask (the engine, the commands, the phone's network reports): clones see the same
//! values.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Clone, Default)]
pub struct FetchAhead {
    metered: Arc<AtomicBool>,
    on_metered: Arc<AtomicBool>,
    /// Goes up with every change, so a thread can tell that what it waited for may be allowed now.
    revision: Arc<AtomicU64>,
}

impl FetchAhead {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Android must receive a network report before assuming that data is free.
    #[must_use]
    pub fn for_platform(android: bool) -> Self {
        let policy = Self::new();
        policy.set_metered(android);
        policy
    }

    /// Whether downloading and measuring ahead may happen now.
    #[must_use]
    pub fn allowed(&self) -> bool {
        !self.metered.load(Ordering::Relaxed) || self.on_metered.load(Ordering::Relaxed)
    }

    /// Whether the connection is metered, as the system last said.
    #[must_use]
    pub fn metered(&self) -> bool {
        self.metered.load(Ordering::Relaxed)
    }

    /// The system says whether the connection is metered (on Android, with every change of network).
    pub fn set_metered(&self, metered: bool) {
        if self.metered.swap(metered, Ordering::Relaxed) != metered {
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The listener's setting: allow it on a metered connection too.
    pub fn set_on_metered(&self, on: bool) {
        if self.on_metered.swap(on, Ordering::Relaxed) != on {
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ahead_is_allowed_unless_metered_and_not_allowed_there() {
        let f = FetchAhead::new();
        assert!(f.allowed(), "the desktop");
        f.set_metered(true);
        assert!(!f.allowed(), "off on metered connections by default");
        f.set_on_metered(true);
        assert!(f.allowed());
        f.set_on_metered(false);
        f.set_metered(false);
        assert!(f.allowed(), "Wi-Fi again");
    }

    #[test]
    fn phones_wait_for_the_first_report_unless_opted_in() {
        let phone = FetchAhead::for_platform(true);
        assert!(!phone.allowed());
        phone.set_on_metered(true);
        assert!(phone.allowed());
        phone.set_on_metered(false);
        phone.set_metered(false);
        assert!(phone.allowed());
        assert!(FetchAhead::for_platform(false).allowed());
    }

    #[test]
    fn clones_share_and_only_real_changes_count() {
        let f = FetchAhead::new();
        let engine = f.clone();
        let start = engine.revision();
        f.set_metered(false);
        f.set_on_metered(false);
        assert_eq!(engine.revision(), start, "nothing changed");
        f.set_metered(true);
        assert!(!engine.allowed());
        assert!(engine.metered());
        assert_eq!(engine.revision(), start + 1);
        f.set_on_metered(true);
        assert_eq!(engine.revision(), start + 2);
        assert!(engine.allowed());
    }
}
