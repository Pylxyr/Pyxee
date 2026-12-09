//! A short description of the audio a stream carries ("Opus · 139 kbps"), shown on Now Playing.
//!
//! It only restates what the source reported when it resolved the stream (the codec and the average bitrate of the
//! format it picked); nothing is measured or guessed beyond that, so a stream without a known bitrate shows the codec
//! alone.

use pyxee_sources::StreamInfo;

/// The name a listener knows the codec by. `acodec` is yt-dlp's or the website's own name (`opus`, `mp4a.40.2`,
/// `vorbis`, `flac`, `mp3`, `alac`); without one the file extension stands in.
fn codec_name(acodec: Option<&str>, ext: &str) -> Option<String> {
    let a = acodec
        .map(str::trim)
        .filter(|a| !a.is_empty() && *a != "none");
    if let Some(a) = a {
        let lower = a.to_ascii_lowercase();
        let name = match lower.as_str() {
            "opus" => "Opus",
            "vorbis" => "Vorbis",
            "flac" => "FLAC",
            "mp3" => "MP3",
            "alac" => "ALAC",
            _ if lower.starts_with("mp4a.40.5") => "HE-AAC",
            _ if lower.starts_with("mp4a.40.29") => "HE-AAC v2",
            _ if lower.starts_with("mp4a") || lower == "aac" => "AAC",
            _ => return Some(a.to_ascii_uppercase()),
        };
        return Some(name.to_string());
    }
    let ext = ext.trim().trim_start_matches('.');
    if ext.is_empty() {
        return None;
    }
    Some(match ext.to_ascii_lowercase().as_str() {
        "opus" => "Opus".to_string(),
        "flac" => "FLAC".to_string(),
        "mp3" => "MP3".to_string(),
        "ogg" | "oga" => "Ogg".to_string(),
        "wav" => "WAV".to_string(),
        other => other.to_ascii_uppercase(),
    })
}

/// `Opus · 139 kbps`, `AAC · 129 kbps`, `FLAC` (no bitrate known), or `None` when nothing is known.
#[must_use]
pub fn label(s: &StreamInfo) -> Option<String> {
    let codec = codec_name(s.acodec.as_deref(), &s.ext)?;
    match s
        .abr_kbps
        .filter(|k| k.is_finite() && *k >= 1.0 && *k < 10_000.0)
    {
        Some(k) => Some(format!("{codec} \u{b7} {} kbps", k.round() as u32)),
        None => Some(codec),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(ext: &str, acodec: Option<&str>, abr: Option<f64>) -> StreamInfo {
        StreamInfo {
            ext: ext.into(),
            acodec: acodec.map(Into::into),
            abr_kbps: abr,
            ..StreamInfo::default()
        }
    }

    #[test]
    fn the_codec_and_the_rounded_bitrate_are_named() {
        assert_eq!(
            label(&info("webm", Some("opus"), Some(139.4))).as_deref(),
            Some("Opus \u{b7} 139 kbps")
        );
        assert_eq!(
            label(&info("m4a", Some("mp4a.40.2"), Some(129.0))).as_deref(),
            Some("AAC \u{b7} 129 kbps")
        );
        assert_eq!(
            label(&info("m4a", Some("mp4a.40.5"), Some(48.0))).as_deref(),
            Some("HE-AAC \u{b7} 48 kbps")
        );
    }

    #[test]
    fn a_stream_without_a_known_bitrate_shows_the_codec_alone() {
        assert_eq!(
            label(&info("webm", Some("opus"), None)).as_deref(),
            Some("Opus")
        );
        assert_eq!(
            label(&info("webm", Some("opus"), Some(0.0))).as_deref(),
            Some("Opus")
        );
        assert_eq!(
            label(&info("webm", Some("opus"), Some(f64::NAN))).as_deref(),
            Some("Opus")
        );
    }

    #[test]
    fn the_extension_names_the_codec_when_the_source_gave_none() {
        assert_eq!(label(&info("flac", None, None)).as_deref(), Some("FLAC"));
        assert_eq!(
            label(&info(".mp3", Some("none"), None)).as_deref(),
            Some("MP3")
        );
        assert_eq!(label(&info("m4a", None, None)).as_deref(), Some("M4A"));
    }

    #[test]
    fn nothing_known_gives_no_label() {
        assert_eq!(label(&info("", None, None)), None);
    }

    #[test]
    fn an_unknown_codec_is_shown_as_the_source_named_it() {
        assert_eq!(
            label(&info("mka", Some("dts"), None)).as_deref(),
            Some("DTS")
        );
    }
}
