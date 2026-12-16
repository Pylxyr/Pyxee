//! What a front end asks of the engine, in one place: the desktop's Tauri commands and the Android app's FFI both call
//! these, so the two never drift apart. Every function is synchronous and may block (a network request, `SQLite`):
//! callers run them off their UI thread.

use crate::dto::{AlbumPageDto, AlbumsDto, ArtistsDto, ReviewDto, SavedReleaseDto, SmartListDto};
use crate::dto::{
    ArtistDto, ChartsDto, CommandDto, CoverRefreshDto, ExploreShelfDto, FilterInfoDto, GenreDto,
    HistoryItemDto, HomeDto, LibrarySnapshotDto, PlayerStateDto, PlaylistDto, PlaylistSnapshotDto,
    RemovedEntryDto, SearchErrorDto, SearchErrorKind, SearchFilterDto, SearchItemDto,
    SearchResponseDto, TrackDto, VideoStreamDto,
};
use crate::library_service::LibraryService;
use crate::state::{AppState, emit_library, now_ms, publish, with_library};
use pyxee_sources::local::LocalTrack;
use pyxee_sources::{SearchFilter, SourceError, gate};
use std::sync::Arc;

fn source_error(e: &SourceError) -> SearchErrorDto {
    SearchErrorDto::from(e)
}

fn other(message: &str) -> SearchErrorDto {
    SearchErrorDto {
        kind: SearchErrorKind::Other,
        message: message.to_string(),
    }
}

// ---------------------------------------------------------------- playback

/// A song's lyrics (see [`crate::lyrics`]). Blocks on the network.
pub fn lyrics(
    state: &AppState,
    key: &str,
    title: &str,
    artist: &str,
    duration_ms: Option<u64>,
) -> crate::dto::LyricsDto {
    crate::lyrics::lookup(state, key, title, artist, duration_ms)
}

/// Writes the session (queue, song, position) to disk now. For a platform that may end the process without a quit:
/// the phone calls it when the app leaves the screen and when its playback service stops.
pub fn save_session(state: &AppState) {
    state.save_session();
}

/// Hands a listener's command to the player.
pub fn dispatch(state: &AppState, command: CommandDto) {
    publish(state, |p| p.command(command.into()));
}

/// How loud the music reaching the speakers is right now: low (bass), mid and high bands, each an RMS of about 0-1.
/// Zero while nothing plays. Cheap enough to read every frame.
#[must_use]
pub fn levels() -> [f32; 3] {
    pyxee_audio::meter::LEVELS.read()
}

/// The player as the UI shows it.
#[must_use]
pub fn player_state(state: &AppState) -> PlayerStateDto {
    state.snapshot()
}

/// Output volume, 0-100. Takes effect within the next audio buffer, ramped so it never clicks.
pub fn set_volume(state: &AppState, percent: u8) {
    state.volume.set_percent(percent);
}

/// Turns volume levelling on or off. What is playing follows at once.
pub fn set_leveling(state: &AppState, on: bool) {
    state.source.set_leveling(on);
    state.leveling.set(on);
}

/// The loudness (LUFS) levelling brings songs to. What is playing follows at once.
pub fn set_level_target(state: &AppState, lufs: f64) {
    state.leveling.set_target(lufs);
}

/// How many seconds one song fades into the next, 0 (off) to 12. Only songs that follow each other by themselves fade;
/// a skip, a seek or a stop is always instant. Takes effect from the next song change.
pub fn set_crossfade(state: &AppState, seconds: u8) {
    state.crossfade.set_secs(seconds);
}

/// Whether automix chooses how each measured pair of songs goes into the next (a gapless join, a beat-matched mix or an
/// outro mix; see `pyxee_audio::automix`). A pair that is not measured yet uses the crossfade.
pub fn set_automix(state: &AppState, on: bool) {
    state.crossfade.set_automix(on);
}

/// The equalizer: on or off, a preamp, and one gain per band (`pyxee_audio::eq::BAND_HZ`), all in tenths of a dB.
/// Values past ±12 dB are clamped, a missing gain is 0 and an extra one is ignored. What is playing follows at once.
pub fn set_eq(state: &AppState, enabled: bool, preamp: i32, gains: &[i32]) {
    state.eq.set(enabled, preamp, gains);
}

/// Speed in thousandths of normal (500 to 2000) and pitch in cents (±1200), each kept within its limits. What is
/// playing follows at once.
pub fn set_tune(state: &AppState, tempo: u32, pitch: i32) {
    state.tune.set(tempo, pitch);
}

/// Lets Pyxee run a yt-dlp that is found (on) or never starts one (off, the default). Read before every run.
pub fn set_ytdlp(state: &AppState, on: bool) {
    state.ytdlp.set(on);
}

/// The songs kept for playing offline and the room they may take.
#[must_use]
pub fn audio_cache(state: &AppState) -> crate::dto::AudioCacheDto {
    let mut info: crate::dto::AudioCacheDto = state.audio_cache.usage().into();
    info.request_status = state.source.request_status();
    info
}

/// 0 turns the cache off and empties it.
pub fn audio_cache_set_limit(
    state: &AppState,
    limit_mb: u32,
) -> Result<crate::dto::AudioCacheDto, String> {
    state.audio_cache.set_limit_mb(limit_mb)?;
    // Songs that did not fit may fit now, or kept songs may have had to go.
    state.offline.limit_changed();
    Ok(audio_cache(state))
}

/// "Remove kept songs": the songs kept because they played, and the lyrics; the lists kept offline keep theirs.
#[must_use]
pub fn audio_cache_clear(state: &AppState) -> crate::dto::AudioCacheDto {
    state.audio_cache.clear_played();
    audio_cache(state)
}

/// The connection changed: whether it is metered (mobile data, a hotspot). The phone says so whenever it changes; the
/// desktop never does, so there it stays unmetered.
pub fn set_metered(state: &AppState, metered: bool) {
    state.fetch_ahead.set_metered(metered);
    // The lists kept offline may download now, or must wait.
    state.offline.poke();
}

/// Whether the next song is downloaded and songs are measured ahead of time on a metered connection too (off by
/// default). Unmetered connections are not affected.
pub fn set_fetch_ahead_on_metered(state: &AppState, on: bool) {
    state.fetch_ahead.set_on_metered(on);
    // The lists kept offline may download now, or must wait.
    state.offline.poke();
}

// ---------------------------------------------------------------- lists kept offline

/// The lists kept offline and how many of their songs are on this device.
#[must_use]
pub fn offline(state: &AppState) -> crate::dto::OfflineDto {
    state.offline.status()
}

/// Starts (`keep`) or stops keeping `list` (`liked` or `playlist:<id>`) offline.
pub fn offline_keep(
    state: &AppState,
    list: &str,
    keep: bool,
) -> Result<crate::dto::OfflineDto, String> {
    crate::offline::keep(state, list, keep)
}

// ---------------------------------------------------------------- the music source

/// Searches the music source.
pub fn search(
    state: &AppState,
    query: &str,
    filter: SearchFilterDto,
) -> Result<SearchResponseDto, SearchErrorDto> {
    state
        .source
        .search(query, filter.into())
        .map(|items| SearchResponseDto {
            items: items.iter().map(SearchItemDto::from).collect(),
        })
        .map_err(|e| source_error(&e))
}

/// Names the song behind a pasted `YouTube` link: the video's title, artist, length and cover, from the same lookup
/// that playing it makes. Only a plain video id is accepted, and the key that is looked up is rebuilt from that id, so
/// nothing the UI sends is ever handed on as an address or a command line of its own.
pub fn link_track(state: &AppState, key: &str) -> Result<TrackDto, SearchErrorDto> {
    let Some(pyxee_sources::key::TrackKey::Youtube(id)) = pyxee_sources::key::parse(key) else {
        return Err(other("That is not a link to a YouTube video."));
    };
    let key = pyxee_sources::key::youtube(id);
    let meta = state
        .source
        .resolve_stream(&key)
        .map_err(|e| source_error(&e))?
        .meta;
    let text = |t: Option<String>| t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let Some(title) = text(meta.title) else {
        return Err(other("YouTube did not say what that video is."));
    };
    Ok(TrackDto {
        key,
        title,
        artist: text(meta.artist).unwrap_or_else(|| pyxee_core::UNKNOWN_ARTIST.to_string()),
        duration_ms: meta
            .duration_secs
            .filter(|s| s.is_finite() && *s > 0.0)
            .map(|s| (s * 1000.0) as u64),
        thumbnail: meta.thumbnail,
        album: None,
    })
}

/// Live suggestions. Failures are quiet: no suggestions is better than an error while typing.
#[must_use]
pub fn suggest(state: &AppState, prefix: &str) -> Vec<String> {
    state.source.suggest(prefix).unwrap_or_default()
}

/// Songs similar to `key` (a `YouTube` mix), at most `count` (1-30), never the seed itself. Background priority.
pub fn related(state: &AppState, key: &str, count: u32) -> Result<Vec<TrackDto>, SearchErrorDto> {
    let count = count.clamp(1, 30) as usize;
    gate::background(|| state.source.related(key, count))
        .map(|tracks| tracks.iter().map(TrackDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The video-only streams of a song's music video, at most `max_height` pixels tall, tallest first. Background priority.
pub fn video_streams(
    state: &AppState,
    key: &str,
    max_height: u32,
) -> Result<Vec<VideoStreamDto>, SearchErrorDto> {
    let max_height = max_height.clamp(144, 2160);
    gate::background(|| state.source.video_streams(key, max_height))
        .map(|videos| videos.iter().map(VideoStreamDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The shelves of `YouTube` Music's Explore page. Background priority.
pub fn explore(state: &AppState) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    gate::background(|| state.source.explore())
        .map(|shelves| shelves.iter().map(ExploreShelfDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// `YouTube` Music's genres and moods. Background priority.
pub fn genres(state: &AppState) -> Result<Vec<GenreDto>, SearchErrorDto> {
    gate::background(|| state.source.genres())
        .map(|genres| genres.iter().map(GenreDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The shelves of one genre (`params` from [`genres`]). The listener asked, so not at background priority.
pub fn genre(state: &AppState, params: &str) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    state
        .source
        .genre(params)
        .map(|shelves| shelves.iter().map(ExploreShelfDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The songs of a `YouTube` Music playlist, to play.
pub fn playlist_tracks(state: &AppState, id: &str) -> Result<Vec<TrackDto>, SearchErrorDto> {
    state
        .source
        .playlist_tracks(id)
        .map(|tracks| tracks.iter().map(TrackDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The page of a `YouTube` Music artist.
pub fn artist(state: &AppState, id: &str) -> Result<ArtistDto, SearchErrorDto> {
    state
        .source
        .artist(id)
        .map(|page| ArtistDto::from(&page))
        .map_err(|e| source_error(&e))
}

/// `YouTube` Music's charts for `country` (an ISO code, `ZZ` for the world; none: the network's country).
pub fn charts(state: &AppState, country: Option<&str>) -> Result<ChartsDto, SearchErrorDto> {
    state
        .source
        .charts(country)
        .map(|charts| ChartsDto::from(&charts))
        .map_err(|e| source_error(&e))
}

/// The songs of a station (an artist's `RDEM...`, or the radio of a playlist or release), at most `count` (1-50).
pub fn station(state: &AppState, id: &str, count: u32) -> Result<Vec<TrackDto>, SearchErrorDto> {
    let count = count.clamp(1, 50) as usize;
    state
        .source
        .station(id, count)
        .map(|tracks| tracks.iter().map(TrackDto::from).collect())
        .map_err(|e| source_error(&e))
}

/// The channel id of the artist called `name`, or nothing when no artist of that name is found.
pub fn artist_find(state: &AppState, name: &str) -> Result<Option<String>, SearchErrorDto> {
    state.source.find_artist(name).map_err(|e| source_error(&e))
}

/// The playlist that plays a song's album whole (`OLAK5uy_...`), for the song menu's Go to album: read from the album's
/// page when the song names it (`release_id`, `MPREb_...`), else found with an albums search for `title` by `artist`.
/// `None` when neither finds it.
pub fn album_playlist(
    state: &AppState,
    title: &str,
    artist: &str,
    release_id: Option<&str>,
) -> Result<Option<String>, SearchErrorDto> {
    if let Some(id) = release_id {
        match state.source.release_playlist(id) {
            Ok(Some(list)) => return Ok(Some(list)),
            Ok(None) => log::info!("album: its page names no playlist, searching for it"),
            // No network, or YouTube asked to slow down: a search would fare no better.
            Err(e @ (SourceError::Offline | SourceError::RateLimited)) => {
                return Err(source_error(&e));
            }
            Err(e) => log::info!("album: its page could not be read ({e}), searching for it"),
        }
    }
    let query = format!("{} {}", title.trim(), artist.trim());
    let found = state
        .source
        .search(query.trim(), SearchFilter::Albums)
        .map_err(|e| source_error(&e))?;
    Ok(
        crate::albums::pick_release(&found, title, artist).and_then(|item| {
            let key = item.key();
            key.split_once(':')
                .map(|(_, id)| id.to_string())
                .filter(|id| !id.is_empty())
        }),
    )
}

/// Every search filter and whether this source supports it.
#[must_use]
pub fn search_filters(state: &AppState) -> Vec<FilterInfoDto> {
    use SearchFilter as F;
    let supported = state.source.supported_filters();
    [
        F::All,
        F::Songs,
        F::Videos,
        F::Albums,
        F::Artists,
        F::Playlists,
    ]
    .into_iter()
    .map(|f| FilterInfoDto {
        filter: f.into(),
        supported: supported.contains(&f),
    })
    .collect()
}

// ---------------------------------------------------------------- the library

fn read_library<T>(
    state: &AppState,
    f: impl FnOnce(&LibraryService) -> Result<T, String>,
) -> Result<T, String> {
    let lib = state
        .library
        .lock()
        .map_err(|_| "The library is unavailable.".to_string())?;
    f(&lib)
}

pub fn library(state: &AppState) -> Result<LibrarySnapshotDto, String> {
    read_library(state, LibraryService::snapshot)
}

pub fn set_liked(state: &AppState, track: &TrackDto, liked: bool) -> Result<(), String> {
    with_library(state, |l| l.set_liked(track, liked, now_ms()))
}

pub fn liked(state: &AppState) -> Result<Vec<TrackDto>, String> {
    read_library(state, LibraryService::liked)
}

pub fn playlist_create(state: &AppState, name: &str, tracks: &[TrackDto]) -> Result<i64, String> {
    with_library(state, |l| l.create_playlist(name, tracks, now_ms()))
}

pub fn playlist_rename(state: &AppState, id: i64, name: &str) -> Result<(), String> {
    with_library(state, |l| l.rename_playlist(id, name, now_ms()))
}

pub fn playlist_delete(state: &AppState, id: i64) -> Result<PlaylistSnapshotDto, String> {
    with_library(state, |l| l.delete_playlist(id))
}

pub fn playlist_restore(state: &AppState, snapshot: &PlaylistSnapshotDto) -> Result<(), String> {
    with_library(state, |l| l.restore_playlist(snapshot))
}

pub fn playlist_add(
    state: &AppState,
    id: i64,
    tracks: &[TrackDto],
) -> Result<crate::dto::AddResultDto, String> {
    with_library(state, |l| l.add_to_playlist(id, tracks, now_ms()))
}

pub fn playlist(state: &AppState, id: i64) -> Result<PlaylistDto, String> {
    read_library(state, |l| l.playlist(id))
}

pub fn playlist_remove_entry(state: &AppState, entry_id: i64) -> Result<RemovedEntryDto, String> {
    with_library(state, |l| l.remove_entry(entry_id, now_ms()))
}

pub fn playlist_restore_entry(state: &AppState, removed: &RemovedEntryDto) -> Result<i64, String> {
    with_library(state, |l| l.restore_entry(removed, now_ms()))
}

pub fn playlist_move_entry(state: &AppState, entry_id: i64, to: usize) -> Result<(), String> {
    with_library(state, |l| l.move_entry(entry_id, to, now_ms()))
}

/// Removes the selected entries of a playlist together, in this order; [`playlist_restore_entries`] undoes it.
pub fn playlist_remove_entries(
    state: &AppState,
    entry_ids: &[i64],
) -> Result<Vec<RemovedEntryDto>, String> {
    with_library(state, |l| l.remove_entries(entry_ids, now_ms()))
}

pub fn playlist_restore_entries(
    state: &AppState,
    removed: &[RemovedEntryDto],
) -> Result<Vec<i64>, String> {
    with_library(state, |l| l.restore_entries(removed, now_ms()))
}

/// Puts a playlist in the order the page sorted it to (or back, for Undo); returns the order it had.
pub fn playlist_set_order(
    state: &AppState,
    id: i64,
    entry_ids: &[i64],
) -> Result<Vec<i64>, String> {
    with_library(state, |l| l.set_playlist_order(id, entry_ids, now_ms()))
}

/// Library's Albums: the albums of the saved songs and of the songs on this device (see `albums`).
pub fn albums(state: &AppState, device: &[LocalTrack]) -> Result<AlbumsDto, String> {
    let saved = read_library(state, LibraryService::saved_songs)?;
    Ok(crate::albums::albums(&saved, device))
}

/// One album of Library's Albums with its songs; `None` when it is gone (its songs unliked, its folder removed).
pub fn album(
    state: &AppState,
    key: &str,
    device: &[LocalTrack],
) -> Result<Option<AlbumPageDto>, String> {
    let saved = read_library(state, LibraryService::saved_songs)?;
    Ok(crate::albums::album(key, &saved, device))
}

/// Library's Artists: the artists of the saved songs and of the songs on this device (see `artists`).
pub fn artists(state: &AppState, device: &[LocalTrack]) -> Result<ArtistsDto, String> {
    let saved = read_library(state, LibraryService::saved_songs)?;
    Ok(crate::artists::artists(&saved, device))
}

/// Saves an album or playlist of `YouTube` Music to the library, now; true when it was not saved already.
pub fn release_save(
    state: &AppState,
    id: String,
    title: String,
    artist: String,
    subtitle: String,
    thumbnail: Option<String>,
) -> Result<bool, String> {
    let r = SavedReleaseDto {
        id,
        title,
        artist,
        subtitle,
        thumbnail,
        saved_at: now_ms(),
    };
    with_library(state, |l| l.save_release(&r))
}

/// Takes a saved release out of the library; hands it back for Undo ([`release_restore`]).
pub fn release_forget(state: &AppState, id: &str) -> Result<Option<SavedReleaseDto>, String> {
    with_library(state, |l| l.forget_release(id))
}

/// Undo of [`release_forget`]: the release as it was, saved when it was.
pub fn release_restore(state: &AppState, release: &SavedReleaseDto) -> Result<bool, String> {
    with_library(state, |l| l.save_release(release))
}

/// "Your year in music": the history between the first and last of `bounds`, with plays and time per stretch.
pub fn review(state: &AppState, bounds: &[i64]) -> Result<ReviewDto, String> {
    read_library(state, |l| l.review(bounds))
}

/// Library's lists made from the listener's own listening (most played, recently added, ...).
pub fn smart_lists(state: &AppState) -> Result<Vec<SmartListDto>, String> {
    read_library(state, |l| l.smart_lists(now_ms()))
}

pub fn history(state: &AppState, limit: usize) -> Result<Vec<HistoryItemDto>, String> {
    read_library(state, |l| l.history(limit))
}

/// How long a cleared history can be brought back.
pub const HISTORY_UNDO_SECS: u64 = 60;

/// Clears the history, keeping it for [`HISTORY_UNDO_SECS`] so Undo ([`history_undo_clear`]) can bring it back, and
/// returns the token Undo needs. Nothing crosses to the UI, however long the history; afterwards the kept copy is
/// dropped and the database's log emptied, so the plays are gone from disk too. Desktop and Android both clear this way.
pub fn history_clear(state: &Arc<AppState>) -> Result<u64, String> {
    let token = with_library(state, LibraryService::park_history)?;
    let weak = Arc::downgrade(state);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(HISTORY_UNDO_SECS));
        if let Some(state) = weak.upgrade()
            && let Ok(mut lib) = state.library.lock()
            && let Err(e) = lib.discard_parked(token)
        {
            log::warn!("could not discard history Undo: {e}");
        }
    });
    Ok(token)
}

/// Brings back the history cleared by [`history_clear`] with `token`, within [`HISTORY_UNDO_SECS`].
pub fn history_undo_clear(state: &AppState, token: u64) -> Result<(), String> {
    with_library(state, |lib| lib.undo_history_clear(token))
}

pub fn history_remove(state: &AppState, key: &str) -> Result<Vec<HistoryItemDto>, String> {
    with_library(state, |l| l.remove_from_history(key))
}

/// Takes a song out of Home's quick picks for good (its plays and like stay); true when it was not out already.
pub fn picks_hide(state: &AppState, key: &str) -> Result<bool, String> {
    with_library(state, |l| l.hide_from_picks(key, now_ms()))
}

/// Puts a song taken out of the quick picks back (Undo).
pub fn picks_unhide(state: &AppState, key: &str) -> Result<(), String> {
    with_library(state, |l| l.unhide_from_picks(key))
}

pub fn history_restore(state: &AppState, items: &[HistoryItemDto]) -> Result<(), String> {
    with_library(state, |l| l.restore_history(items))
}

pub fn home(state: &AppState) -> Result<HomeDto, String> {
    read_library(state, |l| l.home(now_ms()))
}

/// Gives every saved `YouTube` song the cover of its song version, the artist's own release (see `crate::covers`), and
/// the same cover to the songs in the queue. One song at a time; it stops early if `YouTube` Music asks Pyxee to slow
/// down or the network is gone.
pub fn refresh_covers(state: &AppState) -> Result<CoverRefreshDto, String> {
    let songs = state
        .library
        .lock()
        .map_err(|_| "The library is unavailable.".to_string())?
        .youtube_songs()?;
    let done = crate::covers::refresh(
        &*state.source,
        &songs,
        crate::covers::PAUSE,
        |key, cover| {
            state
                .library
                .lock()
                .ok()
                .and_then(|mut l| l.set_cover(key, cover).ok())
                .unwrap_or(false)
        },
        |key, album| {
            state
                .library
                .lock()
                .ok()
                .and_then(|mut l| l.set_album(key, album).ok())
                .unwrap_or(false)
        },
        |done, total| {
            state.emit(crate::UiEvent::CoverProgress(crate::dto::ProgressDto {
                done,
                total,
            }));
        },
    );
    log::info!(
        "covers refreshed: {} covers and {} albums of {} saved songs changed{}",
        done.updated.len(),
        done.albums.len(),
        done.checked,
        done.stopped
            .as_deref()
            .map_or_default(|s| format!(", stopped: {s}"))
    );
    if !done.updated.is_empty() || !done.albums.is_empty() {
        emit_library(state);
    }
    if !done.updated.is_empty() {
        let covers: std::collections::HashMap<&str, &str> = done
            .updated
            .iter()
            .map(|(k, c)| (k.as_str(), c.as_str()))
            .collect();
        publish(state, |p| {
            let changed: Vec<(pyxee_core::EntryId, pyxee_core::Track)> = p
                .queue()
                .entries()
                .iter()
                .filter_map(|e| {
                    let cover = covers.get(e.track.key.as_str())?;
                    let mut t = e.track.clone();
                    t.thumbnail = Some((*cover).to_string());
                    Some((e.id, t))
                })
                .collect();
            changed
                .into_iter()
                .flat_map(|(id, t)| {
                    p.engine(pyxee_core::EngineEvent::TrackDetails {
                        id,
                        details: pyxee_core::TrackDetails {
                            version: Some(t),
                            ..pyxee_core::TrackDetails::default()
                        },
                    })
                })
                .collect()
        });
    }
    Ok(CoverRefreshDto {
        checked: u32::try_from(done.checked).unwrap_or(u32::MAX),
        updated: u32::try_from(done.updated.len()).unwrap_or(u32::MAX),
        albums: u32::try_from(done.albums.len()).unwrap_or(u32::MAX),
        stopped: done.stopped,
    })
}
