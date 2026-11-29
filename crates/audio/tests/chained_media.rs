//! Files joined end to end (chained Ogg, concatenated MP3) can change sample rate, channel count or codec part-way.
//! The decoder shim (`csrc/pxdec.c`) builds its resampler from the first decoded frame, so these tests pin what must
//! happen when a later part differs: the file decodes at the right length (every part present, none stretched or
//! squeezed), or it is refused with an error. A crash, a silently cut-off part or a part at the wrong speed is a
//! failure.
//!
//! `FFmpeg`'s Ogg demuxer refuses a change of rate or codec itself (`Sample rate change is not supported`), so for Ogg
//! those cases end in an error and never reach the shim. The MP3 demuxer does not, which is why MP3 is the case that
//! matters most here.
//!
//! The MP3 case caught the shim feeding a changed stream to a resampler built for the first part: the second file of
//! two joined MP3s played at the wrong speed, and with a mono MP3 added the test process died with an access
//! violation.
//!
//! The channel-count cases need a mono file that this repository does not carry, so they are `#[ignore]`d. Point
//! `PYXEE_CHAIN_MONO_OGG` and/or `PYXEE_CHAIN_MONO_MP3` at one (any sample rate) and run them on purpose:
//!
//! ```text
//! cargo test -p pyxee-audio --test chained_media --locked -- --ignored --nocapture
//! ```
//!
//! Without the variable the test says so and passes.

use pyxee_audio::AudioError;
use pyxee_audio::decode::{LibavSource, SampleSource};
use std::path::{Path, PathBuf};

/// How far the joined file's length may be from what its parts add up to (as a fraction). A part left out is about
/// 50 % off and a part at the wrong speed is 4 % off or more, so 1 % tells them apart from rounding.
const TOLERANCE: f64 = 0.01;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The sample rate the file decodes at and how many stereo frames come out of it.
fn decode(path: &Path) -> Result<(u32, usize), AudioError> {
    let mut source = LibavSource::open_path(path)?;
    let rate = source.sample_rate();
    let mut samples = Vec::new();
    while source.read(&mut samples)? {}
    Ok((rate, samples.len() / source.channels()))
}

/// The parts, one after the other, as one file in the temp folder (the decoder goes by content, not by name).
fn join(label: &str, parts: &[&Path]) -> PathBuf {
    let mut bytes = Vec::new();
    for part in parts {
        bytes.extend(std::fs::read(part).unwrap_or_else(|e| panic!("{}: {e}", part.display())));
    }
    let path = std::env::temp_dir().join(format!("pyxee-test-{}-{label}.bin", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    path
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// What simply joining files adds or removes, whatever they are (an MP3's header frame and encoder delay, say):
/// the first part joined to itself, where nothing changes, against twice the part alone.
fn join_extras(label: &str, first: &Path, alone: usize) -> f64 {
    let file = join(&format!("{label}-control"), &[first, first]);
    let joined = decode(&file);
    let _ = std::fs::remove_file(&file);
    match joined {
        Ok((_, frames)) => {
            let extras = frames as f64 - 2.0 * alone as f64;
            eprintln!(
                "{label}: control (first part twice): {frames} frames, {extras:+.0} against twice the part alone"
            );
            extras
        }
        Err(e) => {
            eprintln!("{label}: control (first part twice) was refused ({e}); no baseline");
            0.0
        }
    }
}

/// Decodes the parts alone, then joined, and compares. The joined file plays at the first part's rate, so the later
/// parts count for as many frames as they have after being brought to that rate.
fn check_chain(label: &str, parts: &[&Path]) {
    let mut expected = 0.0;
    let mut rate0 = 0;
    let mut first_alone = 0;
    for (i, part) in parts.iter().enumerate() {
        let (rate, frames) =
            decode(part).unwrap_or_else(|e| panic!("{label}: {} alone: {e}", part.display()));
        if i == 0 {
            rate0 = rate;
            first_alone = frames;
        }
        let at_first_rate = frames as f64 * f64::from(rate0) / f64::from(rate);
        eprintln!(
            "{label}: part {i} ({}) alone: {frames} frames at {rate} Hz = {at_first_rate:.0} at {rate0} Hz",
            name_of(part)
        );
        expected += at_first_rate;
    }
    expected += join_extras(label, parts[0], first_alone);

    let file = join(label, parts);
    let result = decode(&file);
    let _ = std::fs::remove_file(&file);

    match result {
        // Refusing a file it cannot play properly is a fine answer: nothing wrong is played.
        Err(e) => eprintln!("{label}: refused with an error, which is acceptable: {e}"),
        Ok((rate, frames)) => {
            let percent = (frames as f64 - expected) / expected * 100.0;
            eprintln!(
                "{label}: joined: {frames} frames at {rate} Hz, expected about {expected:.0} ({percent:+.2} %)"
            );
            assert_eq!(rate, rate0, "{label}: the joined file changed its rate");
            assert!(
                (percent / 100.0).abs() <= TOLERANCE,
                "{label}: decoded {frames} frames, expected about {expected:.0} ({percent:+.1} %): a part is missing or at the wrong speed"
            );
        }
    }
}

/// Stereo then mono and mono then stereo, with the mono file named by `var`: the resampler is built from whichever
/// comes first.
fn check_with_mono(var: &str, label: &str, stereo: &Path) {
    let Some(mono) = std::env::var_os(var).map(PathBuf::from) else {
        eprintln!("{var} is not set: no mono file to join, so this case is skipped");
        return;
    };
    check_chain(&format!("{label}-stereo-then-mono"), &[stereo, &mono]);
    check_chain(&format!("{label}-mono-then-stereo"), &[&mono, stereo]);
}

#[test]
fn chained_vorbis_with_a_different_sample_rate_keeps_every_part_at_the_right_speed() {
    // 44.1 kHz then 48 kHz, both stereo Vorbis and two seconds long.
    check_chain(
        "vorbis-44k-then-48k",
        &[&fixture("a_44k.ogg"), &fixture("b_48k.ogg")],
    );
}

#[test]
fn chained_ogg_that_changes_codec_keeps_every_part_at_the_right_speed() {
    // Vorbis at 44.1 kHz then Opus (which always decodes at 48 kHz).
    check_chain(
        "vorbis-then-opus",
        &[&fixture("a_44k.ogg"), &fixture("a_48k.opus")],
    );
}

#[test]
fn joined_mp3s_with_a_different_sample_rate_keep_every_part_at_the_right_speed() {
    // 44.1 kHz then 48 kHz, both stereo MPEG-1 Layer III and two seconds long: the usual `cat a.mp3 b.mp3`.
    check_chain(
        "mp3-44k-then-48k",
        &[&fixture("a_44k.mp3"), &fixture("b_48k.mp3")],
    );
    check_chain(
        "mp3-48k-then-44k",
        &[&fixture("b_48k.mp3"), &fixture("a_44k.mp3")],
    );
}

#[test]
#[ignore = "needs a mono file: set PYXEE_CHAIN_MONO_OGG / PYXEE_CHAIN_MONO_MP3, see the top of this file"]
fn chained_ogg_that_changes_channel_count_keeps_every_part_at_the_right_speed() {
    check_with_mono("PYXEE_CHAIN_MONO_OGG", "ogg", &fixture("a_44k.ogg"));
}

#[test]
#[ignore = "needs a mono file: set PYXEE_CHAIN_MONO_OGG / PYXEE_CHAIN_MONO_MP3, see the top of this file"]
fn joined_mp3s_that_change_channel_count_keep_every_part_at_the_right_speed() {
    check_with_mono("PYXEE_CHAIN_MONO_MP3", "mp3", &fixture("a_44k.mp3"));
}
