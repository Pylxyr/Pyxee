//! The Tauri program: the desktop window (Windows, Linux) and the Android app. `main.rs` starts it on the desktop; on
//! Android the activity calls [`run`] through `tauri::mobile_entry_point`.

/// What the listener calls the device, in messages about the songs and files on it.
pub(crate) const THIS_DEVICE: &str = if cfg!(mobile) {
    "this phone"
} else {
    "this PC"
};

mod albums;
mod analyzer;
mod artists;
mod audio_cache;
mod backdrop_video;
mod commands;
mod covers;
mod dto;
mod engine;
#[cfg(test)]
mod engine_tests;
mod leveling;
mod library_backup;
mod library_service;
mod link_import;
mod list_import;
mod local_cover;
mod local_library;
mod logging;
mod offline;
mod opener;
mod picker;
mod playlist_file;
mod quality;
mod recorder;
mod runner;
mod session;
mod shell;
mod sim;
mod sponsor;
mod spotify;
mod state;
#[cfg(desktop)]
mod tools;
#[cfg(desktop)]
mod updater;
mod window;

use pyxee_core::Player;
use pyxee_sources::innertube;
use pyxee_sources::jsruntime::JsRuntime;
use pyxee_sources::local::LocalSource;
use pyxee_sources::ytdlp::{Cookies, FORMAT_SELECTOR, ToolSwitch, YtDlpSource};
use pyxee_sources::ytmusic;
use pyxee_sources::{CompositeSource, MusicSource};
use state::AppState;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tauri::Manager;

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

/// Portable mode: the data folder next to the program, created if needed. `None` when this is an installed copy, or
/// when the folder cannot be created (a read-only location): the normal folders are used then, and the log says why.
#[cfg(desktop)]
fn portable_data_folder() -> Option<pyxee_shell::datadir::Resolved> {
    use pyxee_shell::datadir::{Note, Resolved};
    let dir = updater::portable_dir()?;
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(Resolved {
            notes: vec![Note {
                warn: false,
                text: format!("portable mode: everything is kept in {}", dir.display()),
            }],
            dir: Some(dir),
        }),
        Err(e) => {
            eprintln!("portable mode: cannot create {}: {e}", dir.display());
            None
        }
    }
}

/// An Android app has no portable copy: its data always lives in the app's own private folder.
#[cfg(mobile)]
fn portable_data_folder() -> Option<pyxee_shell::datadir::Resolved> {
    None
}

/// Prefers the updater's copy of yt-dlp (see `updater`), unless the developer pinned one with `PYXEE_YTDLP`.
#[cfg(desktop)]
fn with_updated_ytdlp(source: YtDlpSource, data_dir: Option<&std::path::Path>) -> YtDlpSource {
    match data_dir {
        Some(dir) if std::env::var_os("PYXEE_YTDLP").is_none_or(|v| v.is_empty()) => {
            source.with_preferred(updater::managed_ytdlp_path(dir))
        }
        _ => source,
    }
}

/// Search-box suggestions ask Google for completions of what is being typed, so they are off by default; developer builds
/// can turn them on with `PYXEE_SUGGESTIONS=1`.
fn with_suggestions_setting(source: YtDlpSource, allowed: bool) -> YtDlpSource {
    if allowed {
        source
    } else {
        log::info!(
            "search suggestions are off (the default; PYXEE_SUGGESTIONS=1 turns them on in a developer build)"
        );
        source.without_suggestions()
    }
}

/// `PYXEE_YTMUSIC_DIRECT=0` keeps Pyxee from asking `YouTube` Music's own API (songs search, Explore): songs searches then
/// use the yt-dlp flow and there is no Explore page. On (the default) changes nothing.
fn with_music_search_setting(source: YtDlpSource, direct_allowed: bool) -> YtDlpSource {
    if direct_allowed {
        source
    } else {
        log::info!("YouTube Music direct requests are off (PYXEE_YTMUSIC_DIRECT)");
        source.without_music_search()
    }
}

/// `PYXEE_DIRECT_STREAMS=0` keeps Pyxee from asking `YouTube`'s own `player` endpoint for stream addresses: every song is
/// then resolved by yt-dlp alone. On (the default) asks the endpoint first and uses yt-dlp when it gives nothing.
fn with_direct_streams_setting(source: YtDlpSource, direct_allowed: bool) -> YtDlpSource {
    if direct_allowed {
        source
    } else {
        log::info!(
            "direct stream requests are off (PYXEE_DIRECT_STREAMS): yt-dlp resolves every song"
        );
        source.without_direct_streams()
    }
}

/// Every `PYXEE_*` variable that changes how the app behaves. A release build runs with none of them: there is no
/// Settings > Advanced and no `.env` file any more, and a variable that happens to be set in the system is not read
/// either, so the app always runs with its built-in, safe defaults (no sign-in cookies, its own copy of yt-dlp, the
/// default log level). Developer builds keep reading them from the environment.
#[cfg(desktop)]
const BEHAVIOUR_VARS: [&str; 12] = [
    "PYXEE_YTDLP",
    "PYXEE_JS_RUNTIME",
    "PYXEE_COOKIES",
    "PYXEE_COOKIES_FROM_BROWSER",
    "PYXEE_YTDLP_PLAYER_CLIENT",
    "PYXEE_YTMUSIC_DIRECT",
    "PYXEE_DIRECT_STREAMS",
    "PYXEE_SUGGESTIONS",
    "PYXEE_LOG",
    "PYXEE_PERF",
    "PYXEE_SEEK_MODE",
    "PYXEE_SIM",
];

/// The variables to drop from the environment before anything reads it.
#[cfg(desktop)]
fn vars_to_ignore(dev_tools: bool) -> &'static [&'static str] {
    if dev_tools { &[] } else { &BEHAVIOUR_VARS }
}

/// The yt-dlp program the source may run (only while Settings > Updates > Use yt-dlp is on).
#[cfg(desktop)]
fn ytdlp_program(data_dir: Option<&std::path::Path>) -> YtDlpSource {
    with_updated_ytdlp(
        YtDlpSource::new(tools::locate("yt-dlp", "PYXEE_YTDLP")),
        data_dir,
    )
}

/// Android cannot run yt-dlp (a Python program): the source asks `YouTube` and `YouTube` Music directly, and its switch
/// for yt-dlp stays off for good (there is no setting for it on Android).
#[cfg(mobile)]
fn ytdlp_program(_data_dir: Option<&std::path::Path>) -> YtDlpSource {
    YtDlpSource::new("yt-dlp")
}

/// The plugins only the desktop has: one running copy, start at sign-in, toasts and the system's file dialogs.
#[cfg(desktop)]
fn desktop_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder
        // First, so a second launch is caught before anything else starts: it hands its arguments to the
        // running player (jump-list tasks, `--next`) and brings it to the front.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            shell::on_second_launch(app, &argv);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
}

/// Android's own parts: the media session and its playback service, the song pickers and the connection's state
/// (`shell/android.rs`, with the Kotlin side in `gen/android`).
#[cfg(mobile)]
fn mobile_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.plugin(shell::android::plugin())
}

/// Starts Pyxee: the desktop program's `main` and the Android activity both come here.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Before anything else (no other thread exists yet, and nothing has read the environment). An Android app is
    // started by the system with an environment the listener cannot set, and its process already runs the Java
    // threads, so there is nothing to remove and it would not be safe to.
    #[cfg(desktop)]
    for name in vars_to_ignore(commands::DEV_TOOLS) {
        // SAFETY: this is the first statement of `run`, called first by `main`, so no other thread exists yet that
        // could read or write the environment.
        unsafe { std::env::remove_var(name) };
    }
    let builder = backdrop_video::register(local_cover::register(tauri::Builder::default()));
    #[cfg(desktop)]
    let builder = desktop_plugins(builder);
    #[cfg(mobile)]
    let builder = mobile_plugins(builder);
    builder
        .setup(|app| {
            // Before anything can open a connection.
            #[cfg(mobile)]
            shell::android::init_tls();
            // Songs and documents Android hands out as content:// addresses, opened by the system.
            #[cfg(target_os = "android")]
            shell::android_files::init();
            // Where the files live: the Local application-data folder. Files from the old Roaming folder are
            // copied over once, before anything opens them (see `pyxee_shell::datadir`).
            // A portable copy (`portable.txt` next to the program) keeps everything in `data\\` beside it instead.
            let portable = portable_data_folder();
            let is_portable = portable.is_some();
            let moved = portable.unwrap_or_else(|| {
                pyxee_shell::datadir::resolve(
                    app.path().app_data_dir().ok().as_deref(),
                    app.path().app_local_data_dir().ok().as_deref(),
                )
            });
            let data_dir = moved.dir;
            // Before anything is written: a data folder made now is for its owner alone (an existing one is left as it is).
            if let Some(dir) = &data_dir {
                let _ = pyxee_shell::datadir::create_private(dir);
            }
            // Logging first, so everything that follows (and every panic) is recorded.
            let log_dir = data_dir
                .as_ref()
                .map_or_else(|| std::env::temp_dir().join("pyxee"), |d| d.join("logs"));
            let (log, log_error) = logging::init(&log_dir);
            if let Some(e) = &log_error {
                eprintln!("{e}");
            }
            for note in &moved.notes {
                if note.warn {
                    log::warn!("data folder: {}", note.text);
                } else {
                    log::info!("data folder: {}", note.text);
                }
            }
            // Leftovers of a save that a crash or a power cut cut short (nothing is saving yet, so none is in use).
            if let Some(dir) = &data_dir {
                let swept = pyxee_shell::atomic::sweep_stale(dir);
                if swept > 0 {
                    log::info!("removed {swept} leftover temporary file(s) from the data folder");
                }
            }
            // The video chosen for behind Now Playing, if one was.
            backdrop_video::load(data_dir.as_deref());
            let session_path = data_dir.as_ref().map(|d| d.join("session.json"));
            let player = session_path
                .as_deref()
                .and_then(session::load)
                .map_or_else(|| Player::new(seed()), Player::restore);

            // A portable copy keeps the web view's files beside the program too.
            let web_data =
                pyxee_shell::datadir::webview_dir(data_dir.as_deref().filter(|_| is_portable));
            let backdrop = window::apply_backdrop(&window::create_main(app, web_data)?);

            let (tx, rx) = mpsc::channel();
            log::info!("yt-dlp audio format preference: {FORMAT_SELECTOR}");
            // Installed: the system's cache folder for the app. Portable: beside the program, so nothing is left in
            // the user's profile.
            let portable_dir = if is_portable {
                data_dir.as_deref()
            } else {
                None
            };
            let system_cache = app.path().app_cache_dir().ok();
            // yt-dlp would otherwise cache in `~/.cache/yt-dlp`, a folder in the user's profile. A portable copy gives
            // it a `cache` folder of its own beside the program, apart from `data`.
            let portable_cache = portable_dir.and_then(pyxee_shell::datadir::portable_cache_dir);
            let ytdlp_cache = pyxee_shell::datadir::ytdlp_cache_dir(
                portable_cache.as_deref(),
                system_cache.as_deref(),
            );
            // Off: no yt-dlp runs, even one found next to the app or on PATH, until the person turns it on.
            let ytdlp_switch = ToolSwitch::new(false);
            let source: Arc<dyn MusicSource> = Arc::new(CompositeSource {
                remote: with_suggestions_setting(
                    with_direct_streams_setting(
                        with_music_search_setting(
                            ytdlp_program(data_dir.as_deref())
                                .with_tool_switch(ytdlp_switch.clone())
                                .with_cookies(Cookies::from_env())
                                .with_cache_dir(ytdlp_cache)
                                .with_js_runtime(JsRuntime::from_env()),
                            ytmusic::direct_requests_allowed_from_env(),
                        ),
                        innertube::direct_streams_allowed_from_env(),
                    ),
                    ytmusic::suggestions_allowed_from_env(),
                ),
                local: LocalSource,
            });
            let library = library_service::LibraryService::open_or_memory(
                data_dir.as_ref().map(|d| d.join("library.db")).as_deref(),
            );
            let save_signal = std::sync::Arc::new(session::SaveSignal::default());
            app.manage(AppState {
                seq: std::sync::atomic::AtomicU64::new(0),
                last_published: std::sync::Mutex::new(None),
                last_saved: std::sync::Mutex::new(Vec::new()),
                save_signal: save_signal.clone(),
                log,
                log_error,
                volume: pyxee_audio::pipeline::Volume::default(),
                crossfade: pyxee_audio::pipeline::Crossfade::default(),
                leveling: leveling::Leveling::default(),
                fetch_ahead: pyxee_shell::fetch_ahead::FetchAhead::new(),
                #[cfg(desktop)]
                ytdlp: ytdlp_switch,
                eq: pyxee_audio::eq::EqControl::default(),
                tune: pyxee_audio::tune::TuneControl::default(),
                sponsorblock: sponsor::SponsorBlock::default(),
                library: Mutex::new(library),
                source,
                player: Mutex::new(player),
                engine: Mutex::new(tx),
                backdrop,
                session_path,
            });
            let local = local_library::LocalLibrary::load(
                data_dir.as_ref().map(|d| d.join("local-library.json")),
            );
            let scan_local = local_library::wants_scan(&local);
            app.manage(local);
            app.manage(library_backup::BackupState::default());
            // Songs kept after they play. An installed copy keeps them in the system's cache folder (not the data
            // folder): they can take up to 4 GB. A portable copy keeps them in its own `data\audio`.
            // The lyrics of the songs looked up in the meantime are kept beside them, while songs are kept at all.
            app.manage(std::sync::Arc::new(
                audio_cache::AudioCache::open(
                    pyxee_shell::datadir::audio_cache_dir(portable_dir, system_cache.as_deref()),
                    data_dir.as_ref().map(|d| d.join("audio-cache.json")),
                )
                .with_lyrics(pyxee_shell::datadir::lyrics_cache_dir(
                    portable_dir,
                    system_cache.as_deref(),
                )),
            ));
            // The lists kept offline, whose songs are downloaded in the background into the cache above.
            app.manage(std::sync::Arc::new(offline::Offline::load(
                data_dir.as_ref().map(|d| d.join("offline-lists.json")),
            )));
            offline::spawn(app.handle().clone());
            // What was measured about songs (loudness, where they start and end), so each is measured once.
            app.manage(analyzer::Analyzer::new(pyxee_shell::datadir::analysis_dir(
                portable_dir,
                system_cache.as_deref(),
            )));
            app.manage(shell::ShellState::load(
                data_dir.as_ref().map(|d| d.join("shell.json")),
            ));
            app.manage(spotify::SpotifyState::default());
            app.manage(shell::UiPrefsState::load(
                data_dir
                    .as_ref()
                    .map(|d| d.join(pyxee_shell::uiprefs::FILE)),
            ));
            runner::spawn(app.handle().clone(), rx);
            // What changed in the chosen music folders since the last run (only changed files are read again).
            if scan_local {
                local_library::rescan(app.handle());
            }
            // The session is written here, off the thread that reports playback; a burst of requests (every pause,
            // skip and seek asks) becomes one write a moment later. Quitting saves on its own thread.
            {
                let handle = app.handle().clone();
                std::thread::Builder::new()
                    .name("session-writer".into())
                    .spawn(move || {
                        loop {
                            if save_signal.wait(std::time::Duration::from_hours(1)) {
                                std::thread::sleep(std::time::Duration::from_millis(250));
                                handle.state::<AppState>().save_session();
                            }
                        }
                    })
                    .ok();
            }
            // Installers that earlier updates downloaded are no longer needed.
            #[cfg(desktop)]
            std::thread::spawn(updater::clear_leftovers);
            shell::init(app.handle(), &std::env::args().collect::<Vec<_>>());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                window.app_handle().state::<AppState>().save_session();
            }
            shell::on_window_event(window, event);
        })
        .invoke_handler(tauri::generate_handler![
            commands::dispatch,
            commands::get_state,
            commands::window_info,
            commands::dev_catalog,
            commands::search,
            commands::suggest,
            commands::link_track,
            playlist_file::playlist_export,
            playlist_file::playlist_import,
            link_import::playlist_import_link,
            backdrop_video::backdrop_video_get,
            backdrop_video::backdrop_video_pick,
            backdrop_video::backdrop_video_clear,
            spotify::spotify_status,
            spotify::spotify_connect,
            spotify::spotify_disconnect,
            spotify::spotify_playlists,
            spotify::spotify_import,
            commands::related_get,
            commands::video_streams_get,
            commands::explore_get,
            commands::genres_get,
            commands::genre_get,
            commands::playlist_tracks_get,
            commands::artist_get,
            commands::charts_get,
            commands::station_get,
            commands::artist_find,
            #[cfg(desktop)]
            updater::update_check_app,
            #[cfg(desktop)]
            updater::update_install_app,
            #[cfg(desktop)]
            updater::update_check_ytdlp,
            #[cfg(desktop)]
            updater::update_install_ytdlp,
            commands::search_filters,
            commands::get_library,
            commands::library_set_liked,
            commands::liked_get,
            commands::library_albums,
            commands::library_artists,
            library_backup::library_backup,
            library_backup::library_restore_pick,
            library_backup::library_restore_cancel,
            library_backup::library_restore_apply,
            library_backup::library_restore_undo,
            commands::library_album,
            commands::album_playlist,
            commands::playlist_create,
            commands::playlist_rename,
            commands::playlist_delete,
            commands::playlist_restore,
            commands::playlist_add,
            commands::playlist_get,
            commands::playlist_remove_entry,
            commands::playlist_restore_entry,
            commands::playlist_remove_entries,
            commands::playlist_restore_entries,
            commands::playlist_move_entry,
            commands::playlist_set_order,
            commands::smart_lists_get,
            commands::review_get,
            commands::release_save,
            commands::release_forget,
            commands::release_restore,
            commands::history_get,
            commands::history_clear,
            commands::library_refresh_covers,
            commands::history_remove,
            commands::history_restore,
            commands::home_get,
            audio_cache::audio_cache_get,
            audio_cache::audio_cache_set_limit,
            audio_cache::audio_cache_clear,
            local_library::local_get,
            local_library::local_tracks,
            #[cfg(desktop)]
            local_library::local_add_folder,
            #[cfg(desktop)]
            local_library::local_remove_folder,
            #[cfg(mobile)]
            local_library::local_allow_music,
            #[cfg(mobile)]
            local_library::local_add_files,
            #[cfg(mobile)]
            local_library::local_remove_file,
            local_library::local_rescan,
            local_library::local_missing,
            commands::set_volume,
            commands::set_crossfade,
            commands::set_automix,
            commands::set_fetch_ahead_on_metered,
            offline::offline_get,
            offline::offline_keep,
            commands::set_leveling,
            commands::set_level_target,
            #[cfg(desktop)]
            commands::set_ytdlp,
            commands::get_log_info,
            commands::perf_enabled,
            commands::seek_mode,
            commands::platform,
            commands::perf_log,
            #[cfg(desktop)]
            commands::open_log_folder,
            #[cfg(desktop)]
            commands::open_release_page,
            commands::set_window_theme,
            #[cfg(mobile)]
            commands::set_back_enabled,
            #[cfg(mobile)]
            commands::haptic,
            #[cfg(desktop)]
            commands::set_window_tint,
            shell::commands::lyrics_get,
            shell::commands::cover_bytes,
            shell::commands::sleep_set,
            shell::commands::sleep_cancel,
            shell::commands::sleep_extend,
            shell::commands::sleep_get,
            shell::commands::shell_get,
            shell::commands::shell_set,
            shell::commands::lastfm_clear,
            #[cfg(desktop)]
            shell::commands::audio_devices_get,
            #[cfg(desktop)]
            shell::commands::audio_device_set,
            shell::commands::ui_prefs_get,
            shell::commands::ui_prefs_set,
            shell::commands::eq_get,
            shell::commands::eq_set,
            shell::commands::tune_get,
            shell::commands::tune_set,
            shell::commands::sponsorblock_get,
            shell::commands::sponsorblock_set,
            #[cfg(desktop)]
            shell::commands::flyout_hide,
            #[cfg(desktop)]
            shell::commands::flyout_open_main,
            #[cfg(desktop)]
            shell::commands::mini_toggle,
            #[cfg(desktop)]
            shell::commands::main_show
        ])
        .build(tauri::generate_context!())
        .expect("error while building Pyxee")
        .run(|app, event| {
            // The playing position is no longer saved every few seconds, so make sure the session is on the disk
            // however the app ends. Writes nothing if `quit` or a close already saved exactly this.
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>().save_session();
            }
        });
}

#[cfg(test)]
mod main_tests {
    #[cfg(desktop)]
    use super::*;

    #[test]
    fn no_config_lets_tauri_open_the_main_window_by_itself() {
        // `window::create_main` opens it; a platform's own list of windows replaces the common one entirely.
        for config in [
            include_str!("../tauri.conf.json"),
            include_str!("../tauri.linux.conf.json"),
        ] {
            let config: serde_json::Value = serde_json::from_str(config).unwrap();
            let windows = config["app"]["windows"].as_array().unwrap();
            let main = windows.iter().find(|w| w["label"] == "main").unwrap();
            assert_eq!(main["create"], false);
        }
    }

    #[cfg(desktop)]
    #[test]
    fn a_release_ignores_every_behaviour_variable_and_a_developer_build_none() {
        assert_eq!(vars_to_ignore(true), [] as [&str; 0]);
        let ignored = vars_to_ignore(false);
        for name in [
            "PYXEE_COOKIES",
            "PYXEE_COOKIES_FROM_BROWSER",
            "PYXEE_YTDLP",
            "PYXEE_LOG",
            "PYXEE_SIM",
        ] {
            assert!(ignored.contains(&name), "{name}");
        }
        assert!(ignored.iter().all(|n| n.starts_with("PYXEE_")));
        // build-time values are baked in, not read at run time
        assert!(
            !ignored
                .iter()
                .any(|n| n.contains("DISCORD") || n.contains("LASTFM") || n.contains("UPDATE"))
        );
    }
}
