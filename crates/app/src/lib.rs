//! The Tauri program: the desktop window (Windows, Linux). `main.rs` starts it. The Android app does not use Tauri:
//! it shares the Tauri-free crates (`pyxee-runtime` and below) through its own FFI crate.

/// What the listener calls the device, in messages about the songs and files on it.
pub(crate) const THIS_DEVICE: &str = "this PC";

mod backdrop_video;
mod commands;
mod library_backup;
mod link_import;
mod local_cover;
mod local_library;
mod opener;
mod picker;
mod playlist_file;
mod shell;
mod spotify;
mod state;
mod tools;
mod updater;
mod window;

// The shared, Tauri-free parts (see `pyxee_runtime`), under the names the desktop code has always used.
pub(crate) use pyxee_runtime::{dto, list_import, sim};

use pyxee_sources::ytdlp::{FORMAT_SELECTOR, ToolSwitch, YtDlpSource};
use state::AppState;
use std::sync::Arc;
use tauri::Manager;

/// Portable mode: the data folder next to the program, created if needed. `None` when this is an installed copy, or
/// when the folder cannot be created (a read-only location): the normal folders are used then, and the log says why.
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

/// Prefers the updater's copy of yt-dlp (see `updater`), unless the developer pinned one with `PYXEE_YTDLP`.
fn with_updated_ytdlp(source: YtDlpSource, data_dir: Option<&std::path::Path>) -> YtDlpSource {
    match data_dir {
        Some(dir) if std::env::var_os("PYXEE_YTDLP").is_none_or(|v| v.is_empty()) => {
            source.with_preferred(updater::managed_ytdlp_path(dir))
        }
        _ => source,
    }
}

/// Every `PYXEE_*` variable that changes how the app behaves. A release build runs with none of them: there is no
/// Settings > Advanced and no `.env` file any more, and a variable that happens to be set in the system is not read
/// either, so the app always runs with its built-in, safe defaults (no sign-in cookies, its own copy of yt-dlp, the
/// default log level). Developer builds keep reading them from the environment.
const BEHAVIOUR_VARS: [&str; 13] = [
    "PYXEE_YTDLP",
    "PYXEE_JS_RUNTIME",
    "PYXEE_COOKIES",
    "PYXEE_COOKIES_FROM_BROWSER",
    "PYXEE_YTDLP_PLAYER_CLIENT",
    // Read by the stream source in every build (sources::innertube), so it is dropped here too: a name from the source
    // itself, so renaming it there cannot leave this list behind.
    pyxee_sources::innertube::CLIENTS_VAR,
    "PYXEE_YTMUSIC_DIRECT",
    "PYXEE_DIRECT_STREAMS",
    "PYXEE_SUGGESTIONS",
    "PYXEE_LOG",
    "PYXEE_PERF",
    "PYXEE_SEEK_MODE",
    "PYXEE_SIM",
];

/// The variables to drop from the environment before anything reads it.
fn vars_to_ignore(dev_tools: bool) -> &'static [&'static str] {
    if dev_tools { &[] } else { &BEHAVIOUR_VARS }
}

/// The yt-dlp program the source may run (only while Settings > Updates > Use yt-dlp is on).
fn ytdlp_program(data_dir: Option<&std::path::Path>) -> YtDlpSource {
    with_updated_ytdlp(
        YtDlpSource::new(tools::locate("yt-dlp", "PYXEE_YTDLP")),
        data_dir,
    )
}

/// The plugins only the desktop has: one running copy, start at sign-in, toasts and the system's file dialogs.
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

/// Starts Pyxee: the desktop program's `main` and the Android activity both come here.
pub fn run() {
    // Before anything else (no other thread exists yet, and nothing has read the environment). An Android app is
    // started by the system with an environment the listener cannot set, and its process already runs the Java
    // threads, so there is nothing to remove and it would not be safe to.
    for name in vars_to_ignore(commands::DEV_TOOLS) {
        // SAFETY: this is the first statement of `run`, called first by `main`, so no other thread exists yet that
        // could read or write the environment.
        unsafe { std::env::remove_var(name) };
    }
    let builder = backdrop_video::register(local_cover::register(tauri::Builder::default()));
    let builder = desktop_plugins(builder);
    builder
        .setup(|app| {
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
            // The video chosen for behind Now Playing, if one was.
            backdrop_video::load(data_dir.as_deref());
            // A portable copy keeps the web view's files beside the program too.
            let web_data =
                pyxee_shell::datadir::webview_dir(data_dir.as_deref().filter(|_| is_portable));
            let backdrop = window::apply_backdrop(&window::create_main(app, web_data)?);
            app.manage(state::Backdrop(backdrop));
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
            let source = pyxee_runtime::music_source(
                ytdlp_program(data_dir.as_deref()),
                &ytdlp_switch,
                ytdlp_cache,
            );
            // Songs kept after they play: an installed copy keeps them in the system's cache folder (not the data
            // folder), as they can take up to 4 GB; a portable copy in its own `data` folder. The lyrics looked up
            // meanwhile are kept beside them, and what was measured about songs next to those.
            let runtime: AppState = pyxee_runtime::start(pyxee_runtime::Config {
                audio_dir: pyxee_shell::datadir::audio_cache_dir(
                    portable_dir,
                    system_cache.as_deref(),
                ),
                lyrics_dir: pyxee_shell::datadir::lyrics_cache_dir(
                    portable_dir,
                    system_cache.as_deref(),
                ),
                analysis_dir: pyxee_shell::datadir::analysis_dir(
                    portable_dir,
                    system_cache.as_deref(),
                ),
                data_dir: data_dir.clone(),
                notes: moved.notes,
                source,
                ytdlp: ytdlp_switch,
                ui: Arc::new(state::TauriUi(app.handle().clone())),
                // The desktop turns the log on with `PYXEE_LOG` alone.
                log_level: None,
            });
            app.manage(runtime);
            let local = local_library::LocalLibrary::load(
                data_dir.as_ref().map(|d| d.join("local-library.json")),
            );
            let scan_local = local_library::wants_scan(&local);
            app.manage(local);
            app.manage(shell::ShellState::load(
                data_dir.as_ref().map(|d| d.join("shell.json")),
            ));
            app.manage(spotify::SpotifyState::default());
            app.manage(playlist_file::ImportState::default());
            app.manage(shell::UiPrefsState::load(
                data_dir
                    .as_ref()
                    .map(|d| d.join(pyxee_shell::uiprefs::FILE)),
            ));
            // What changed in the chosen music folders since the last run (only changed files are read again).
            if scan_local {
                local_library::rescan(app.handle());
            }
            // Installers that earlier updates downloaded are no longer needed.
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
            playlist_file::import_cancel,
            playlist_file::import_retry,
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
            updater::update_check_app,
            updater::update_install_app,
            updater::update_check_ytdlp,
            updater::update_install_ytdlp,
            updater::set_playback_helper,
            updater::install_playback_helper,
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
            commands::history_undo_clear,
            commands::library_refresh_covers,
            commands::history_remove,
            commands::history_restore,
            commands::home_get,
            commands::audio_cache_get,
            commands::audio_cache_set_limit,
            commands::audio_cache_clear,
            local_library::local_get,
            local_library::local_tracks,
            local_library::local_play_all,
            local_library::local_add_folder,
            local_library::local_remove_folder,
            local_library::local_rescan,
            local_library::local_missing,
            commands::set_volume,
            commands::set_crossfade,
            commands::set_automix,
            commands::offline_get,
            commands::offline_keep,
            commands::set_leveling,
            commands::set_level_target,
            commands::set_ytdlp,
            commands::get_log_info,
            commands::perf_enabled,
            commands::seek_mode,
            commands::platform,
            commands::perf_log,
            commands::open_log_folder,
            commands::open_release_page,
            commands::set_window_theme,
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
            shell::commands::audio_devices_get,
            shell::commands::audio_device_set,
            shell::commands::ui_prefs_get,
            shell::commands::ui_prefs_set,
            shell::commands::eq_get,
            shell::commands::eq_set,
            shell::commands::tune_get,
            shell::commands::tune_set,
            shell::commands::sponsorblock_get,
            shell::commands::sponsorblock_set,
            shell::commands::flyout_hide,
            shell::commands::flyout_open_main,
            shell::commands::mini_toggle,
            shell::commands::main_show
        ])
        .build(tauri::generate_context!())
        .expect("error while building Pyxee")
        .run(|app, event| {
            // The playing position is no longer saved every few seconds, so make sure the session is on the disk
            // however the app ends. Writes nothing if `quit` or a close already saved exactly this.
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>().save_session();
                // A count of repeated lines still waiting for the next record is written now, or it is lost.
                log::logger().flush();
            }
        });
}

#[cfg(test)]
mod main_tests {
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
            "PYXEE_STREAM_CLIENTS",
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
