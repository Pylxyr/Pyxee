//! The typed contract between Rust and the UI. TypeScript types are generated from these
//! (`cargo test -p pyxee-app` writes them to `ui/src/lib/bindings`), so the two sides cannot drift.

use pyxee_core::{Command, EntryId, Failure, Origin, Player, Repeat, Track, Transport};
use pyxee_sources::{
    AlbumInfo, ArtistInfo, ArtistRef, ExploreShelf, GenreInfo, PlaylistInfo, SearchFilter,
    SearchItem, SourceError,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackDto {
    pub key: String,
    pub title: String,
    pub artist: String,
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<String>,
    /// The album the song is on, when it is known (left out otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub album: Option<AlbumRefDto>,
}

/// The album a song is on: its title, and for a song from `YouTube` Music the id of the release's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumRefDto {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
}

impl From<&pyxee_core::Album> for AlbumRefDto {
    fn from(a: &pyxee_core::Album) -> Self {
        Self {
            title: a.title.clone(),
            id: a.id.clone(),
        }
    }
}

impl From<&pyxee_sources::TrackAlbum> for AlbumRefDto {
    fn from(a: &pyxee_sources::TrackAlbum) -> Self {
        Self {
            title: a.title.clone(),
            id: a.id.clone(),
        }
    }
}

impl From<AlbumRefDto> for pyxee_core::Album {
    fn from(a: AlbumRefDto) -> Self {
        Self {
            title: a.title,
            id: a.id,
        }
    }
}

/// An album or playlist of `YouTube` Music kept in the library (Save on its page); its songs are asked for when it opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SavedReleaseDto {
    /// `YouTube` Music's id for its songs (`OLAK5uy_...` for an album).
    pub id: String,
    pub title: String,
    pub artist: String,
    pub subtitle: String,
    pub thumbnail: Option<String>,
    #[ts(type = "number")]
    pub saved_at: i64,
}

/// A song, artist or album of a review and how often it was played; `track` is the song, or the artist's or album's
/// most played song (its cover, and the way to find it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RankedDto {
    pub name: String,
    pub track: TrackDto,
    #[ts(type = "number")]
    pub plays: usize,
}

/// Plays and listening time in one stretch of a review (a month).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StretchDto {
    #[ts(type = "number")]
    pub plays: usize,
    /// Each play counted as the whole song.
    #[ts(type = "number")]
    pub listened_ms: u64,
}

/// "Your year in music": what the history says about a span of time, worked out on this device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewDto {
    #[ts(type = "number")]
    pub plays: usize,
    #[ts(type = "number")]
    pub listened_ms: u64,
    /// Different songs played.
    #[ts(type = "number")]
    pub songs: usize,
    pub top_songs: Vec<RankedDto>,
    pub top_artists: Vec<RankedDto>,
    pub top_albums: Vec<RankedDto>,
    /// One per stretch between two of the bounds asked for.
    pub stretches: Vec<StretchDto>,
    /// The first play the history holds at all (ms since 1970).
    #[ts(type = "number | null")]
    pub first_play: Option<i64>,
}

/// One of the lists made from the listener's own listening (Library -> Playlists).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SmartListIdDto {
    MostPlayed,
    RecentlyAdded,
    LikedUnplayed,
    Forgotten,
}

/// A list made from the listener's own listening, worked out on this device whenever it is asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SmartListDto {
    pub id: SmartListIdDto,
    pub tracks: Vec<TrackDto>,
}

/// Where an album of Library's Albums comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AlbumSourceDto {
    /// Songs on this device (the chosen folders; on Android, the phone's).
    Device,
    /// Songs kept in the library (liked or in a playlist).
    Saved,
}

/// One album of Library's Albums (see `albums.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumSummaryDto {
    /// Names the album for `library_album`; opaque to the window.
    pub key: String,
    pub title: String,
    pub artist: String,
    /// The year of release, when the songs' tags give one (files only).
    pub year: Option<u32>,
    pub thumbnail: Option<String>,
    pub song_count: u32,
    #[ts(type = "number")]
    pub duration_ms: u64,
    /// When the newest of its songs came into the library or onto the device (ms since 1970).
    #[ts(type = "number")]
    pub added_at: i64,
    pub source: AlbumSourceDto,
    /// `YouTube` Music's id for the release (`MPREb_...`), when its songs name one.
    pub release_id: Option<String>,
}

/// Library's Albums: every album, the most recently added first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumsDto {
    pub albums: Vec<AlbumSummaryDto>,
    /// Saved songs whose album is not known yet (Refresh covers looks them up).
    pub without_album: u32,
}

/// What a library backup holds (Settings > Library: restore), to say before it replaces the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BackupSummaryDto {
    /// When it was made (ms since 1970).
    #[ts(type = "number")]
    pub made_at: i64,
    pub likes: u32,
    pub playlists: u32,
    /// Songs in all its playlists together.
    pub playlist_songs: u32,
    pub plays: u32,
    pub saved_releases: u32,
}

/// One artist of Library's Artists (see `artists.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistSummaryDto {
    /// Names the artist in the list; opaque to the window.
    pub key: String,
    /// As most of its songs write it.
    pub name: String,
    pub song_count: u32,
    /// When its newest song came into the library (ms).
    #[ts(type = "number")]
    pub added_at: i64,
    /// The cover of its newest saved song; none for an artist only on this device.
    pub thumbnail: Option<String>,
    /// Some of its songs are on this device.
    pub on_device: bool,
}

/// Library's Artists: every artist, the one with the most songs first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistsDto {
    pub artists: Vec<ArtistSummaryDto>,
}

/// One album with its songs in playing order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumPageDto {
    pub album: AlbumSummaryDto,
    pub tracks: Vec<TrackDto>,
}

/// A listed song (a search result, a file, a song version) as the player keeps it.
#[must_use]
pub fn track_of(t: &pyxee_sources::TrackInfo) -> Track {
    Track {
        key: t.key.clone(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        duration_ms: t.duration_ms,
        thumbnail: t.thumbnail.clone(),
        album: t.album.as_ref().map(|a| pyxee_core::Album {
            title: a.title.clone(),
            id: a.id.clone(),
        }),
    }
}

/// The picture a song gets when it has none of its own: a song on this PC shows the cover in its file or folder (see
/// `pyxee_sources::local::cover_url`). Songs saved before covers were read (queue, playlists, likes, history) carry no
/// thumbnail, so they are given the address here, where every list on its way to the window passes. The answer for a
/// song with no picture is "not found", and the window shows its placeholder.
fn own_or_local_cover(key: &str, thumbnail: Option<&String>) -> Option<String> {
    if let Some(own) = thumbnail {
        return Some(own.clone());
    }
    match pyxee_sources::key::parse(key) {
        Some(pyxee_sources::key::TrackKey::File(path)) => Some(pyxee_sources::local::cover_url(
            std::path::Path::new(path),
            0,
        )),
        _ => None,
    }
}

impl From<&Track> for TrackDto {
    fn from(t: &Track) -> Self {
        Self {
            key: t.key.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration_ms: t.duration_ms,
            thumbnail: own_or_local_cover(&t.key, t.thumbnail.as_ref()),
            album: t.album.as_ref().map(AlbumRefDto::from),
        }
    }
}

impl From<&pyxee_sources::TrackInfo> for TrackDto {
    fn from(t: &pyxee_sources::TrackInfo) -> Self {
        Self {
            key: t.key.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration_ms: t.duration_ms,
            thumbnail: own_or_local_cover(&t.key, t.thumbnail.as_ref()),
            album: t.album.as_ref().map(AlbumRefDto::from),
        }
    }
}

impl From<TrackDto> for Track {
    fn from(t: TrackDto) -> Self {
        Self {
            key: t.key,
            title: t.title,
            artist: t.artist,
            duration_ms: t.duration_ms,
            thumbnail: t.thumbnail,
            // A blank title from the window is no album.
            album: t
                .album
                .filter(|a| !a.title.trim().is_empty())
                .map(pyxee_core::Album::from),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OriginDto {
    User,
    Radio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EntryDto {
    #[ts(type = "number")]
    pub id: u64,
    pub track: TrackDto,
    pub origin: OriginDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum FailureDto {
    Offline,
    RateLimited,
    Unavailable,
    Decode,
    // A song on this PC whose file is gone; `message` says where it was and why it may be gone.
    FileMissing { message: String },
    Expired { status: Option<u16> },
    Other { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum TransportDto {
    Idle,
    Loading {
        #[ts(type = "number")]
        id: u64,
    },
    Playing {
        #[ts(type = "number")]
        id: u64,
    },
    Paused {
        #[ts(type = "number")]
        id: u64,
        loaded: bool,
    },
    Stalled {
        #[ts(type = "number")]
        id: u64,
    },
    Failed {
        #[ts(type = "number")]
        id: u64,
        failure: FailureDto,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RepeatDto {
    Off,
    All,
    One,
}

/// Sent instead of the whole state when only the playback position moved (about four times a second while playing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PositionDto {
    /// The `seq` the full state would have had; same ordering rule as `PlayerStateDto::seq`.
    #[ts(type = "number")]
    pub seq: u64,
    #[ts(type = "number")]
    pub position_ms: u64,
}

/// Everything the UI needs to draw the player and the queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayerStateDto {
    /// Order of publication, assigned while the player is locked. Events can reach the UI out of order (two threads
    /// publish), so the UI keeps the state with the highest `seq` and drops a lower one that arrives late.
    #[ts(type = "number")]
    pub seq: u64,
    pub transport: TransportDto,
    /// What the user can hear right now.
    #[ts(type = "number | null")]
    pub audible: Option<u64>,
    /// Requested but not yet audible.
    #[ts(type = "number | null")]
    pub loading: Option<u64>,
    #[ts(type = "number")]
    pub position_ms: u64,
    pub repeat: RepeatDto,
    pub shuffle: bool,
    pub autoplay: bool,
    pub can_undo: bool,
    pub queue: Vec<EntryDto>,
    /// The selected entry (audible, loading or restored-paused).
    #[ts(type = "number | null")]
    pub current: Option<u64>,
    #[ts(type = "Array<number>")]
    pub upcoming: Vec<u64>,
    /// The next automatic attempt at the failed song, while it is failed for a reason that passes (offline, rate
    /// limited). The UI says it will be tried again; it does not count down.
    pub revival: Option<RevivalDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RevivalDto {
    /// 1 for the first attempt after the failure.
    pub attempt: u8,
    /// How long after the failure it is made.
    #[ts(type = "number")]
    pub after_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum CommandDto {
    PlayEntry {
        #[ts(type = "number")]
        id: u64,
    },
    PlayTracks {
        tracks: Vec<TrackDto>,
        #[ts(type = "number")]
        start: usize,
    },
    Toggle,
    Pause,
    Resume,
    Next,
    Previous,
    Seek {
        #[ts(type = "number")]
        ms: u64,
    },
    Retry,
    SetRepeat {
        repeat: RepeatDto,
    },
    SetShuffle {
        on: bool,
    },
    SetAutoplay {
        on: bool,
    },
    AddToQueue {
        track: TrackDto,
    },
    PlayNext {
        track: TrackDto,
    },
    /// Several songs at the end of the queue, in this order.
    AddAllToQueue {
        tracks: Vec<TrackDto>,
    },
    /// Several songs right after the current one, playing in this order.
    PlayAllNext {
        tracks: Vec<TrackDto>,
    },
    Remove {
        #[ts(type = "number")]
        id: u64,
    },
    Move {
        #[ts(type = "number")]
        id: u64,
        #[ts(type = "number")]
        to: usize,
    },
    /// Reorders Up next: `to` counts among the upcoming songs, 0 = plays next.
    MoveUpcoming {
        #[ts(type = "number")]
        id: u64,
        #[ts(type = "number")]
        to: usize,
    },
    /// The sleep timer's "stop after this song".
    StopAfterCurrent {
        on: bool,
    },
    Clear,
    Undo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SearchFilterDto {
    All,
    Songs,
    Videos,
    Albums,
    Artists,
    Playlists,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FilterInfoDto {
    pub filter: SearchFilterDto,
    /// False when the current source cannot serve this filter yet (the UI shows it disabled).
    pub supported: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum SearchItemDto {
    Track {
        track: TrackDto,
    },
    Playlist {
        key: String,
        title: String,
        uploader: String,
        thumbnail: Option<String>,
    },
    Artist {
        key: String,
        name: String,
        thumbnail: Option<String>,
    },
    /// An album, single or EP; `key` is `yt-album:<its playlist id>`.
    Album {
        key: String,
        title: String,
        artist: String,
        subtitle: String,
        thumbnail: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchResponseDto {
    pub items: Vec<SearchItemDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SearchErrorKind {
    Offline,
    RateLimited,
    ToolMissing,
    Unsupported,
    Other,
}

/// Why a search failed, in a form the UI can explain and offer a retry for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchErrorDto {
    pub kind: SearchErrorKind,
    pub message: String,
}

impl From<&SourceError> for SearchErrorDto {
    fn from(e: &SourceError) -> Self {
        let kind = match e {
            SourceError::Offline => SearchErrorKind::Offline,
            SourceError::RateLimited | SourceError::Forbidden => SearchErrorKind::RateLimited,
            SourceError::ToolMissing(_) => SearchErrorKind::ToolMissing,
            SourceError::Unsupported(_) => SearchErrorKind::Unsupported,
            _ => SearchErrorKind::Other,
        };
        Self {
            kind,
            message: e.to_string(),
        }
    }
}

impl From<SearchFilterDto> for SearchFilter {
    fn from(f: SearchFilterDto) -> Self {
        match f {
            SearchFilterDto::All => SearchFilter::All,
            SearchFilterDto::Songs => SearchFilter::Songs,
            SearchFilterDto::Videos => SearchFilter::Videos,
            SearchFilterDto::Albums => SearchFilter::Albums,
            SearchFilterDto::Artists => SearchFilter::Artists,
            SearchFilterDto::Playlists => SearchFilter::Playlists,
        }
    }
}

impl From<SearchFilter> for SearchFilterDto {
    fn from(f: SearchFilter) -> Self {
        match f {
            SearchFilter::All => SearchFilterDto::All,
            SearchFilter::Songs => SearchFilterDto::Songs,
            SearchFilter::Videos => SearchFilterDto::Videos,
            SearchFilter::Albums => SearchFilterDto::Albums,
            SearchFilter::Artists => SearchFilterDto::Artists,
            SearchFilter::Playlists => SearchFilterDto::Playlists,
        }
    }
}

impl From<&SearchItem> for SearchItemDto {
    fn from(i: &SearchItem) -> Self {
        match i {
            SearchItem::Track(t) => SearchItemDto::Track {
                track: TrackDto::from(t),
            },
            SearchItem::Playlist {
                key,
                title,
                uploader,
                thumbnail,
            } => SearchItemDto::Playlist {
                key: key.clone(),
                title: title.clone(),
                uploader: uploader.clone(),
                thumbnail: thumbnail.clone(),
            },
            SearchItem::Artist {
                key,
                name,
                thumbnail,
            } => SearchItemDto::Artist {
                key: key.clone(),
                name: name.clone(),
                thumbnail: thumbnail.clone(),
            },
            SearchItem::Album {
                key,
                title,
                artist,
                subtitle,
                thumbnail,
            } => SearchItemDto::Album {
                key: key.clone(),
                title: title.clone(),
                artist: artist.clone(),
                subtitle: subtitle.clone(),
                thumbnail: thumbnail.clone(),
            },
        }
    }
}

/// An album or single on an Explore shelf.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumDto {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
}

impl From<&AlbumInfo> for AlbumDto {
    fn from(a: &AlbumInfo) -> Self {
        Self {
            id: a.id.clone(),
            title: a.title.clone(),
            artist: a.artist.clone(),
            thumbnail: a.thumbnail.clone(),
        }
    }
}

/// A genre or mood of `YouTube` Music's "Moods & genres" page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GenreDto {
    pub title: String,
    pub params: String,
}

impl From<&GenreInfo> for GenreDto {
    fn from(g: &GenreInfo) -> Self {
        Self {
            title: g.title.clone(),
            params: g.params.clone(),
        }
    }
}

/// A `YouTube` Music playlist as a cover tile on a genre page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaylistCoverDto {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail: Option<String>,
}

impl From<&PlaylistInfo> for PlaylistCoverDto {
    fn from(p: &PlaylistInfo) -> Self {
        Self {
            id: p.id.clone(),
            title: p.title.clone(),
            subtitle: p.subtitle.clone(),
            thumbnail: p.thumbnail.clone(),
        }
    }
}

/// Another artist as a tile on an artist page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistRefDto {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub thumbnail: Option<String>,
    /// The artist's station (`station_get` plays it), when the tile offers one.
    pub station: Option<String>,
}

impl From<&ArtistRef> for ArtistRefDto {
    fn from(a: &ArtistRef) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            subtitle: a.subtitle.clone(),
            thumbnail: a.thumbnail.clone(),
            station: a.station.clone(),
        }
    }
}

/// An artist's page: the header, the top songs, the shelves under them and the artists like this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistDto {
    pub id: String,
    pub name: String,
    pub banner: Option<String>,
    pub audience: Option<String>,
    pub about: Option<String>,
    pub top: Vec<TrackDto>,
    pub shelves: Vec<ExploreShelfDto>,
    pub similar: Vec<ArtistRefDto>,
    /// The artist's own station (the page's Mix), when it has one.
    pub station: Option<String>,
}

impl From<&ArtistInfo> for ArtistDto {
    fn from(a: &ArtistInfo) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
            banner: a.banner.clone(),
            audience: a.audience.clone(),
            about: a.about.clone(),
            top: a.top.iter().map(TrackDto::from).collect(),
            shelves: a.shelves.iter().map(ExploreShelfDto::from).collect(),
            similar: a.similar.iter().map(ArtistRefDto::from).collect(),
            station: a.station.clone(),
        }
    }
}

/// One row of `YouTube` Music's Explore page: songs to play, albums to look up, or playlists to play.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ExploreShelfDto {
    Playlists {
        id: String,
        title: String,
        playlists: Vec<PlaylistCoverDto>,
    },
    Songs {
        id: String,
        title: String,
        tracks: Vec<TrackDto>,
    },
    Albums {
        id: String,
        title: String,
        albums: Vec<AlbumDto>,
    },
    /// Artists in rank order (the charts' top artists).
    Artists {
        id: String,
        title: String,
        artists: Vec<ArtistRefDto>,
    },
}

/// A country `YouTube` Music keeps charts for (`ZZ` is the world).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChartCountryDto {
    pub code: String,
    pub name: String,
}

/// `YouTube` Music's charts for one country.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChartsDto {
    pub country: Option<ChartCountryDto>,
    pub countries: Vec<ChartCountryDto>,
    pub shelves: Vec<ExploreShelfDto>,
}

impl From<&pyxee_sources::Charts> for ChartsDto {
    fn from(c: &pyxee_sources::Charts) -> Self {
        let country = |c: &pyxee_sources::ChartCountry| ChartCountryDto {
            code: c.code.clone(),
            name: c.name.clone(),
        };
        Self {
            country: c.country.as_ref().map(country),
            countries: c.countries.iter().map(country).collect(),
            shelves: c.shelves.iter().map(ExploreShelfDto::from).collect(),
        }
    }
}

impl From<&ExploreShelf> for ExploreShelfDto {
    fn from(s: &ExploreShelf) -> Self {
        match s {
            ExploreShelf::Songs { id, title, tracks } => ExploreShelfDto::Songs {
                id: id.clone(),
                title: title.clone(),
                tracks: tracks.iter().map(TrackDto::from).collect(),
            },
            ExploreShelf::Playlists {
                id,
                title,
                playlists,
            } => ExploreShelfDto::Playlists {
                id: id.clone(),
                title: title.clone(),
                playlists: playlists.iter().map(PlaylistCoverDto::from).collect(),
            },
            ExploreShelf::Albums { id, title, albums } => ExploreShelfDto::Albums {
                id: id.clone(),
                title: title.clone(),
                albums: albums.iter().map(AlbumDto::from).collect(),
            },
            ExploreShelf::Artists { id, title, artists } => ExploreShelfDto::Artists {
                id: id.clone(),
                title: title.clone(),
                artists: artists.iter().map(ArtistRefDto::from).collect(),
            },
        }
    }
}

/// Whether the listener's own Spotify app is set and signed in (Settings > Connections).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpotifyStatusDto {
    pub client_id: Option<String>,
    pub connected: bool,
    /// The browser is open on Spotify's sign-in page.
    pub signing_in: bool,
    /// The sign-in is kept between runs (the Windows Credential Manager); elsewhere only until Pyxee quits.
    pub kept: bool,
}

/// One of the listener's Spotify playlists (or their Liked Songs, id `liked`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpotifyPlaylistDto {
    pub id: String,
    pub name: String,
    pub owner: String,
    /// How many songs; `null` when Spotify does not share them (a playlist the listener only follows).
    pub total: Option<u32>,
    pub image: Option<String>,
}

// ------------------------------------------------------------------ library

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaylistSummaryDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    #[ts(type = "number")]
    pub track_count: usize,
    #[ts(type = "number")]
    pub updated_at: i64,
    pub thumbnail: Option<String>,
}

/// The songs kept on this PC after they were played, and how much room they may take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioCacheDto {
    pub request_status: String,
    pub songs: u32,
    pub used_mb: u32,
    /// 0: nothing is kept.
    pub limit_mb: u32,
}

/// The lists kept offline (see `crate::offline`) and how far keeping them has got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OfflineDto {
    pub lists: Vec<OfflineListDto>,
    pub state: OfflineStateDto,
    /// The title of the song being downloaded.
    pub current: Option<String>,
    /// Songs that could not be downloaded; they are tried again later.
    pub failed: u32,
}

/// One list kept offline: `liked` or `playlist:<id>`, its songs that can be kept, and how many of them are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OfflineListDto {
    pub list: String,
    pub songs: u32,
    pub kept: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OfflineStateDto {
    /// Every song that can be kept is (or no list is kept).
    Ready,
    Downloading,
    /// Waiting for a connection that is not metered (or for the listener to allow downloading ahead on it).
    Metered,
    /// The offline cache's limit leaves no room for more.
    Full,
    /// Offline songs are turned off (their limit is 0).
    CacheOff,
}

/// The folders the listener chose for the songs on this PC, and where the scan of them stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LocalLibraryDto {
    /// Increases with every change, so the UI can tell an old push from a new one.
    pub revision: u32,
    pub folders: Vec<String>,
    pub track_count: u32,
    /// A scan is running: the song count may still grow.
    pub scanning: bool,
    /// Chosen folders the last scan could not list (a drive that is not connected, a renamed folder): their songs are
    /// kept, but cannot be played until the folder is back.
    pub unreachable: Vec<String>,
    /// Android: the files the listener added with the document picker (their addresses), which can be taken out.
    pub picked: Vec<String>,
    /// Android: whether the app may read the phone's music: `granted`, `denied` (asked, and refused: only the system's
    /// settings can change it now) or `prompt`. `None` on the desktop, which has folders instead.
    pub music_access: Option<String>,
}

/// What the UI keeps in sync with the library: which songs are liked and the playlist list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibrarySnapshotDto {
    /// Increases with every change, so the UI can tell when a detail view is out of date.
    #[ts(type = "number")]
    pub revision: u64,
    pub liked_keys: Vec<String>,
    pub playlists: Vec<PlaylistSummaryDto>,
    #[ts(type = "number")]
    pub history_count: usize,
    /// Albums and playlists of `YouTube` Music saved to the library, the most recently saved first.
    pub saved_releases: Vec<SavedReleaseDto>,
    /// Set when the library file could not be opened: the app then runs without saving.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaylistEntryDto {
    #[ts(type = "number")]
    pub entry_id: i64,
    pub track: TrackDto,
    /// When it was put in the playlist (ms since 1970); `null` for entries older than that record.
    #[ts(type = "number | null")]
    pub added_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaylistDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
    pub entries: Vec<PlaylistEntryDto>,
}

/// Handed back by delete so the UI can offer Undo by sending it to `playlist_restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaylistSnapshotDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
    pub entries: Vec<PlaylistEntryDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemovedEntryDto {
    #[ts(type = "number")]
    pub playlist_id: i64,
    #[ts(type = "number")]
    pub entry_id: i64,
    #[ts(type = "number")]
    pub position: usize,
    pub track: TrackDto,
    #[ts(type = "number | null")]
    pub added_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AddResultDto {
    #[ts(type = "number")]
    pub added: usize,
    #[ts(type = "number")]
    pub skipped: usize,
    /// Titles of added songs that look like another version of one the playlist already holds.
    pub versions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistoryItemDto {
    pub track: TrackDto,
    #[ts(type = "number")]
    pub played_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HomeDto {
    pub quick_picks: Vec<TrackDto>,
    pub recent: Vec<TrackDto>,
    #[ts(type = "number")]
    pub liked_count: usize,
}

/// Where the log lives, so the UI can show it and open the folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogInfoDto {
    pub dir: String,
    pub file: String,
    /// False when logging is off (the default): there is no log file, and the UI hides the Diagnostics section.
    pub enabled: bool,
    /// Set if the log file could not be created (logging then goes to the console only).
    pub error: Option<String>,
}

/// A message for the listener that is not player state (a song was skipped, a stream was cut off).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NoticeDto {
    pub message: String,
}

/// What audio a queue entry's stream carries (for example `Opus · 139 kbps`), sent when its stream has opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QualityDto {
    #[ts(type = "number")]
    pub id: u64,
    pub label: String,
}

/// The loudness of a queue entry's song from start to end in equal stretches (255 the loudest, 0 for 30 dB or more
/// below it), sent once its source has been measured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShapeDto {
    #[ts(type = "number")]
    pub id: u64,
    pub bins: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BackdropDto {
    /// Windows 11 Mica is active: the page background must be transparent.
    Mica,
    /// Solid fallback (Windows 10 or Mica unavailable).
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WindowInfoDto {
    pub backdrop: BackdropDto,
}

impl From<RepeatDto> for Repeat {
    fn from(r: RepeatDto) -> Self {
        match r {
            RepeatDto::Off => Repeat::Off,
            RepeatDto::All => Repeat::All,
            RepeatDto::One => Repeat::One,
        }
    }
}

impl From<Repeat> for RepeatDto {
    fn from(r: Repeat) -> Self {
        match r {
            Repeat::Off => RepeatDto::Off,
            Repeat::All => RepeatDto::All,
            Repeat::One => RepeatDto::One,
        }
    }
}

impl From<CommandDto> for Command {
    fn from(c: CommandDto) -> Self {
        match c {
            CommandDto::PlayEntry { id } => Command::PlayEntry(EntryId(id)),
            CommandDto::PlayTracks { tracks, start } => Command::PlayTracks {
                tracks: tracks.into_iter().map(Track::from).collect(),
                start,
            },
            CommandDto::Toggle => Command::Toggle,
            CommandDto::Pause => Command::Pause,
            CommandDto::Resume => Command::Resume,
            CommandDto::Next => Command::Next,
            CommandDto::Previous => Command::Previous,
            CommandDto::Seek { ms } => Command::Seek(ms),
            CommandDto::Retry => Command::Retry,
            CommandDto::SetRepeat { repeat } => Command::SetRepeat(repeat.into()),
            CommandDto::SetShuffle { on } => Command::SetShuffle(on),
            CommandDto::SetAutoplay { on } => Command::SetAutoplay(on),
            CommandDto::AddToQueue { track } => Command::AddToQueue(track.into()),
            CommandDto::PlayNext { track } => Command::PlayNext(track.into()),
            CommandDto::AddAllToQueue { tracks } => {
                Command::AddAllToQueue(tracks.into_iter().map(Into::into).collect())
            }
            CommandDto::PlayAllNext { tracks } => {
                Command::PlayAllNext(tracks.into_iter().map(Into::into).collect())
            }
            CommandDto::Remove { id } => Command::Remove(EntryId(id)),
            CommandDto::Move { id, to } => Command::Move {
                id: EntryId(id),
                to,
            },
            CommandDto::MoveUpcoming { id, to } => Command::MoveUpcoming {
                id: EntryId(id),
                to,
            },
            CommandDto::StopAfterCurrent { on } => Command::StopAfterCurrent(on),
            CommandDto::Clear => Command::Clear,
            CommandDto::Undo => Command::Undo,
        }
    }
}

fn failure_dto(f: &Failure) -> FailureDto {
    match f {
        Failure::Offline => FailureDto::Offline,
        Failure::RateLimited => FailureDto::RateLimited,
        Failure::Unavailable => FailureDto::Unavailable,
        Failure::Decode => FailureDto::Decode,
        Failure::FileMissing(m) => FailureDto::FileMissing { message: m.clone() },
        Failure::Expired(status) => FailureDto::Expired { status: *status },
        Failure::Tool(m) | Failure::Output(m) | Failure::Other(m) => {
            FailureDto::Other { message: m.clone() }
        }
    }
}

fn transport_dto(t: &Transport) -> TransportDto {
    match t {
        Transport::Idle => TransportDto::Idle,
        Transport::Loading { id } => TransportDto::Loading { id: id.0 },
        Transport::Playing { id } => TransportDto::Playing { id: id.0 },
        Transport::Paused { id, loaded } => TransportDto::Paused {
            id: id.0,
            loaded: *loaded,
        },
        Transport::Stalled { id } => TransportDto::Stalled { id: id.0 },
        Transport::Failed { id, failure } => TransportDto::Failed {
            id: id.0,
            failure: failure_dto(failure),
        },
    }
}

pub fn state_dto(p: &Player) -> PlayerStateDto {
    let s = p.snapshot();
    let q = p.queue();
    PlayerStateDto {
        seq: 0, // set by whoever publishes or reads it, under the player lock (see `state::publish`)
        transport: transport_dto(&s.transport),
        audible: s.audible.map(|i| i.0),
        loading: s.loading.map(|i| i.0),
        position_ms: s.position_ms,
        repeat: s.repeat.into(),
        shuffle: s.shuffle,
        autoplay: s.autoplay,
        can_undo: s.can_undo,
        queue: q
            .entries()
            .iter()
            .map(|e| EntryDto {
                id: e.id.0,
                track: (&e.track).into(),
                origin: match e.origin {
                    Origin::User => OriginDto::User,
                    Origin::Radio => OriginDto::Radio,
                },
            })
            .collect(),
        current: q.current_id().map(|i| i.0),
        upcoming: q.upcoming().into_iter().map(|i| i.0).collect(),
        revival: s.revival.map(|r| RevivalDto {
            attempt: r.attempt,
            after_ms: r.after_ms,
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LyricLineDto {
    #[ts(type = "number")]
    pub time_ms: u64,
    pub text: String,
    /// The line split into words with the moment each starts, when the lyrics carry word timing (left out otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub words: Option<Vec<LyricWordDto>>,
}

/// One word (or syllable) of a line, shown from `time_ms`; its text keeps the space that follows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LyricWordDto {
    #[ts(type = "number")]
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum LyricsDto {
    Synced {
        lines: Vec<LyricLineDto>,
    },
    Plain {
        text: String,
    },
    Instrumental,
    /// Looked up, nothing there.
    NotFound,
    /// Could not look it up (offline, service error): worth trying again.
    Error {
        message: String,
    },
}

impl From<pyxee_lyrics::Lyrics> for LyricsDto {
    fn from(l: pyxee_lyrics::Lyrics) -> Self {
        match l {
            pyxee_lyrics::Lyrics::Synced(lines) => Self::Synced {
                lines: lines
                    .into_iter()
                    .map(|l| LyricLineDto {
                        time_ms: l.time_ms,
                        text: l.text,
                        words: (!l.words.is_empty()).then(|| {
                            l.words
                                .into_iter()
                                .map(|w| LyricWordDto {
                                    time_ms: w.time_ms,
                                    text: w.text,
                                })
                                .collect()
                        }),
                    })
                    .collect(),
            },
            pyxee_lyrics::Lyrics::Plain(text) => Self::Plain { text },
            pyxee_lyrics::Lyrics::Instrumental => Self::Instrumental,
            pyxee_lyrics::Lyrics::None => Self::NotFound,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lyrics_cross_the_boundary_with_their_kind() {
        let dto: LyricsDto =
            pyxee_lyrics::Lyrics::Synced(vec![pyxee_lyrics::Line::plain(5, "la")]).into();
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            serde_json::json!({"kind":"synced","lines":[{"timeMs":5,"text":"la"}]})
        );
        let timed: LyricsDto = pyxee_lyrics::Lyrics::Synced(pyxee_lyrics::parse_lrc(
            "[00:01.00]<00:01.00>a <00:02.00>b",
        ))
        .into();
        assert_eq!(
            serde_json::to_value(&timed).unwrap(),
            serde_json::json!({"kind":"synced","lines":[{"timeMs":1000,"text":"a b","words":[{"timeMs":1000,"text":"a "},{"timeMs":2000,"text":"b"}]}]})
        );
        assert_eq!(
            serde_json::to_value(LyricsDto::from(pyxee_lyrics::Lyrics::None)).unwrap(),
            serde_json::json!({"kind":"notFound"})
        );
        assert_eq!(
            serde_json::to_value(LyricsDto::from(pyxee_lyrics::Lyrics::Instrumental)).unwrap(),
            serde_json::json!({"kind":"instrumental"})
        );
    }

    use super::*;

    #[test]
    fn a_song_on_this_pc_without_a_picture_is_given_the_address_of_its_cover() {
        let path = if cfg!(windows) {
            "C:\\Music\\a.flac"
        } else {
            "/music/a.flac"
        };
        let mut t = Track::new(&format!("file:{path}"), "A", "B");
        let dto = TrackDto::from(&t);
        let url = dto.thumbnail.expect("a cover address");
        assert!(pyxee_sources::local::is_cover_url(&url), "{url}");
        // A picture the song already has is kept, and a song from the web gets none.
        t.thumbnail = Some("https://i.ytimg.com/vi/x/hq.jpg".into());
        assert_eq!(
            TrackDto::from(&t).thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/x/hq.jpg")
        );
        let web = Track::new("yt:abcdefghijk", "A", "B");
        assert_eq!(TrackDto::from(&web).thumbnail, None);
    }

    #[test]
    fn commands_parse_from_the_json_the_ui_sends() {
        let c: CommandDto = serde_json::from_str(r#"{"type":"seek","ms":1500}"#).unwrap();
        assert_eq!(c, CommandDto::Seek { ms: 1500 });
        let c: CommandDto = serde_json::from_str(r#"{"type":"setRepeat","repeat":"one"}"#).unwrap();
        assert_eq!(Command::from(c), Command::SetRepeat(Repeat::One));
        let c: CommandDto = serde_json::from_str(
            r#"{"type":"playTracks","start":1,"tracks":[
              {"key":"a","title":"A","artist":"x","durationMs":1000,"thumbnail":null},
              {"key":"b","title":"B","artist":"y","durationMs":null,"thumbnail":null}]}"#,
        )
        .unwrap();
        match Command::from(c) {
            Command::PlayTracks { tracks, start } => {
                assert_eq!((tracks.len(), start), (2, 1));
                assert_eq!(tracks[0].duration_ms, Some(1000));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn state_serializes_with_the_shapes_the_ui_expects() {
        let mut p = Player::new(1);
        p.command(Command::PlayTracks {
            tracks: vec![Track::new("a", "A", "x"), Track::new("b", "B", "y")],
            start: 0,
        });
        let v = serde_json::to_value(state_dto(&p)).unwrap();
        assert_eq!(v["transport"]["state"], "loading");
        assert_eq!(v["positionMs"], 0);
        assert_eq!(v["repeat"], "off");
        assert_eq!(v["queue"].as_array().unwrap().len(), 2);
        assert_eq!(v["queue"][0]["origin"], "user");
        assert_eq!(v["audible"], serde_json::Value::Null);
        assert_eq!(v["current"], v["queue"][0]["id"]);
    }

    #[test]
    fn search_errors_carry_a_kind_the_ui_can_branch_on() {
        let e = SearchErrorDto::from(&SourceError::RateLimited);
        assert_eq!(serde_json::to_value(&e).unwrap()["kind"], "rateLimited");
        assert!(e.message.contains("limiting"));
        assert_eq!(
            SearchErrorDto::from(&SourceError::ToolMissing("yt-dlp".into())).kind,
            SearchErrorKind::ToolMissing
        );
        assert_eq!(
            SearchErrorDto::from(&SourceError::Failed("x".into())).kind,
            SearchErrorKind::Other
        );
    }

    #[test]
    fn source_tracks_convert_to_track_dtos_without_losing_fields() {
        let info = pyxee_sources::TrackInfo {
            key: "yt:abc".into(),
            title: "T".into(),
            artist: "A".into(),
            duration_ms: Some(2000),
            thumbnail: Some("u".into()),
            album: None,
        };
        let dto = TrackDto::from(&info);
        assert_eq!(
            (dto.key.as_str(), dto.duration_ms, dto.thumbnail.as_deref()),
            ("yt:abc", Some(2000), Some("u"))
        );
    }

    #[test]
    fn search_items_serialize_with_a_type_tag() {
        let t = SearchItem::Track(pyxee_sources::TrackInfo {
            key: "yt:abc".into(),
            title: "T".into(),
            artist: "A".into(),
            duration_ms: Some(1000),
            thumbnail: None,
            album: None,
        });
        let v = serde_json::to_value(SearchItemDto::from(&t)).unwrap();
        assert_eq!(v["type"], "track");
        assert_eq!(v["track"]["durationMs"], 1000);
        let a = SearchItem::Artist {
            key: "yt-channel:1".into(),
            name: "N".into(),
            thumbnail: None,
        };
        assert_eq!(
            serde_json::to_value(SearchItemDto::from(&a)).unwrap()["type"],
            "artist"
        );
    }

    #[test]
    fn explore_shelves_say_what_they_hold() {
        let songs = ExploreShelf::Songs {
            id: "explore-1".into(),
            title: "Trending".into(),
            tracks: vec![pyxee_sources::TrackInfo {
                key: "yt:abc".into(),
                title: "T".into(),
                artist: "A".into(),
                duration_ms: None,
                thumbnail: None,
                album: None,
            }],
        };
        let v = serde_json::to_value(ExploreShelfDto::from(&songs)).unwrap();
        assert_eq!(v["kind"], "songs");
        assert_eq!(v["tracks"][0]["key"], "yt:abc");
        let albums = ExploreShelf::Albums {
            id: "explore-2".into(),
            title: "New albums & singles".into(),
            albums: vec![AlbumInfo {
                id: "MPREb_x".into(),
                title: "Night Shift".into(),
                artist: "Lowtide".into(),
                thumbnail: None,
            }],
        };
        let v = serde_json::to_value(ExploreShelfDto::from(&albums)).unwrap();
        assert_eq!(v["kind"], "albums");
        assert_eq!(v["albums"][0]["title"], "Night Shift");
        let playlists = ExploreShelf::Playlists {
            id: "genre-0".into(),
            title: "Featured playlists".into(),
            playlists: vec![PlaylistInfo {
                id: "RDCLAK5uy_a".into(),
                title: "J-Pop Rising".into(),
                subtitle: "YouTube Music".into(),
                thumbnail: None,
            }],
        };
        let v = serde_json::to_value(ExploreShelfDto::from(&playlists)).unwrap();
        assert_eq!(v["kind"], "playlists");
        assert_eq!(v["playlists"][0]["id"], "RDCLAK5uy_a");
        assert_eq!(v["playlists"][0]["subtitle"], "YouTube Music");
        let genre = GenreDto::from(&GenreInfo {
            title: "K-Pop".into(),
            params: "ggMPkpop".into(),
        });
        assert_eq!(serde_json::to_value(genre).unwrap()["params"], "ggMPkpop");
    }

    #[test]
    fn filters_round_trip_through_the_dto() {
        for f in [
            SearchFilter::All,
            SearchFilter::Songs,
            SearchFilter::Videos,
            SearchFilter::Albums,
            SearchFilter::Artists,
            SearchFilter::Playlists,
        ] {
            assert_eq!(SearchFilter::from(SearchFilterDto::from(f)), f);
        }
    }

    #[test]
    fn an_album_result_and_the_charts_reach_the_ui_tagged() {
        let album = SearchItemDto::from(&SearchItem::Album {
            key: "yt-album:OLAK5uy_x".into(),
            title: "Kid A".into(),
            artist: "Radiohead".into(),
            subtitle: "Album • 2000".into(),
            thumbnail: None,
        });
        let v = serde_json::to_value(album).unwrap();
        assert_eq!(v["type"], "album");
        assert_eq!(v["key"], "yt-album:OLAK5uy_x");
        let charts = pyxee_sources::Charts {
            country: Some(pyxee_sources::ChartCountry {
                code: "US".into(),
                name: "United States".into(),
            }),
            countries: vec![],
            shelves: vec![ExploreShelf::Artists {
                id: "charts-2".into(),
                title: "Top artists".into(),
                artists: vec![],
            }],
        };
        let v = serde_json::to_value(ChartsDto::from(&charts)).unwrap();
        assert_eq!(v["country"]["code"], "US");
        assert_eq!(v["shelves"][0]["kind"], "artists");
    }

    #[test]
    fn failure_shapes_are_tagged() {
        let v = serde_json::to_value(TransportDto::Failed {
            id: 3,
            failure: FailureDto::Other {
                message: "boom".into(),
            },
        })
        .unwrap();
        assert_eq!(v["state"], "failed");
        assert_eq!(v["failure"]["kind"], "other");
        assert_eq!(v["failure"]["message"], "boom");
    }

    #[test]
    fn an_artist_page_reaches_the_ui_with_camel_case_names() {
        let page = ArtistInfo {
            id: "UC1".into(),
            name: "Lowtide".into(),
            banner: Some("https://lh3.googleusercontent.com/x=w1440-h600".into()),
            audience: Some("1M monthly audience".into()),
            about: None,
            top: vec![pyxee_sources::TrackInfo {
                key: "yt:abc".into(),
                title: "T".into(),
                artist: "Lowtide".into(),
                duration_ms: None,
                thumbnail: None,
                album: None,
            }],
            shelves: vec![],
            similar: vec![ArtistRef {
                id: "UC2".into(),
                name: "Other".into(),
                subtitle: String::new(),
                thumbnail: None,
                station: Some("RDEMx".into()),
            }],
            station: Some("RDEMy".into()),
        };
        let v = serde_json::to_value(ArtistDto::from(&page)).unwrap();
        assert_eq!(v["station"], "RDEMy");
        assert_eq!(v["similar"][0]["station"], "RDEMx");
        assert_eq!(v["name"], "Lowtide");
        assert_eq!(v["audience"], "1M monthly audience");
        assert_eq!(v["top"][0]["key"], "yt:abc");
        assert_eq!(v["similar"][0]["id"], "UC2");
        assert!(v["about"].is_null());
    }
}

/// One interval of the opt-in performance log (`PYXEE_PERF=1`): what the window did, counted by the window itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PerfReportDto {
    pub seconds: u32,
    pub state_events: u32,
    pub position_events: u32,
    pub other_events: u32,
    pub dom_mutations: u32,
    pub running_animations: u32,
    pub long_tasks: u32,
    pub long_frames: u32,
    pub hidden: bool,
    /// What the page holds (Chromium's own counters; 0 where the `WebView` has none). Heap sizes in KB, picture sizes in
    /// kilopixels (decoded, a picture takes about 4 bytes a pixel).
    pub heap_used_kb: u32,
    pub heap_total_kb: u32,
    pub dom_nodes: u32,
    pub images: u32,
    pub image_kpx: u32,
    pub canvases: u32,
    pub canvas_kpx: u32,
}

/// One video-only stream of a song's music video, for the picture behind Now Playing: muted, it carries no sound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VideoStreamDto {
    pub url: String,
    /// The whole MIME type with its codecs, for the window to ask whether it can play it.
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl From<&pyxee_sources::innertube::VideoStream> for VideoStreamDto {
    fn from(v: &pyxee_sources::innertube::VideoStream) -> Self {
        Self {
            url: v.url.clone(),
            mime: v.mime.clone(),
            width: v.width,
            height: v.height,
            fps: v.fps,
        }
    }
}

/// A song on the phone, as the Android app reads it from the media store: what Library's Albums and Artists show of the
/// device's own music (`setDeviceSongs`). The desktop reads its folders itself and never sends these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceSongDto {
    /// The song's `content://` address in the media store.
    pub uri: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub album_artist: String,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<u32>,
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
}

impl From<DeviceSongDto> for pyxee_sources::local::LocalTrack {
    fn from(s: DeviceSongDto) -> Self {
        Self {
            path: s.uri,
            title: s.title,
            artist: s.artist,
            album: s.album,
            album_artist: s.album_artist,
            track_no: s.track_no,
            disc_no: s.disc_no,
            year: s.year,
            duration_ms: s.duration_ms,
            ..Self::default()
        }
    }
}

/// How far a long job of the library is: `done` of `total` (songs matched for an import, the `import-progress` event;
/// songs checked by Refresh covers, the `cover-progress` event).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProgressDto {
    pub done: u32,
    pub total: u32,
}

/// What Library -> Refresh covers did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CoverRefreshDto {
    /// Saved songs asked about.
    pub checked: u32,
    /// Saved songs whose cover changed.
    pub updated: u32,
    /// Saved songs that learned their album (or a better one).
    pub albums: u32,
    /// Why it stopped before the last song, if it did.
    pub stopped: Option<String>,
}
