// Tauri hands a command its arguments by value (`State`, `AppHandle`, the deserialised payload): the signature is not ours to change.
#![allow(clippy::needless_pass_by_value)]

//! The window's commands. Each is a thin wrapper over `pyxee_runtime::api`, which the Android app calls too: the work
//! lives there, here only how Tauri runs it (on its worker pool, off the window's own thread, where it can block).

use crate::dto::{
    AddResultDto, ArtistDto, ChartsDto, CommandDto, ExploreShelfDto, FilterInfoDto, GenreDto,
    HistoryItemDto, HomeDto, LibrarySnapshotDto, LogInfoDto, PerfReportDto, PlayerStateDto,
    PlaylistDto, PlaylistSnapshotDto, RemovedEntryDto, SearchErrorDto, SearchFilterDto,
    SearchResponseDto, TrackDto, VideoStreamDto, WindowInfoDto,
};
use crate::sim::catalog;
use crate::state::AppState;
use pyxee_runtime::api;
use tauri::State;

/// Runs `f` on a worker thread with its own handle on the engine: for the calls that wait on the network.
async fn off_thread<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&pyxee_runtime::AppState) -> Result<T, SearchErrorDto> + Send + 'static,
) -> Result<T, SearchErrorDto> {
    let state = std::sync::Arc::clone(state);
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .unwrap_or_else(|e| {
            Err(SearchErrorDto {
                kind: crate::dto::SearchErrorKind::Other,
                message: e.to_string(),
            })
        })
}

#[tauri::command]
pub fn dispatch(state: State<AppState>, command: CommandDto) {
    api::dispatch(&state, command);
}

#[tauri::command]
pub fn get_state(state: State<AppState>) -> PlayerStateDto {
    api::player_state(&state)
}

#[tauri::command]
pub fn window_info(backdrop: State<crate::state::Backdrop>) -> WindowInfoDto {
    WindowInfoDto {
        backdrop: backdrop.0.clone(),
    }
}

/// The songs kept for playing offline and the room they may take.
#[tauri::command(async)]
pub fn audio_cache_get(state: State<AppState>) -> crate::dto::AudioCacheDto {
    api::audio_cache(&state)
}

/// 0 turns the cache off and empties it.
#[tauri::command(async)]
pub fn audio_cache_set_limit(
    state: State<AppState>,
    limit_mb: u32,
) -> Result<crate::dto::AudioCacheDto, String> {
    api::audio_cache_set_limit(&state, limit_mb)
}

#[tauri::command(async)]
pub fn audio_cache_clear(state: State<AppState>) -> crate::dto::AudioCacheDto {
    api::audio_cache_clear(&state)
}

pub use pyxee_runtime::DEV_TOOLS;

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

#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    query: String,
    filter: SearchFilterDto,
) -> Result<SearchResponseDto, SearchErrorDto> {
    off_thread(&state, move |s| api::search(s, &query, filter)).await
}

#[tauri::command]
pub async fn link_track(
    state: State<'_, AppState>,
    key: String,
) -> Result<TrackDto, SearchErrorDto> {
    off_thread(&state, move |s| api::link_track(s, &key)).await
}

#[tauri::command]
pub async fn suggest(state: State<'_, AppState>, prefix: String) -> Result<Vec<String>, ()> {
    Ok(off_thread(&state, move |s| Ok(api::suggest(s, &prefix)))
        .await
        .unwrap_or_default())
}

#[tauri::command]
pub async fn related_get(
    state: State<'_, AppState>,
    key: String,
    count: u32,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    off_thread(&state, move |s| api::related(s, &key, count)).await
}

#[tauri::command]
pub async fn video_streams_get(
    state: State<'_, AppState>,
    key: String,
    max_height: u32,
) -> Result<Vec<VideoStreamDto>, SearchErrorDto> {
    off_thread(&state, move |s| api::video_streams(s, &key, max_height)).await
}

#[tauri::command]
pub async fn explore_get(
    state: State<'_, AppState>,
) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    off_thread(&state, api::explore).await
}

#[tauri::command]
pub async fn genres_get(state: State<'_, AppState>) -> Result<Vec<GenreDto>, SearchErrorDto> {
    off_thread(&state, api::genres).await
}

#[tauri::command]
pub async fn genre_get(
    state: State<'_, AppState>,
    params: String,
) -> Result<Vec<ExploreShelfDto>, SearchErrorDto> {
    off_thread(&state, move |s| api::genre(s, &params)).await
}

#[tauri::command]
pub async fn playlist_tracks_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    off_thread(&state, move |s| api::playlist_tracks(s, &id)).await
}

#[tauri::command]
pub async fn artist_get(
    state: State<'_, AppState>,
    id: String,
) -> Result<ArtistDto, SearchErrorDto> {
    off_thread(&state, move |s| api::artist(s, &id)).await
}

#[tauri::command]
pub async fn charts_get(
    state: State<'_, AppState>,
    country: Option<String>,
) -> Result<ChartsDto, SearchErrorDto> {
    off_thread(&state, move |s| api::charts(s, country.as_deref())).await
}

#[tauri::command]
pub async fn station_get(
    state: State<'_, AppState>,
    id: String,
    count: u32,
) -> Result<Vec<TrackDto>, SearchErrorDto> {
    off_thread(&state, move |s| api::station(s, &id, count)).await
}

#[tauri::command]
pub async fn artist_find(
    state: State<'_, AppState>,
    name: String,
) -> Result<Option<String>, SearchErrorDto> {
    off_thread(&state, move |s| api::artist_find(s, &name)).await
}

#[tauri::command]
pub fn search_filters(state: State<AppState>) -> Vec<FilterInfoDto> {
    api::search_filters(&state)
}

// ------------------------------------------------------------------ library
//
// These are `#[tauri::command(async)]`: Tauri then runs them on its worker pool instead of the thread that handles the
// window's messages. They lock the library (SQLite on disk, which can take a while behind an antivirus scan or a busy
// writer) and a sync command would hold the window's own thread for that long.

#[tauri::command(async)]
pub fn get_library(state: State<AppState>) -> Result<LibrarySnapshotDto, String> {
    api::library(&state)
}

#[tauri::command(async)]
pub fn library_set_liked(
    state: State<AppState>,
    track: TrackDto,
    liked: bool,
) -> Result<(), String> {
    api::set_liked(&state, &track, liked)
}

#[tauri::command(async)]
pub fn liked_get(state: State<AppState>) -> Result<Vec<TrackDto>, String> {
    api::liked(&state)
}

#[tauri::command(async)]
pub fn playlist_create(
    state: State<AppState>,
    name: String,
    tracks: Vec<TrackDto>,
) -> Result<i64, String> {
    api::playlist_create(&state, &name, &tracks)
}

#[tauri::command(async)]
pub fn playlist_rename(state: State<AppState>, id: i64, name: String) -> Result<(), String> {
    api::playlist_rename(&state, id, &name)
}

#[tauri::command(async)]
pub fn playlist_delete(state: State<AppState>, id: i64) -> Result<PlaylistSnapshotDto, String> {
    api::playlist_delete(&state, id)
}

#[tauri::command(async)]
pub fn playlist_restore(
    state: State<AppState>,
    snapshot: PlaylistSnapshotDto,
) -> Result<(), String> {
    api::playlist_restore(&state, &snapshot)
}

#[tauri::command(async)]
pub fn playlist_add(
    state: State<AppState>,
    id: i64,
    tracks: Vec<TrackDto>,
) -> Result<AddResultDto, String> {
    api::playlist_add(&state, id, &tracks)
}

#[tauri::command(async)]
pub fn playlist_get(state: State<AppState>, id: i64) -> Result<PlaylistDto, String> {
    api::playlist(&state, id)
}

#[tauri::command(async)]
pub fn playlist_remove_entry(
    state: State<AppState>,
    entry_id: i64,
) -> Result<RemovedEntryDto, String> {
    api::playlist_remove_entry(&state, entry_id)
}

#[tauri::command(async)]
pub fn playlist_restore_entry(
    state: State<AppState>,
    removed: RemovedEntryDto,
) -> Result<i64, String> {
    api::playlist_restore_entry(&state, &removed)
}

#[tauri::command(async)]
pub fn playlist_move_entry(state: State<AppState>, entry_id: i64, to: usize) -> Result<(), String> {
    api::playlist_move_entry(&state, entry_id, to)
}

#[tauri::command(async)]
pub fn history_get(state: State<AppState>, limit: usize) -> Result<Vec<HistoryItemDto>, String> {
    api::history(&state, limit)
}

/// Removes the selected entries of a playlist together, in this order; `playlist_restore_entries` undoes it.
#[tauri::command(async)]
pub fn playlist_remove_entries(
    state: State<AppState>,
    entry_ids: Vec<i64>,
) -> Result<Vec<RemovedEntryDto>, String> {
    api::playlist_remove_entries(&state, &entry_ids)
}

#[tauri::command(async)]
pub fn playlist_restore_entries(
    state: State<AppState>,
    removed: Vec<RemovedEntryDto>,
) -> Result<Vec<i64>, String> {
    api::playlist_restore_entries(&state, &removed)
}

/// Puts a playlist in the order the page sorted it to (or back, for Undo); returns the order it had.
#[tauri::command(async)]
pub fn playlist_set_order(
    state: State<AppState>,
    id: i64,
    entry_ids: Vec<i64>,
) -> Result<Vec<i64>, String> {
    api::playlist_set_order(&state, id, &entry_ids)
}

/// Library's Albums: the albums of the saved songs and of the songs on this PC.
#[tauri::command(async)]
pub fn library_albums(
    state: State<AppState>,
    local: State<crate::local_library::LocalLibrary>,
) -> Result<crate::dto::AlbumsDto, String> {
    api::albums(&state, &local.all_tracks())
}

/// Library's Artists: the artists of the saved songs and of the songs on this PC.
#[tauri::command(async)]
pub fn library_artists(
    state: State<AppState>,
    local: State<crate::local_library::LocalLibrary>,
) -> Result<crate::dto::ArtistsDto, String> {
    api::artists(&state, &local.all_tracks())
}

/// One album of Library's Albums with its songs; `None` when it is gone (its songs unliked, its folder removed).
#[tauri::command(async)]
pub fn library_album(
    state: State<AppState>,
    local: State<crate::local_library::LocalLibrary>,
    key: String,
) -> Result<Option<crate::dto::AlbumPageDto>, String> {
    api::album(&state, &key, &local.all_tracks())
}

/// The playlist that plays a song's album whole, for the song menu's Go to album (see `api::album_playlist`).
#[tauri::command]
pub async fn album_playlist(
    state: State<'_, AppState>,
    title: String,
    artist: String,
    release_id: Option<String>,
) -> Result<Option<String>, SearchErrorDto> {
    off_thread(&state, move |s| {
        api::album_playlist(s, &title, &artist, release_id.as_deref())
    })
    .await
}

/// Saves an album or playlist of `YouTube` Music to the library (now); true when it was not saved already.
#[tauri::command(async)]
pub fn release_save(
    state: State<AppState>,
    id: String,
    title: String,
    artist: String,
    subtitle: String,
    thumbnail: Option<String>,
) -> Result<bool, String> {
    api::release_save(&state, id, title, artist, subtitle, thumbnail)
}

/// Takes a saved release out of the library; hands it back for Undo (`release_restore`).
#[tauri::command(async)]
pub fn release_forget(
    state: State<AppState>,
    id: String,
) -> Result<Option<crate::dto::SavedReleaseDto>, String> {
    api::release_forget(&state, &id)
}

/// Undo of `release_forget`: the release as it was, saved when it was.
#[tauri::command(async)]
pub fn release_restore(
    state: State<AppState>,
    release: crate::dto::SavedReleaseDto,
) -> Result<bool, String> {
    api::release_restore(&state, &release)
}

/// "Your year in music": the history between the first and last of `bounds`, with plays and time per stretch.
#[tauri::command(async)]
pub fn review_get(
    state: State<AppState>,
    bounds: Vec<i64>,
) -> Result<crate::dto::ReviewDto, String> {
    api::review(&state, &bounds)
}

/// Library's lists made from the listener's own listening (most played, recently added, ...).
#[tauri::command(async)]
pub fn smart_lists_get(state: State<AppState>) -> Result<Vec<crate::dto::SmartListDto>, String> {
    api::smart_lists(&state)
}

/// The lists kept offline and how many of their songs are on this PC.
#[tauri::command(async)]
pub fn offline_get(state: State<AppState>) -> crate::dto::OfflineDto {
    api::offline(&state)
}

/// Starts (`keep`) or stops keeping `list` (`liked` or `playlist:<id>`) offline.
#[tauri::command(async)]
pub fn offline_keep(
    state: State<AppState>,
    list: String,
    keep: bool,
) -> Result<crate::dto::OfflineDto, String> {
    api::offline_keep(&state, &list, keep)
}

#[tauri::command(async)]
pub fn library_refresh_covers(
    state: State<AppState>,
) -> Result<crate::dto::CoverRefreshDto, String> {
    api::refresh_covers(&state)
}

#[tauri::command(async)]
pub fn history_clear(state: State<AppState>) -> Result<u64, String> {
    let token = pyxee_runtime::state::with_library(
        &state,
        pyxee_runtime::library_service::LibraryService::park_history,
    )?;
    let weak = std::sync::Arc::downgrade(&state);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        if let Some(state) = weak.upgrade()
            && let Ok(mut lib) = state.library.lock()
            && let Err(e) = lib.discard_parked(token)
        {
            log::warn!("could not discard history Undo: {e}");
        }
    });
    Ok(token)
}

#[tauri::command(async)]
pub fn history_undo_clear(state: State<AppState>, token: u64) -> Result<(), String> {
    pyxee_runtime::state::with_library(&state, |lib| lib.undo_history_clear(token))
}

#[tauri::command(async)]
pub fn history_remove(state: State<AppState>, key: String) -> Result<Vec<HistoryItemDto>, String> {
    api::history_remove(&state, &key)
}

#[tauri::command(async)]
pub fn history_restore(state: State<AppState>, items: Vec<HistoryItemDto>) -> Result<(), String> {
    api::history_restore(&state, &items)
}

#[tauri::command(async)]
pub fn home_get(state: State<AppState>) -> Result<HomeDto, String> {
    api::home(&state)
}

#[tauri::command]
pub fn set_volume(state: State<AppState>, percent: u8) {
    api::set_volume(&state, percent);
}

#[tauri::command]
pub fn set_leveling(state: State<AppState>, on: bool) {
    api::set_leveling(&state, on);
}

#[tauri::command]
pub fn set_level_target(state: State<AppState>, lufs: f64) {
    api::set_level_target(&state, lufs);
}

/// Desktop only in practice: Android cannot run yt-dlp.
#[tauri::command]
pub fn set_ytdlp(state: State<AppState>, on: bool) {
    api::set_ytdlp(&state, on);
}

#[tauri::command]
pub fn set_crossfade(state: State<AppState>, seconds: u8) {
    api::set_crossfade(&state, seconds);
}

#[tauri::command]
pub fn set_automix(state: State<AppState>, on: bool) {
    api::set_automix(&state, on);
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

#[tauri::command]
pub fn open_log_folder(state: State<AppState>) -> Result<(), String> {
    if !state.log.enabled {
        return Err("Logging is off, so there is no log folder.".into());
    }
    let dir = &state.log.dir;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    crate::opener::open_folder(dir)
}

/// Opens the releases page of Pyxee in the default browser (the page's own links do not leave the app window).
#[tauri::command]
pub fn open_release_page() -> Result<(), String> {
    crate::opener::open_url(crate::opener::RELEASES_URL)
}

/// Makes the native window (title bar, Mica backdrop) follow the theme the user picked, not only the
/// Windows setting. `None` follows the system again.
#[tauri::command]
pub fn set_window_theme(window: tauri::WebviewWindow, theme: Option<String>) -> Result<(), String> {
    window
        .set_theme(parse_window_theme(theme.as_deref())?)
        .map_err(|e| e.to_string())
}

/// Colours the window's border (and the Windows title bar and its text) like the cover-tinted theme: `#rrggbb`
/// values, or `None` to give a part back to the system.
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
