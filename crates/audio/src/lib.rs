//! Pyxee audio engine pieces that need no audio hardware: decoding, resampling,
//! gapless joining, automix and gap detection. Output devices live in the app/spike crates.

pub mod analysis;
pub mod automix;
pub mod decode;
pub mod eq;
pub mod gap;
pub mod gapless;
pub mod http;
pub mod meter;
pub mod output;
pub mod pipeline;
pub mod resample;
pub mod tune;

/// Where the audio test fixtures are (`tests/fixtures` of this crate), for the tests of this crate and of the app.
/// `PYXEE_TEST_FIXTURES` points elsewhere: tests built for Android run on a phone or an emulator, where the source tree
/// is not, and the fixtures are pushed next to them (`scripts/android/adb-test-runner.sh`).
#[doc(hidden)]
#[must_use]
pub fn test_fixtures() -> std::path::PathBuf {
    std::env::var_os("PYXEE_TEST_FIXTURES").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        std::path::PathBuf::from,
    )
}

use thiserror::Error;

/// Output format used by the engine: interleaved stereo `f32` at a device rate.
pub const CHANNELS: usize = 2;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported or undecodable media: {0}")]
    Unsupported(String),
    #[error("decode error: {0}")]
    Decode(String),
    #[error("resampler error: {0}")]
    Resample(String),
    #[error("network error: {0}")]
    Network(String),
    /// HTTP 429 from the stream server: transient, so the player stays on the track instead of skipping.
    #[error("the stream server is limiting requests (HTTP 429)")]
    RateLimited,
    #[error("stream URL expired or was rejected (HTTP {0}); re-resolve the track")]
    UrlExpired(u16),
}
