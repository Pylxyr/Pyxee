//! Track keys: the one place that says what `yt:<id>` and `file:<path>` mean. A key travels through the player, the
//! queue, the library and the UI as text, so everything that builds or reads one goes through here, and a key from
//! outside (the webview can send any text) is parsed once, with the same rules everywhere.

use std::path::Path;

const YOUTUBE: &str = "yt:";
const FILE: &str = "file:";

/// What a key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKey<'a> {
    /// A `YouTube` video (a plain id: it goes into a URL later).
    Youtube(&'a str),
    /// A file on this computer.
    File(&'a str),
}

/// A plain video id: at most 64 of letters, digits, `_` and `-`. It goes into a URL, so nothing else is let through.
#[must_use]
pub fn is_video_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A path that is on this computer: not a network path (`\\host\share`, `//host/x`), which Windows would contact with
/// the person's credentials just to look for the file, not a device path (`\\?\`, `\\.\`, `\??\`), and without a NUL.
fn is_local_path(path: &str) -> bool {
    // Windows reads `/` and `\` alike, so any two separators at the start (`\/host`, `/\host`) name a network path.
    let separator = |b: &u8| matches!(b, b'/' | b'\\');
    let two_separators = path
        .as_bytes()
        .iter()
        .take(2)
        .filter(|b| separator(b))
        .count()
        == 2;
    !path.is_empty() && !two_separators && !path.starts_with("\\??\\") && !path.contains('\0')
}

/// Reads a key. `None` for anything that is neither a valid `yt:` key nor a `file:` key with a local path.
pub fn parse(key: &str) -> Option<TrackKey<'_>> {
    if let Some(id) = key.strip_prefix(YOUTUBE) {
        return is_video_id(id).then_some(TrackKey::Youtube(id));
    }
    key.strip_prefix(FILE)
        .filter(|p| is_local_path(p))
        .map(TrackKey::File)
}

/// Whether the key names a local file (which source plays it), whatever follows the prefix.
#[must_use]
pub fn is_file(key: &str) -> bool {
    key.starts_with(FILE)
}

/// The key of a `YouTube` video.
#[must_use]
pub fn youtube(id: &str) -> String {
    format!("{YOUTUBE}{id}")
}

/// The key of a local file.
#[must_use]
pub fn file(path: &Path) -> String {
    format!("{FILE}{}", path.display())
}

/// 32-bit FNV-1a: small, and the same on every platform and in every version.
fn fnv1a32(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
    })
}

/// The name a song is kept under in every cache that stores something of it in a file (the kept audio, what was
/// measured): the source it comes from and its id, then a hash of the exact id, because the file systems these folders
/// live on (NTFS, APFS) do not tell `a` from `A` and `YouTube`'s ids do (`yt-dQw4w9WgXcQ-1b2f6d8e`). Only letters,
/// digits, `_` and `-`. `None` for a file on this PC, which is not kept, and anything that is not a valid key.
#[must_use]
pub fn cache_id(key: &str) -> Option<String> {
    match parse(key)? {
        TrackKey::Youtube(id) => Some(format!("yt-{id}-{:08x}", fnv1a32(id.as_bytes()))),
        TrackKey::File(_) => None,
    }
}

/// The key that `cache_id` made `name`, when it did (`None` for anything else, an older name included).
#[must_use]
pub fn key_of_cache_id(name: &str) -> Option<String> {
    let (id, hash) = name.strip_prefix("yt-")?.rsplit_once('-')?;
    (is_video_id(id) && hash == format!("{:08x}", fnv1a32(id.as_bytes()))).then(|| youtube(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cache_name_names_the_source_tells_ids_apart_by_case_and_leads_back_to_its_key() {
        let a = cache_id("yt:dQw4w9WgXcQ").unwrap();
        let b = cache_id("yt:dqw4w9wgxcq").unwrap();
        assert!(a.starts_with("yt-dQw4w9WgXcQ-") && a.len() == "yt-".len() + 11 + 9);
        assert_ne!(
            a.to_ascii_lowercase(),
            b.to_ascii_lowercase(),
            "still different where case is not"
        );
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        );
        assert_eq!(key_of_cache_id(&a).as_deref(), Some("yt:dQw4w9WgXcQ"));
        // An id with dashes of its own still splits right.
        let dashed = cache_id("yt:a-b-c").unwrap();
        assert_eq!(key_of_cache_id(&dashed).as_deref(), Some("yt:a-b-c"));
        // Older names, other files and other keys are not cache names.
        assert_eq!(key_of_cache_id("yt-dQw4w9WgXcQ"), None);
        assert_eq!(key_of_cache_id("dQw4w9WgXcQ"), None);
        assert_eq!(key_of_cache_id("yt-dQw4w9WgXcQ-00000000"), None);
        assert_eq!(cache_id("file:C:/music/a.flac"), None);
        assert_eq!(cache_id("yt:../../etc/passwd"), None);
        // Stable between versions: changing it would orphan every kept file.
        assert_eq!(fnv1a32(b""), 0x811c_9dc5);
        assert_eq!(fnv1a32(b"a"), 0xe40c_292c);
    }

    #[test]
    fn keys_round_trip() {
        assert_eq!(
            parse(&youtube("dQw4w9WgXcQ")),
            Some(TrackKey::Youtube("dQw4w9WgXcQ"))
        );
        let k = file(Path::new("/music/a b.flac"));
        assert_eq!(parse(&k), Some(TrackKey::File("/music/a b.flac")));
        assert!(is_file(&k));
        assert!(!is_file("yt:abc"));
    }

    #[test]
    fn only_plain_video_ids_are_let_through() {
        for bad in [
            "", "yt:", "yt:a b", "yt:a/b", "yt:a?x=1", "yt:ä", "file:", "http://x", "abc",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert!(parse(&youtube(&"a".repeat(64))).is_some());
        assert!(parse(&youtube(&"a".repeat(65))).is_none());
        assert!(is_video_id("a-b_C9"));
        assert!(!is_video_id("a.b"));
    }

    #[test]
    fn a_file_key_keeps_every_character_of_the_path() {
        let p = "C:\\Users\\me\\Music\\a:b #1.mp3";
        assert_eq!(parse(&format!("file:{p}")), Some(TrackKey::File(p)));
    }

    #[test]
    fn a_network_or_device_path_is_not_a_file_key() {
        // The webview can send any key; naming a network share must not get as far as touching it.
        for bad in [
            r"file:\\attacker\share\a.mp3",
            "file://attacker/share/a.mp3",
            r"file:\\?\C:\a.mp3",
            r"file:\\.\pipe\x",
            r"file:\/attacker\share\a.mp3",
            r"file:/\attacker\share\a.mp3",
            r"file:\/?\C:\a.mp3",
            r"file:\??\UNC\attacker\share\a.mp3",
            "file:/tmp/a\0.mp3",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert!(parse("file:/tmp/a.mp3").is_some());
        assert!(parse(r"file:C:\Music\a.mp3").is_some());
    }
}
