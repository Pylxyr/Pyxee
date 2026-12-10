use serde::{Deserialize, Serialize};

/// A playable item, independent of where it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Opaque key a `MusicSource` understands, e.g. `yt:<video id>` or `file:<path>`.
    pub key: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<String>,
    /// The release the song is on, when it is known: what a file's tags say, or the album `YouTube` Music links the
    /// song to. Absent for videos, uploads and songs saved before albums were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Album>,
}

/// The album (or single, EP) a song is on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Album {
    pub title: String,
    /// `YouTube` Music's id for the release's page (`MPREb_...`); `None` for a file's album.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// Whether `url` is one of `YouTube`'s stills of a video (`https://i.ytimg.com/vi/<id>/hqdefault.jpg`,
/// also `vi_webp` and the numbered hosts `i9.ytimg.com`) rather than a cover chosen for the song.
#[must_use]
pub fn is_video_still(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let ytimg = host == "ytimg.com" || host.ends_with(".ytimg.com");
    ytimg && (path.starts_with("vi/") || path.starts_with("vi_webp/"))
}

/// What search shows when it does not know the artist.
pub const UNKNOWN_ARTIST: &str = "Unknown artist";

/// Facts learned about a song after it was first listed, e.g. when its stream is resolved.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackDetails {
    pub artist: Option<String>,
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<String>,
    /// The song this entry plays instead: the album or single version of a music video or an upload. The entry
    /// becomes that song (key, title, artist, length and cover), so it is played, shown, saved and scrobbled as the song.
    pub version: Option<Track>,
}

impl Track {
    #[must_use]
    pub fn artist_known(&self) -> bool {
        let a = self.artist.trim();
        !a.is_empty() && !a.eq_ignore_ascii_case(UNKNOWN_ARTIST)
    }

    /// Fills in what is missing and returns whether anything changed. A known artist and a known
    /// duration are never overwritten (search results may be better curated than the stream's
    /// metadata). The cover is the resolver's only where the song has none, or has a still of its
    /// video (then the resolver's, the largest on offer, is a sharper copy): a cover the catalogue
    /// chose (`YouTube` Music's album art) is kept, because the stream's picture is the video's
    /// thumbnail, which for an upload is whatever its uploader drew (a playlist's artwork, a frame
    /// of a music video), not the song's cover.
    pub fn fill(&mut self, d: &TrackDetails) -> bool {
        let before = self.clone();
        if let Some(song) = d.version.as_ref().filter(|v| !v.key.is_empty()) {
            let mut song = song.clone();
            if !song.artist_known() {
                song.artist = std::mem::take(&mut self.artist);
            }
            song.thumbnail = song.thumbnail.or_else(|| self.thumbnail.take());
            // The song version's own release; the entry's when it names none (a music video seldom has one).
            song.album = song.album.or_else(|| self.album.take());
            *self = song;
        }
        if let Some(a) = d.artist.as_deref().map(str::trim).filter(|a| !a.is_empty())
            && !self.artist_known()
        {
            self.artist = a.to_string();
        }
        if let Some(ms) = d.duration_ms.filter(|ms| *ms > 0)
            && self.duration_ms.is_none_or(|cur| cur == 0)
        {
            self.duration_ms = Some(ms);
        }
        if let Some(t) = d.thumbnail.as_ref().filter(|t| !t.is_empty())
            && self
                .thumbnail
                .as_deref()
                .is_none_or(|own| own.is_empty() || is_video_still(own))
        {
            self.thumbnail = Some(t.clone());
        }
        *self != before
    }

    #[must_use]
    pub fn new(key: &str, title: &str, artist: &str) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            duration_ms: None,
            thumbnail: None,
            album: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALBUM: &str = "https://lh3.googleusercontent.com/album=w544-h544-l90-rj";
    const STILL: &str = "https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg";
    const BIG_STILL: &str = "https://i.ytimg.com/vi/abcdefghijk/maxresdefault.jpg";

    fn cover(thumbnail: &str) -> TrackDetails {
        TrackDetails {
            thumbnail: Some(thumbnail.to_string()),
            ..TrackDetails::default()
        }
    }

    #[test]
    fn video_stills_are_told_from_chosen_covers() {
        for still in [
            STILL,
            BIG_STILL,
            "https://i.ytimg.com/vi_webp/abcdefghijk/sddefault.webp",
            "https://i9.ytimg.com/vi/abcdefghijk/mqdefault.jpg?sqp=x",
        ] {
            assert!(is_video_still(still), "{still}");
        }
        for chosen in [
            ALBUM,
            "https://yt3.googleusercontent.com/x=w544-h544",
            "https://yt3.ggpht.com/a",
            "https://i.ytimg.com/an_webp/abcdefghijk/x.webp",
            "http://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg",
            "https://evil.example/i.ytimg.com/vi/x",
            "https://notytimg.com/vi/x",
            "",
        ] {
            assert!(!is_video_still(chosen), "{chosen}");
        }
    }

    #[test]
    fn the_album_art_a_song_was_listed_with_is_not_replaced_by_its_video_thumbnail() {
        // A YouTube Music row shows the album's cover; the stream of an upload brings the uploader's picture.
        let mut t = Track::new("yt:abcdefghijk", "A Thousand Miles", "Vanessa Carlton");
        t.thumbnail = Some(ALBUM.into());
        assert!(!t.fill(&cover(BIG_STILL)));
        assert_eq!(t.thumbnail.as_deref(), Some(ALBUM));
    }

    #[test]
    fn a_missing_cover_or_a_small_still_takes_the_resolvers_picture() {
        let mut none = Track::new("yt:abcdefghijk", "S", "A");
        assert!(none.fill(&cover(BIG_STILL)));
        assert_eq!(none.thumbnail.as_deref(), Some(BIG_STILL));

        let mut empty = Track::new("yt:abcdefghijk", "S", "A");
        empty.thumbnail = Some(String::new());
        assert!(empty.fill(&cover(BIG_STILL)));
        assert_eq!(empty.thumbnail.as_deref(), Some(BIG_STILL));

        let mut small = Track::new("yt:abcdefghijk", "S", "A");
        small.thumbnail = Some(STILL.into());
        assert!(small.fill(&cover(BIG_STILL)));
        assert_eq!(small.thumbnail.as_deref(), Some(BIG_STILL));
    }

    #[test]
    fn an_entry_becomes_its_song_version_and_keeps_what_the_song_lacks() {
        let mut video = Track::new(
            "yt:abcdefghijk",
            "A Thousand Miles (Official Video)",
            "Vanessa Carlton",
        );
        video.thumbnail = Some(STILL.into());
        let mut song = Track::new("yt:songversion", "A Thousand Miles", "Vanessa Carlton");
        song.duration_ms = Some(237_000);
        song.thumbnail = Some(ALBUM.into());
        let d = TrackDetails {
            version: Some(song.clone()),
            ..TrackDetails::default()
        };
        assert!(video.fill(&d));
        assert_eq!(video, song);
        // Asked again (a second report): nothing changes.
        assert!(!video.fill(&d));

        let mut bare = Track::new("yt:abcdefghijk", "T", "Known Artist");
        bare.thumbnail = Some(STILL.into());
        let d = TrackDetails {
            version: Some(Track::new("yt:songversion", "T", UNKNOWN_ARTIST)),
            ..TrackDetails::default()
        };
        assert!(bare.fill(&d));
        assert_eq!(
            (
                bare.key.as_str(),
                bare.artist.as_str(),
                bare.thumbnail.as_deref()
            ),
            ("yt:songversion", "Known Artist", Some(STILL))
        );
    }

    #[test]
    fn an_empty_cover_from_the_resolver_changes_nothing() {
        let mut t = Track::new("yt:abcdefghijk", "S", "A");
        t.thumbnail = Some(STILL.into());
        assert!(!t.fill(&cover("")));
        assert!(!t.fill(&TrackDetails::default()));
        assert_eq!(t.thumbnail.as_deref(), Some(STILL));
    }
}
