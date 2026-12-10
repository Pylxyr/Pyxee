// Tauri hands a command its arguments by value (`State`, `AppHandle`, the deserialised payload): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

use crate::dto::{
    AddResultDto, ArtistDto, ChartsDto, CommandDto, ExploreShelfDto, FilterInfoDto, GenreDto,
    HistoryItemDto, HomeDto, LibrarySnapshotDto, LogInfoDto, PerfReportDto, PlayerStateDto,
    PlaylistDto, PlaylistSnapshotDto, RemovedEntryDto, ReviewDto, SavedReleaseDto, SearchErrorDto,
    SearchFilterDto, SearchItemDto, SearchResponseDto, SmartListDto, TrackDto, VideoStreamDto,
    WindowInfoDto, state_dto,
};
use crate::sim::catalog;
use crate::state::{AppState, now_ms, publish, with_library};
use pyxee_sources::{MusicSource, SourceError};
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn dispatch(app: AppHandle, command: CommandDto) {
    publish(&app, |p| p.command(command.into()));
}

#[tauri::command]
pub fn get_state(state: State<AppState>) -> PlayerStateDto {
    let p = state.player();
    let mut dto = state_dto(&p);
    dto.seq = state.seq.load(std::sync::atomic::Ordering::SeqCst);
    dto
}

#[tauri::command]
pub fn window_info(state: State<AppState>) -> WindowInfoDto {
    WindowInfoDto {
        backdrop: state.backdrop.clone(),
    }
}

/// Developer tools (the simulated engine, the performance log, the seek-bar fill modes) exist in debug builds and in
/// builds made with the `dev-tools` feature. A release build ignores their variables and settings.
pub const DEV_TOOLS: bool = cfg!(any(debug_assertions, feature = "dev-tools"));

/// Demo tracks, only when running against the simulated engine (`PYXEE_SIM=1`, developer builds only); empty otherwise,
/// since demo keys cannot be resolved by the real sources.
#[tauri::command]
pub fn dev_catalog() -> Vec<TrackDto> {
    if DEV_TOOLS && std::env::var_os("PYXEE_SIM").is_some() {
        catalog().iter().map(TrackDto::from).collect()
    } else {
        Vec::new()
    }
}

/// Runs a call of the music source on a worker thread (it waits on the network), answering what the source answered.
/// Only a worker that could not finish is an error here.
async fn source_call<T: Send + 'static>(
    state: &State<'_, AppState>,
    call: impl FnOnce(&dyn MusicSource) -> Result<T, SourceError> + Send + 'static,
) -> Result<Result<T, SourceError>, SearchErrorDto> {
    let source = std::sync::Arc::clone(&state.source);
    tauri::async_runtime::spawn_blocking(move || call(&*source))
        .await
        .map_err(|e| SearchErrorDto {
            kind: crate::dto::SearchErrorKind::Other,
            message: e.to_string(),
        })
}

/// `source_call`, with the source's error as the typed error the window branches on (offline, rate limited...).
async fn on_source<T: Send + 'static>(
    state: &State<'_, AppState>,
    call: impl FnOnce(&dyn MusicSource) -> Result<T, SourceError> + Send + 'static,
) -> Result<T, SearchErrorDto> {
    source_call(state, call)
        .await?
        .map_err(|e| SearchErrorDto::from(&e))
}

/// Searches the music source. Runs on a worker thread because yt-dlp can take seconds.
#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    query: String,
    filter: SearchFilterDto,
) -> Result<SearchResponseDto, SearchErrorDto> {
    let items = on_source(&state, move |source| source.search(&query, filter.into())).await?;
    Ok(SearchResponseDto {
        items: items.iter().map(SearchItemDto::from).collect(),
    })
}

/// Names the song behind a pasted `YouTube` link: the video's title, artist, length and cover, from the same lookup
/// that playing it makes. Only a plain video id is accepted, and the key that is looked up is rebuilt from that id, so
/// nothing the window sends is ever handed on as an address or a command line of its own.
#[tauri::command]
pub async fn link_track(
    state: State<'_, AppState>,
    key: String,
) -> Result<TrackDto, SearchErrorDto> {
    let other = |message: &str| SearchErrorDto {
        kind: crate::dto::SearchErrorKind::Other,
        message: message.to_string(),
    };
    let Some(pyxee_sources::key::TrackKey::Youtube(id)) = pyxee_sources::key::parse(&key) else {
        return Err(other("That is not a link to a YouTube video."));
    };
    let key = pyxee_sources::key::youtube(id);
    let wanted = key.clone();
    let info = on_source(&state, move |source| source.resolve_stream(&wanted)).await?;
    let meta = info.meta;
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
#[tauri::command]
pub async fn suggest(state: State<'_, AppState>, prefix: String) -> Result<Vec<String>, ()> {
    let source = std::sync::Arc::clone(&state.source);
    Ok(
        tauri::async_runtime::spawn_blocking(move || source.suggest(&prefix).unwrap_or_default())
            .await
            .unwrap_or_default(),
    )
}

/// Songs similar to `key` (a `YouTube` mix), for Explore and the Related tab. At most `count`, never the seed itself.
/// Like `search` it runs on a worker thread and rejects with a typed error the UI can branch on.
#[tauri::command]
pub async fn related_get(
    state: State<'_, AppState>,
    key: String,
    count: u32,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    let count = count.clamp(1, 30) as usize;
    on_source(&state, move |source| {
        pyxee_sources::gate::background(|| source.related(&key, count))
    })
    .await
    .map(|tracks| tracks.iter().map(TrackDto::from).collect())
}

/// The video-only streams of a song's music video, at most `max_height` pixels tall, tallest first. Asked only when the
/// listener turned the video backdrop on: one request to `YouTube`'s player, on a worker thread at background priority.
#[tauri::command]
pub async fn video_streams_get(
    state: State<'_, AppState>,
    key: String,
    max_height: u32,
) -> Result<Vec<VideoStreamDto>, SearchErrorDto> {
    let max_height = max_height.clamp(144, 2160);
    on_source(&state, move |source| {
        pyxee_sources::gate::background(|| source.video_streams(&key, max_height))
    })
    .await
    .map(|videos| videos.iter().map(VideoStreamDto::from).collect())
}

/// The shelves of `YouTube` Music's Explore page (trending songs, new releases...). Like `related_get` it runs on a worker
/// thread at background priority and rejects with a typed error the UI can branch on.
#[tauri::command]
pub async fn explore_get(
    state: State<'_, AppState>,
) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    on_source(&state, move |source| {
        pyxee_sources::gate::background(|| source.explore())
    })
    .await
    .map(|shelves| shelves.iter().map(ExploreShelfDto::from).collect())
}

/// `YouTube` Music's genres and moods (K-Pop, Anime, Chill...), for the chips on Explore. Same worker-thread shape as
/// `explore_get`.
#[tauri::command]
pub async fn genres_get(state: State<'_, AppState>) -> Result<Vec<GenreDto>, SearchErrorDto> {
    on_source(&state, move |source| {
        pyxee_sources::gate::background(|| source.genres())
    })
    .await
    .map(|genres| genres.iter().map(GenreDto::from).collect())
}

/// The shelves of one genre (`params` from `genres_get`): `YouTube` Music's playlists and songs for it. The listener
/// clicked a genre, so unlike the automatic loads it is not run at background priority.
#[tauri::command]
pub async fn genre_get(
    state: State<'_, AppState>,
    params: String,
) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    on_source(&state, move |source| source.genre(&params))
        .await
        .map(|shelves| shelves.iter().map(ExploreShelfDto::from).collect())
}

/// The songs of a `YouTube` Music playlist, to play. The listener asked for it, so it is not run at background priority.
#[tauri::command]
pub async fn playlist_tracks_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    on_source(&state, move |source| source.playlist_tracks(&id))
        .await
        .map(|tracks| tracks.iter().map(TrackDto::from).collect())
}

/// The page of a `YouTube` Music artist (`id` from `artist_find` or an artist tile on another artist's page).
#[tauri::command]
pub async fn artist_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<ArtistDto, SearchErrorDto> {
    on_source(&state, move |source| source.artist(&id))
        .await
        .map(|page| ArtistDto::from(&page))
}

/// `YouTube` Music's charts for `country` (an ISO code, `ZZ` for the world; none: the country it picks for the network).
/// The listener opened them, so not at background priority.
#[tauri::command]
pub async fn charts_get(
    state: State<'_, AppState>,
    country: Option<String>,
) -> Result<ChartsDto, SearchErrorDto> {
    on_source(&state, move |source| source.charts(country.as_deref()))
        .await
        .map(|charts| ChartsDto::from(&charts))
}

/// The songs of a station, to play: an artist's (`RDEM...`), or the radio of a playlist or release (its playlist id).
#[tauri::command]
pub async fn station_get(
    state: State<'_, AppState>,
    id: String,
    count: u32,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    let count = count.clamp(1, 50) as usize;
    on_source(&state, move |source| source.station(&id, count))
        .await
        .map(|tracks| tracks.iter().map(TrackDto::from).collect())
}

/// The channel id of the artist called `name` (a song's artist is only text), or nothing when `YouTube` Music's song
/// results have no artist of that name.
#[tauri::command]
pub async fn artist_find(
    state: State<'_, AppState>,
    name: String,
) -> Result<Option<String>, SearchErrorDto> {
    on_source(&state, move |source| source.find_artist(&name)).await
}

#[tauri::command]
pub fn search_filters(state: State<AppState>) -> Vec<FilterInfoDto> {
    use pyxee_sources::SearchFilter as F;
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

// ------------------------------------------------------------------ library
//
// These are `#[tauri::command(async)]`: Tauri then runs them on its worker pool instead of the thread that handles the
// window's messages. They lock the library (SQLite on disk, which can take a while behind an antivirus scan or a busy
// writer) and a sync command would hold the window's own thread for that long. (Not checked on Windows.)

fn read_library<T>(
    state: &State<AppState>,
    f: impl FnOnce(&crate::library_service::LibraryService) -> Result<T, String>,
) -> Result<T, String> {
    let lib = state
        .library
        .lock()
        .map_err(|_| "The library is unavailable.".to_string())?;
    f(&lib)
}

#[tauri::command(async)]
pub fn get_library(state: State<AppState>) -> Result<LibrarySnapshotDto, String> {
    read_library(&state, super::library_service::LibraryService::snapshot)
}

#[tauri::command(async)]
pub fn library_set_liked(app: AppHandle, track: TrackDto, liked: bool) -> Result<(), String> {
    with_library(&app, |l| l.set_liked(&track, liked, now_ms()))
}

/// Library's Albums: the albums of the saved songs and of the songs on this device (see `albums.rs`).
#[tauri::command(async)]
pub fn library_albums(app: AppHandle) -> Result<crate::dto::AlbumsDto, String> {
    let saved = read_library(
        &app.state::<AppState>(),
        super::library_service::LibraryService::saved_songs,
    )?;
    let device = app
        .state::<crate::local_library::LocalLibrary>()
        .all_tracks();
    Ok(crate::albums::albums(&saved, &device))
}

/// Library's Artists: the artists of the saved songs and of the songs on this device (see `artists.rs`).
#[tauri::command(async)]
pub fn library_artists(app: AppHandle) -> Result<crate::dto::ArtistsDto, String> {
    let saved = read_library(
        &app.state::<AppState>(),
        super::library_service::LibraryService::saved_songs,
    )?;
    let device = app
        .state::<crate::local_library::LocalLibrary>()
        .all_tracks();
    Ok(crate::artists::artists(&saved, &device))
}

/// One album of Library's Albums with its songs; `None` when it is gone (its songs unliked, its folder removed).
#[tauri::command(async)]
pub fn library_album(
    app: AppHandle,
    key: String,
) -> Result<Option<crate::dto::AlbumPageDto>, String> {
    let saved = read_library(
        &app.state::<AppState>(),
        super::library_service::LibraryService::saved_songs,
    )?;
    let device = app
        .state::<crate::local_library::LocalLibrary>()
        .all_tracks();
    Ok(crate::albums::album(&key, &saved, &device))
}

/// The playlist that plays a song's album whole (`OLAK5uy_...`), for the song menu's Go to album: read from the album's
/// page when the song names it (`release_id`, `MPREb_...`), else found with an albums search for `title` by `artist`.
/// `None` when neither finds it.
#[tauri::command]
pub async fn album_playlist(
    state: State<'_, AppState>,
    title: String,
    artist: String,
    release_id: Option<String>,
) -> Result<Option<String>, SearchErrorDto> {
    if let Some(id) = release_id {
        match source_call(&state, move |source| source.release_playlist(&id)).await? {
            Ok(Some(list)) => return Ok(Some(list)),
            Ok(None) => log::info!("album: its page names no playlist, searching for it"),
            // No network, or YouTube asked to slow down: a search would fare no better.
            Err(
                e @ (pyxee_sources::SourceError::Offline | pyxee_sources::SourceError::RateLimited),
            ) => {
                return Err(SearchErrorDto::from(&e));
            }
            Err(e) => log::info!("album: its page could not be read ({e}), searching for it"),
        }
    }
    let query = format!("{} {}", title.trim(), artist.trim());
    let found = on_source(&state, move |source| {
        source.search(query.trim(), pyxee_sources::SearchFilter::Albums)
    })
    .await?;
    Ok(
        crate::albums::pick_release(&found, &title, &artist).and_then(|item| {
            let key = item.key();
            key.split_once(':')
                .map(|(_, id)| id.to_string())
                .filter(|id| !id.is_empty())
        }),
    )
}

#[tauri::command(async)]
pub fn liked_get(state: State<AppState>) -> Result<Vec<TrackDto>, String> {
    read_library(&state, super::library_service::LibraryService::liked)
}

#[tauri::command(async)]
pub fn playlist_create(app: AppHandle, name: String, tracks: Vec<TrackDto>) -> Result<i64, String> {
    with_library(&app, |l| l.create_playlist(&name, &tracks, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_rename(app: AppHandle, id: i64, name: String) -> Result<(), String> {
    with_library(&app, |l| l.rename_playlist(id, &name, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_delete(app: AppHandle, id: i64) -> Result<PlaylistSnapshotDto, String> {
    with_library(&app, |l| l.delete_playlist(id))
}

#[tauri::command(async)]
pub fn playlist_restore(app: AppHandle, snapshot: PlaylistSnapshotDto) -> Result<(), String> {
    with_library(&app, |l| l.restore_playlist(&snapshot))
}

#[tauri::command(async)]
pub fn playlist_add(
    app: AppHandle,
    id: i64,
    tracks: Vec<TrackDto>,
) -> Result<AddResultDto, String> {
    with_library(&app, |l| l.add_to_playlist(id, &tracks, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_get(state: State<AppState>, id: i64) -> Result<PlaylistDto, String> {
    read_library(&state, |l| l.playlist(id))
}

#[tauri::command(async)]
pub fn playlist_remove_entry(app: AppHandle, entry_id: i64) -> Result<RemovedEntryDto, String> {
    with_library(&app, |l| l.remove_entry(entry_id, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_restore_entry(app: AppHandle, removed: RemovedEntryDto) -> Result<i64, String> {
    with_library(&app, |l| l.restore_entry(&removed, now_ms()))
}

/// Removes the selected entries of a playlist together, in this order; `playlist_restore_entries` undoes it.
#[tauri::command(async)]
pub fn playlist_remove_entries(
    app: AppHandle,
    entry_ids: Vec<i64>,
) -> Result<Vec<RemovedEntryDto>, String> {
    with_library(&app, |l| l.remove_entries(&entry_ids, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_restore_entries(
    app: AppHandle,
    removed: Vec<RemovedEntryDto>,
) -> Result<Vec<i64>, String> {
    with_library(&app, |l| l.restore_entries(&removed, now_ms()))
}

#[tauri::command(async)]
pub fn playlist_move_entry(app: AppHandle, entry_id: i64, to: usize) -> Result<(), String> {
    with_library(&app, |l| l.move_entry(entry_id, to, now_ms()))
}

/// Puts a playlist in the order the page sorted it to (or back, for Undo); returns the order it had.
#[tauri::command(async)]
pub fn playlist_set_order(
    app: AppHandle,
    id: i64,
    entry_ids: Vec<i64>,
) -> Result<Vec<i64>, String> {
    with_library(&app, |l| l.set_playlist_order(id, &entry_ids, now_ms()))
}

#[tauri::command(async)]
pub fn history_get(state: State<AppState>, limit: usize) -> Result<Vec<HistoryItemDto>, String> {
    read_library(&state, |l| l.history(limit))
}

/// The event that tells the window how far Refresh covers is (an `ProgressDto`: songs checked of all).
pub const COVER_PROGRESS_EVENT: &str = "cover-progress";

/// Gives every saved `YouTube` song the cover of its song version, the artist's own release (see `crate::covers`), and
/// the same cover to the songs in the queue. One song at a time; it stops early if `YouTube` Music asks Pyxee to slow
/// down or the network is gone.
#[tauri::command(async)]
pub fn library_refresh_covers(app: AppHandle) -> Result<crate::dto::CoverRefreshDto, String> {
    let state = app.state::<AppState>();
    let songs = state
        .library
        .lock()
        .map_err(|_| "The library is unavailable.".to_string())?
        .youtube_songs()?;
    let source = std::sync::Arc::clone(&state.source);
    let done = crate::covers::refresh(
        &*source,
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
            let dto = crate::dto::ProgressDto { done, total };
            if let Err(e) = crate::shell::emit_noted(&app, COVER_PROGRESS_EVENT, dto) {
                log::warn!("could not send the cover refresh progress: {e}");
            }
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
    if !done.albums.is_empty() && done.updated.is_empty() {
        crate::state::emit_library(&app);
    }
    if !done.updated.is_empty() {
        crate::state::emit_library(&app);
        let covers: std::collections::HashMap<&str, &str> = done
            .updated
            .iter()
            .map(|(k, c)| (k.as_str(), c.as_str()))
            .collect();
        publish(&app, |p| {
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
    Ok(crate::dto::CoverRefreshDto {
        checked: u32::try_from(done.checked).unwrap_or(u32::MAX),
        updated: u32::try_from(done.updated.len()).unwrap_or(u32::MAX),
        albums: u32::try_from(done.albums.len()).unwrap_or(u32::MAX),
        stopped: done.stopped,
    })
}

#[tauri::command(async)]
pub fn history_clear(app: AppHandle) -> Result<Vec<HistoryItemDto>, String> {
    with_library(&app, super::library_service::LibraryService::clear_history)
}

#[tauri::command(async)]
pub fn history_remove(app: AppHandle, key: String) -> Result<Vec<HistoryItemDto>, String> {
    with_library(&app, |l| l.remove_from_history(&key))
}

#[tauri::command(async)]
pub fn history_restore(app: AppHandle, items: Vec<HistoryItemDto>) -> Result<(), String> {
    with_library(&app, |l| l.restore_history(&items))
}

/// Saves an album or playlist of `YouTube` Music to the library (now); true when it was not saved already.
#[tauri::command(async)]
pub fn release_save(
    app: AppHandle,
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
    with_library(&app, |l| l.save_release(&r))
}

/// Takes a saved release out of the library; hands it back for Undo (`release_restore`).
#[tauri::command(async)]
pub fn release_forget(app: AppHandle, id: String) -> Result<Option<SavedReleaseDto>, String> {
    with_library(&app, |l| l.forget_release(&id))
}

/// Undo of `release_forget`: the release as it was, saved when it was.
#[tauri::command(async)]
pub fn release_restore(app: AppHandle, release: SavedReleaseDto) -> Result<bool, String> {
    with_library(&app, |l| l.save_release(&release))
}

/// "Your year in music": the history between the first and last of `bounds`, with plays and time per stretch.
#[tauri::command(async)]
pub fn review_get(state: State<AppState>, bounds: Vec<i64>) -> Result<ReviewDto, String> {
    read_library(&state, |l| l.review(&bounds))
}

/// Library's lists made from the listener's own listening (most played, recently added, ...).
#[tauri::command(async)]
pub fn smart_lists_get(state: State<AppState>) -> Result<Vec<SmartListDto>, String> {
    read_library(&state, |l| l.smart_lists(now_ms()))
}

#[tauri::command(async)]
pub fn home_get(state: State<AppState>) -> Result<HomeDto, String> {
    read_library(&state, |l| l.home(now_ms()))
}

/// Output volume, 0-100. Takes effect within the next audio buffer, ramped so it never clicks.
#[tauri::command]
pub fn set_volume(state: State<AppState>, percent: u8) {
    state.volume.set_percent(percent);
}

/// Turns volume levelling on or off. What is playing follows at once.
#[tauri::command]
pub fn set_leveling(state: State<AppState>, on: bool) {
    state.leveling.set(on);
}

/// The loudness (LUFS) levelling brings songs to. What is playing follows at once.
#[tauri::command]
pub fn set_level_target(state: State<AppState>, lufs: f64) {
    state.leveling.set_target(lufs);
}

/// Lets Pyxee run a yt-dlp that is found (on) or never starts one (off, the default). Read before every run, so a
/// change applies to the next search or song without a restart. Desktop only: Android cannot run yt-dlp.
#[cfg(desktop)]
#[tauri::command]
pub fn set_ytdlp(state: State<AppState>, on: bool) {
    state.ytdlp.set(on);
}

/// How many seconds one song fades into the next, 0 (off) to 12. Only songs that follow each other by themselves fade;
/// a skip, a seek or a stop is always instant. Takes effect from the next song change.
#[tauri::command]
pub fn set_crossfade(state: State<AppState>, seconds: u8) {
    state.crossfade.set_secs(seconds);
}

/// Whether automix chooses how each measured pair of songs goes into the next (a gapless join, a beat-matched mix or an
/// outro mix; see `pyxee_audio::automix`). A pair that is not measured yet uses the crossfade. Read each time the
/// producer fills its buffer, so it applies from the next song change.
#[tauri::command]
pub fn set_automix(state: State<AppState>, on: bool) {
    state.crossfade.set_automix(on);
}

/// Whether the next song is downloaded and songs are measured ahead of time on a metered connection too (Settings >
/// Phone; off by default). Unmetered connections are not affected.
#[tauri::command]
pub fn set_fetch_ahead_on_metered(
    state: State<AppState>,
    offline: State<std::sync::Arc<crate::offline::Offline>>,
    on: bool,
) {
    state.fetch_ahead.set_on_metered(on);
    // The lists kept offline may download now, or must wait.
    offline.poke();
}

/// Whether the app was started with `PYXEE_PERF=1` (the window then reports what it does; see `perf_log`).
/// Developer builds only: a release build never writes the performance log.
pub(crate) fn perf_on() -> bool {
    DEV_TOOLS
        && std::env::var("PYXEE_PERF")
            .is_ok_and(|v| pyxee_sources::ytmusic::parse_switch(&v) == Ok(true))
}

/// One line for the performance log, only when `PYXEE_PERF=1`: what the app side did (a window put to sleep or woken,
/// memory handed back), so it can be read next to the page's own `perf:` lines.
pub(crate) fn perf_note(what: &str) {
    if perf_on() {
        log::info!("perf: {what}");
    }
}

#[tauri::command]
pub fn perf_enabled() -> bool {
    perf_on()
}

/// The system the app runs on (`windows`, `linux` or `macos`), so the window can say "Windows" only where it is true.
#[tauri::command]
pub fn platform() -> &'static str {
    std::env::consts::OS
}

/// How the seek bar fills in (`PYXEE_SEEK_MODE`): `step` (once a second), `pixel`, `glide` or `steps`. Anything else is
/// `step`, which the window reads as "nothing asked for": a saved choice, or its own default, applies then.
#[tauri::command]
pub fn seek_mode() -> String {
    if !DEV_TOOLS {
        return "step".into(); // the other fills are for comparing costs while developing
    }
    seek_mode_from(std::env::var("PYXEE_SEEK_MODE").ok().as_deref())
}

pub(crate) fn seek_mode_from(value: Option<&str>) -> String {
    let v = value.unwrap_or("").trim().to_ascii_lowercase();
    match v.as_str() {
        "pixel" | "glide" | "steps" => v,
        _ => "step".into(),
    }
}

/// Writes one interval of the window's own counts to the log. Only when `PYXEE_PERF=1`; each number is capped so a
/// page cannot write more than a line of plain digits.
#[tauri::command]
pub fn perf_log(report: PerfReportDto) {
    if !perf_on() {
        return;
    }
    log::info!("{}", perf_line(&report));
}

/// The log line for a report: digits only. The event counts are capped; the sizes are 32-bit numbers, so at most 10 digits.
fn perf_line(report: &PerfReportDto) -> String {
    let c = |n: u32| n.min(10_000_000);
    format!(
        "perf: {}s state={} position={} other={} dom-changes={} animations={} long-tasks={} long-frames={} hidden={} heap-kb={} heap-total-kb={} dom-nodes={} images={} image-kpx={} canvases={} canvas-kpx={}",
        report.seconds.clamp(1, 3600),
        c(report.state_events),
        c(report.position_events),
        c(report.other_events),
        c(report.dom_mutations),
        c(report.running_animations),
        c(report.long_tasks),
        c(report.long_frames),
        report.hidden,
        report.heap_used_kb,
        report.heap_total_kb,
        report.dom_nodes,
        report.images,
        report.image_kpx,
        report.canvases,
        report.canvas_kpx
    )
}

#[tauri::command]
pub fn get_log_info(state: State<AppState>) -> LogInfoDto {
    LogInfoDto {
        dir: state.log.dir.display().to_string(),
        file: state.log.file.display().to_string(),
        enabled: state.log.enabled,
        error: state.log_error.clone(),
    }
}

#[cfg(desktop)]
#[tauri::command]
pub fn open_log_folder(state: State<AppState>) -> Result<(), String> {
    if !state.log.enabled {
        return Err("Logging is off, so there is no log folder.".into());
    }
    crate::logging::open_folder(&state.log.dir)
}

/// Opens the releases page of Pyxee in the default browser (the page's own links do not leave the app window).
#[cfg(desktop)]
#[tauri::command]
pub fn open_release_page() -> Result<(), String> {
    crate::opener::open_url(crate::opener::RELEASES_URL)
}

/// Makes the native window (title bar, Mica backdrop) follow the theme the user picked, not only the
/// Windows setting. `None` follows the system again.
#[cfg(desktop)]
#[tauri::command]
pub fn set_window_theme(window: tauri::WebviewWindow, theme: Option<String>) -> Result<(), String> {
    window
        .set_theme(parse_window_theme(theme.as_deref())?)
        .map_err(|e| e.to_string())
}

/// On Android the page draws under the status and navigation bars, so their icons must be dark on a light page and
/// light on a dark one. `None` follows the system's dark theme setting again.
#[cfg(mobile)]
#[tauri::command]
pub async fn set_window_theme(app: AppHandle, theme: Option<String>) -> Result<(), String> {
    let dark = parse_window_theme(theme.as_deref())?.map(|t| t == tauri::Theme::Dark);
    // The Kotlin side runs on the main thread; this waits for it, so it must not be on the main thread itself.
    tauri::async_runtime::spawn_blocking(move || crate::shell::android::set_bars(&app, dark))
        .await
        .map_err(|e| e.to_string())?
}

/// Whether the page takes the system's Back gesture (see `shell::android::set_back`).
#[cfg(mobile)]
#[tauri::command]
pub async fn set_back_enabled(enabled: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::shell::android::set_back(enabled))
        .await
        .map_err(|e| e.to_string())?
}

/// A short vibration for a gesture that has taken effect (see `shell::android::haptic`).
#[cfg(mobile)]
#[tauri::command]
pub async fn haptic(kind: crate::shell::android::Haptic) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::shell::android::haptic(kind))
        .await
        .map_err(|e| e.to_string())?
}

/// Colours the window's border (and the Windows title bar and its text) like the cover-tinted theme: `#rrggbb`
/// values, or `None` to give a part back to the system.
#[cfg(desktop)]
#[tauri::command]
pub fn set_window_tint(
    window: tauri::WebviewWindow,
    border: Option<String>,
    caption: Option<String>,
    text: Option<String>,
) -> Result<(), String> {
    let parse = |v: Option<String>| match v {
        None => Ok(None),
        Some(hex) => crate::window::colorref(&hex)
            .map(Some)
            .ok_or_else(|| format!("not a #rrggbb colour: {hex}")),
    };
    crate::window::set_tint(&window, parse(border)?, parse(caption)?, parse(text)?);
    Ok(())
}

fn parse_window_theme(theme: Option<&str>) -> Result<Option<tauri::Theme>, String> {
    match theme {
        None => Ok(None),
        Some("dark") => Ok(Some(tauri::Theme::Dark)),
        Some("light") => Ok(Some(tauri::Theme::Light)),
        Some(other) => Err(format!("unknown window theme: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_performance_line_is_plain_numbers_each_capped() {
        let line = perf_line(&PerfReportDto {
            seconds: 0,
            state_events: 2,
            position_events: 10,
            other_events: 1,
            dom_mutations: u32::MAX,
            running_animations: 0,
            long_tasks: 3,
            long_frames: 4,
            hidden: true,
            heap_used_kb: 31_000,
            heap_total_kb: 45_000,
            dom_nodes: 1200,
            images: 14,
            image_kpx: 2300,
            canvases: 1,
            canvas_kpx: 4,
        });
        assert_eq!(
            line,
            "perf: 1s state=2 position=10 other=1 dom-changes=10000000 animations=0 long-tasks=3 long-frames=4 hidden=true heap-kb=31000 heap-total-kb=45000 dom-nodes=1200 images=14 image-kpx=2300 canvases=1 canvas-kpx=4"
        );
        assert!(!line.contains('\n'));
    }

    #[test]
    fn the_window_theme_is_dark_light_or_the_system() {
        assert_eq!(parse_window_theme(None), Ok(None));
        assert_eq!(
            parse_window_theme(Some("dark")),
            Ok(Some(tauri::Theme::Dark))
        );
        assert_eq!(
            parse_window_theme(Some("light")),
            Ok(Some(tauri::Theme::Light))
        );
        assert!(parse_window_theme(Some("neon")).is_err());
    }
}
