//! Volume levelling: songs are mastered at very different loudness, so each one is turned down to the reference level
//! when its loudness is known (`YouTube` states it for most songs; a local file may carry a `ReplayGain` tag). A song is
//! never turned up, so levelling cannot make one clip, and a song whose loudness is unknown plays as it is.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The most a song is turned down (dB): a wrong or absurd loudness cannot silence it.
const MAX_CUT_DB: f64 = 20.0;

/// Whether levelling is on, shared between the UI side (which sets it) and the engine (which reads it as each song is
/// opened, so a change is heard from the next song).
#[derive(Clone)]
pub struct Leveling {
    on: Arc<AtomicBool>,
}

impl Default for Leveling {
    /// On: it only ever turns loud songs down.
    fn default() -> Self {
        Self::new(true)
    }
}

impl Leveling {
    #[must_use]
    pub fn new(on: bool) -> Self {
        Self {
            on: Arc::new(AtomicBool::new(on)),
        }
    }

    pub fn set(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }
}

/// The gain (below 1) that brings a song `loudness_db` above the reference down to it. `None` when the song needs
/// nothing: it is at or below the reference, or its loudness is unknown or not a number.
#[must_use]
pub fn gain_for(loudness_db: Option<f64>) -> Option<f32> {
    let db = loudness_db.filter(|d| d.is_finite() && *d > 0.0)?;
    Some(10f64.powf(-db.min(MAX_CUT_DB) / 20.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loud_song_is_turned_down_by_how_loud_it_is_and_nothing_else_is_touched() {
        let g = gain_for(Some(6.0)).unwrap();
        assert!((g - 0.501_187).abs() < 1e-5, "{g}");
        assert!((gain_for(Some(20.0)).unwrap() - 0.1).abs() < 1e-6);
        assert!(
            (gain_for(Some(90.0)).unwrap() - 0.1).abs() < 1e-6,
            "an absurd value is cut at 20 dB"
        );
        for none in [
            Some(0.0),
            Some(-3.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
            None,
        ] {
            assert_eq!(gain_for(none), None, "{none:?}");
        }
    }

    #[test]
    fn the_switch_is_shared_and_starts_on() {
        let a = Leveling::default();
        let b = a.clone();
        assert!(a.is_on());
        b.set(false);
        assert!(!a.is_on());
    }
}
