//! Volume levelling: songs are mastered at very different loudness, so each one is brought to a common target.
//!
//! What a song's loudness is comes from, in this order:
//!
//! 1. Pyxee's own measurement (integrated loudness and true peak, ITU-R BS.1770 / EBU R128; see
//!    `pyxee_audio::analysis`). A song measured like this may also be turned *up*, but only as far as its true peak
//!    leaves room, so levelling cannot make it clip.
//! 2. What the source says: `YouTube` states a loudness for most songs, a local file may carry a `ReplayGain` tag. Those
//!    say nothing about peaks, so they only ever turn a song down.
//! 3. Nothing: the song plays as it is.

use pyxee_audio::analysis::TrackAnalysis;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

/// The target until the listener chooses one: about what the large streaming services play at.
pub const DEFAULT_TARGET_LUFS: f64 = -14.0;
/// The targets that can be asked for (EBU R128 programme level is -23, the loudest sensible one about -9).
const TARGET_RANGE: (f64, f64) = (-23.0, -9.0);
/// The level `YouTube`'s `loudnessDb` (and the converted `ReplayGain`) is relative to.
const HINT_REFERENCE_LUFS: f64 = -14.0;
/// The most a song is turned down or up (dB): a wrong or absurd loudness can neither silence it nor blow it up.
const MAX_CUT_DB: f64 = 20.0;
const MAX_BOOST_DB: f64 = 12.0;
/// How far below full scale the true peak of a song that was turned up stays (dB). EBU R128 asks for -1 dBTP.
const PEAK_CEILING_DBTP: f64 = -1.0;

struct Shared {
    on: AtomicBool,
    /// The target in hundredths of a LUFS.
    target: AtomicI32,
    /// Counts changes, so the engine can bring what is already open up to date.
    revision: AtomicU64,
}

/// The listener's levelling settings, shared between the UI side (which sets them) and the engine (which follows them).
#[derive(Clone)]
pub struct Leveling {
    shared: Arc<Shared>,
}

impl Default for Leveling {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Leveling {
    #[must_use]
    pub fn new(on: bool) -> Self {
        Self {
            shared: Arc::new(Shared {
                on: AtomicBool::new(on),
                target: AtomicI32::new((DEFAULT_TARGET_LUFS * 100.0) as i32),
                revision: AtomicU64::new(0),
            }),
        }
    }

    pub fn set(&self, on: bool) {
        if self.shared.on.swap(on, Ordering::Relaxed) != on {
            self.shared.revision.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.shared.on.load(Ordering::Relaxed)
    }

    /// Chooses the loudness songs are brought to. Values outside the sensible range are pulled into it; anything that
    /// is not a number is ignored.
    pub fn set_target(&self, lufs: f64) {
        if !lufs.is_finite() {
            return;
        }
        let centi = (lufs.clamp(TARGET_RANGE.0, TARGET_RANGE.1) * 100.0).round() as i32;
        if self.shared.target.swap(centi, Ordering::Relaxed) != centi {
            self.shared.revision.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn target_lufs(&self) -> f64 {
        f64::from(self.shared.target.load(Ordering::Relaxed)) / 100.0
    }

    /// Changes whenever a setting does.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::Relaxed)
    }

    /// What to multiply a song by: 1 when levelling is off or nothing is known about the song. `measured` is Pyxee's
    /// own measurement, `hint_db` how far above the reference level the source says the song is.
    #[must_use]
    pub fn gain(&self, measured: Option<&TrackAnalysis>, hint_db: Option<f64>) -> f32 {
        if !self.is_on() {
            return 1.0;
        }
        gain_towards(self.target_lufs(), measured, hint_db)
    }
}

fn gain_towards(target: f64, measured: Option<&TrackAnalysis>, hint_db: Option<f64>) -> f32 {
    let own = measured.and_then(|m| {
        let lufs = f64::from(m.loudness_lufs.filter(|l| l.is_finite())?);
        Some((lufs, m.true_peak_dbtp.filter(|p| p.is_finite())))
    });
    let db = if let Some((lufs, peak)) = own {
        let wanted = (target - lufs).clamp(-MAX_CUT_DB, MAX_BOOST_DB);
        if wanted > 0.0 {
            let room = peak.map_or(0.0, |p| PEAK_CEILING_DBTP - f64::from(p));
            wanted.min(room).max(0.0)
        } else {
            wanted
        }
    } else if let Some(hint) = hint_db.filter(|d| d.is_finite()) {
        (target - (HINT_REFERENCE_LUFS + hint)).clamp(-MAX_CUT_DB, 0.0)
    } else {
        0.0
    };
    if db.abs() < 0.05 {
        1.0
    } else {
        10f64.powf(db / 20.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(lufs: f32, peak: Option<f32>) -> TrackAnalysis {
        TrackAnalysis {
            version: pyxee_audio::analysis::VERSION,
            duration_ms: 200_000,
            loudness_lufs: Some(lufs),
            true_peak_dbtp: peak,
            audible_start_ms: 0,
            audible_end_ms: 200_000,
            intro_end_ms: 0,
            outro_start_ms: 200_000,
            starts_abruptly: false,
            ends_abruptly: false,
            shape: Vec::new(),
            beats: None,
        }
    }

    fn db(gain: f32) -> f64 {
        20.0 * f64::from(gain).log10()
    }

    #[test]
    fn a_measured_song_lands_on_the_target() {
        let l = Leveling::default();
        assert!((db(l.gain(Some(&measured(-8.0, Some(0.2))), None)) + 6.0).abs() < 1e-3);
        l.set_target(-23.0);
        assert!((db(l.gain(Some(&measured(-8.0, Some(0.2))), None)) + 15.0).abs() < 1e-3);
    }

    #[test]
    fn a_quiet_song_is_turned_up_only_as_far_as_its_peaks_allow() {
        let l = Leveling::default();
        // Plenty of room: all the way to the target.
        assert!((db(l.gain(Some(&measured(-20.0, Some(-12.0))), None)) - 6.0).abs() < 1e-3);
        // 2 dB until the true peak reaches -1 dBTP.
        assert!((db(l.gain(Some(&measured(-20.0, Some(-3.0))), None)) - 2.0).abs() < 1e-3);
        // Already peaking: left alone, never turned down just for that.
        assert!((l.gain(Some(&measured(-20.0, Some(0.0))), None) - 1.0).abs() < 1e-6);
        // Peak unknown: no boost.
        assert!((l.gain(Some(&measured(-20.0, None)), None) - 1.0).abs() < 1e-6);
        // An absurdly quiet song is not blown up.
        assert!((db(l.gain(Some(&measured(-60.0, Some(-50.0))), None)) - 12.0).abs() < 1e-3);
    }

    #[test]
    fn a_stated_loudness_only_ever_turns_a_song_down() {
        let l = Leveling::default();
        assert!((db(l.gain(None, Some(6.0))) + 6.0).abs() < 1e-3);
        assert!((db(l.gain(None, Some(90.0))) + 20.0).abs() < 1e-3);
        for none in [Some(0.0), Some(-3.0), Some(f64::NAN), None] {
            assert!((l.gain(None, none) - 1.0).abs() < 1e-6, "{none:?}");
        }
        // A quieter target turns down songs that were fine at the default one.
        l.set_target(-19.0);
        assert!((db(l.gain(None, Some(0.0))) + 5.0).abs() < 1e-3);
        l.set_target(-11.0);
        assert!((db(l.gain(None, Some(6.0))) + 3.0).abs() < 1e-3);
        assert!((l.gain(None, Some(-6.0)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_measurement_wins_over_what_the_source_says() {
        let l = Leveling::default();
        assert!((db(l.gain(Some(&measured(-12.0, Some(-1.0))), Some(9.0))) + 2.0).abs() < 1e-3);
        // A measurement without a loudness (digital silence) falls back to the hint.
        let mut silent = measured(0.0, None);
        silent.loudness_lufs = None;
        assert!((db(l.gain(Some(&silent), Some(4.0))) + 4.0).abs() < 1e-3);
    }

    #[test]
    fn the_settings_are_shared_counted_and_sanitised() {
        let a = Leveling::default();
        let b = a.clone();
        assert!(a.is_on());
        assert!((a.target_lufs() - DEFAULT_TARGET_LUFS).abs() < 1e-9);
        b.set(false);
        assert!(!a.is_on());
        assert!((a.gain(None, Some(6.0)) - 1.0).abs() < 1e-6, "off");
        assert_eq!(a.revision(), 1);
        b.set(false);
        assert_eq!(a.revision(), 1, "nothing changed");
        b.set_target(f64::NAN);
        b.set_target(3.0);
        assert!((a.target_lufs() + 9.0).abs() < 1e-9);
        b.set_target(-99.0);
        assert!((a.target_lufs() + 23.0).abs() < 1e-9);
        assert_eq!(a.revision(), 3);
    }
}
