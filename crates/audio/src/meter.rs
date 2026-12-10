//! How loud the music reaching the speakers is right now, in three bands, for a screen that moves with it.
//!
//! The output callback runs each buffer it hands to the device through a [`Tap`]: a low band (bass and kick, under about
//! 150 Hz), a high band (cymbals, sibilance, over about 4 kHz) and what lies between, each as the RMS of the buffer.
//! The latest values sit in [`LEVELS`] for anyone to read; nothing is kept and nothing leaves the process.

use std::sync::atomic::{AtomicU32, Ordering};

/// The latest levels of the one output that plays: low, mid, high, each an RMS between 0 and about 1.
pub static LEVELS: Levels = Levels {
    bands: [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)],
};

pub struct Levels {
    bands: [AtomicU32; 3],
}

impl Levels {
    /// Low, mid and high, as last measured (all zero before anything plays, and after [`Levels::silence`]).
    pub fn read(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| f32::from_bits(self.bands[i].load(Ordering::Relaxed)))
    }

    fn store(&self, v: [f32; 3]) {
        for (band, x) in self.bands.iter().zip(v) {
            band.store(x.to_bits(), Ordering::Relaxed);
        }
    }

    /// Back to zero: the output stopped, so nothing is heard.
    pub fn silence(&self) {
        self.store([0.0; 3]);
    }
}

/// The filters of one output stream (their state carries from buffer to buffer).
pub struct Tap {
    low_k: f32,
    high_k: f32,
    low: f32,
    below_high: f32,
}

impl Tap {
    pub fn new(rate: u32) -> Self {
        // One-pole low-pass coefficients: k = 1 - e^(-2π fc / rate).
        let k = |fc: f32| 1.0 - (-std::f32::consts::TAU * fc / rate.max(1) as f32).exp();
        Self {
            low_k: k(150.0),
            high_k: k(4000.0),
            low: 0.0,
            below_high: 0.0,
        }
    }

    /// Measures one buffer of interleaved stereo samples and publishes its levels to [`LEVELS`].
    pub fn measure(&mut self, stereo: &[f32]) {
        let (frames, _) = stereo.as_chunks::<2>();
        if frames.is_empty() {
            return;
        }
        let mut sum = [0.0f32; 3];
        for &[l, r] in frames {
            let m = f32::midpoint(l, r);
            self.low += self.low_k * (m - self.low);
            self.below_high += self.high_k * (m - self.below_high);
            let high = m - self.below_high;
            let mid = self.below_high - self.low;
            sum[0] += self.low * self.low;
            sum[1] += mid * mid;
            sum[2] += high * high;
        }
        let n = frames.len() as f32;
        LEVELS.store(sum.map(|s| (s / n).sqrt()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = 0.5 * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin();
                [v, v]
            })
            .collect()
    }

    #[test]
    fn a_bass_tone_lands_in_the_low_band_and_a_hiss_in_the_high_one() {
        let rate = 48_000;
        let mut tap = Tap::new(rate);
        // Settle the filters, then measure.
        tap.measure(&tone(60.0, rate, 4800));
        tap.measure(&tone(60.0, rate, 4800));
        let [low, mid, high] = LEVELS.read();
        assert!(
            low > 0.25 && low > mid * 2.0 && low > high * 10.0,
            "{low} {mid} {high}"
        );

        tap.measure(&tone(9000.0, rate, 4800));
        tap.measure(&tone(9000.0, rate, 4800));
        let [low, mid, high] = LEVELS.read();
        assert!(
            high > 0.2 && high > mid && high > low * 10.0,
            "{low} {mid} {high}"
        );

        LEVELS.silence();
        assert_eq!(LEVELS.read(), [0.0; 3]);
    }
}
