//! Where the app keeps its files, and the one-time move from the Roaming to the Local application-data folder.
//!
//! Pyxee used to keep everything in `%APPDATA%\dev.pyxee.app` (Roaming). A live `SQLite` file with `-wal`/`-shm`
//! side files does not belong in a folder that roaming profiles, folder redirection or backup tools sync: a
//! half-synced database is a corrupt one. `%LOCALAPPDATA%\dev.pyxee.app` never leaves the machine.
//!
//! The move is a copy, never a delete, and it never risks the user's library:
//! * nothing is overwritten: once the new folder has a `library.db`, the old folder is not looked at again;
//! * each file is copied under a temporary name and renamed, so an interrupted copy leaves no truncated database;
//! * if the library cannot be copied, the app keeps using the old folder for everything (and retries next start),
//!   instead of starting with an empty library;
//! * the originals stay where they were (a backup the user can delete).

use std::fs;
use std::path::{Path, PathBuf};

/// The database and its side files, in copy order: `library.db` last, so it only appears once its `-wal` is in place.
const DB: &str = "library.db";
const DB_FILES: [&str; 3] = ["library.db-wal", "library.db-shm", DB];
/// Small state files. Losing one costs the queue or the settings, not the library, so a failure here is only noted.
const STATE_FILES: [&str; 3] = ["session.json", "shell.json", "ui-prefs.json"];

/// Something worth writing to the log once logging is up (this runs before it starts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub warn: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The folder to use, or `None` if the system has none to offer.
    pub dir: Option<PathBuf>,
    pub notes: Vec<Note>,
}

/// An empty file with this name next to the program turns on portable mode (the zip from the release carries one).
pub const PORTABLE_MARKER: &str = "portable.txt";
/// In portable mode everything the app writes goes in this folder next to the program.
pub const PORTABLE_DATA: &str = "data";

/// Portable mode: if `portable.txt` sits next to the program (`exe_dir`), the data folder is `exe_dir\data`, so the
/// whole app can be copied or deleted as one folder and nothing is left in the user's profile. `None`: installed mode.
/// The Roaming-to-Local move does not apply to a portable folder.
#[must_use]
pub fn portable_dir(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .join(PORTABLE_MARKER)
        .is_file()
        .then(|| exe_dir.join(PORTABLE_DATA))
}

/// The web view's folder inside a portable data folder.
pub const PORTABLE_WEBVIEW: &str = "webview";

/// Where a portable copy's web view keeps its own files (its settings store and the pictures it has loaded). Left to
/// itself it makes them in the user's profile. `None` (leave it there) for an installed copy, and for a copy run from
/// a network share (`\\server\...`): Microsoft warns that the web view can crash or lose data on a network drive.
#[must_use]
pub fn webview_dir(portable_data: Option<&Path>) -> Option<PathBuf> {
    portable_data
        .filter(|d| !d.as_os_str().to_string_lossy().starts_with(r"\\"))
        .map(|d| d.join(PORTABLE_WEBVIEW))
}

/// The folder that holds the songs kept for playing offline, inside the folder it is given.
pub const AUDIO_CACHE: &str = "audio";

/// Where kept songs go. A portable copy keeps them in its own data folder (`portable_data`), so that copying or deleting
/// the program folder takes them along and nothing is left in the user's profile. An installed copy uses the system's
/// cache folder for the app (`system_cache`): kept songs can take up to 4 GB, which does not belong in the data folder
/// that backup tools may sync. `None` when there is no folder to offer.
#[must_use]
pub fn audio_cache_dir(
    portable_data: Option<&Path>,
    system_cache: Option<&Path>,
) -> Option<PathBuf> {
    portable_data
        .or(system_cache)
        .map(|dir| dir.join(AUDIO_CACHE))
}

/// The folder that holds the lyrics kept with the offline songs, inside the folder it is given.
pub const LYRICS_CACHE: &str = "lyrics";

/// Where kept lyrics go: beside the kept songs (see [`audio_cache_dir`]), so they come and go together.
#[must_use]
pub fn lyrics_cache_dir(
    portable_data: Option<&Path>,
    system_cache: Option<&Path>,
) -> Option<PathBuf> {
    portable_data
        .or(system_cache)
        .map(|dir| dir.join(LYRICS_CACHE))
}

/// The folder that holds what was measured about songs, inside the folder it is given.
pub const ANALYSIS: &str = "analysis";

/// Where song measurements go: with the other caches (see [`audio_cache_dir`]). Losing them only means measuring again.
#[must_use]
pub fn analysis_dir(portable_data: Option<&Path>, system_cache: Option<&Path>) -> Option<PathBuf> {
    portable_data.or(system_cache).map(|dir| dir.join(ANALYSIS))
}

/// The folder that holds yt-dlp's own cache, inside the folder it is given.
pub const YTDLP_CACHE: &str = "yt-dlp";

/// The folder a portable copy keeps caches in: `cache` beside the program, next to `data` and not inside it, so what
/// can be deleted at any time is apart from what is the user's (the library, the settings). `portable_data` is the
/// portable data folder (see [`portable_dir`]).
pub const PORTABLE_CACHE: &str = "cache";

/// See [`PORTABLE_CACHE`]. `None` when `portable_data` has no parent folder.
#[must_use]
pub fn portable_cache_dir(portable_data: &Path) -> Option<PathBuf> {
    portable_data.parent().map(|dir| dir.join(PORTABLE_CACHE))
}

/// Where yt-dlp keeps what it remembers between runs: without this it uses `~/.cache/yt-dlp` in the user's profile
/// (on Windows `%USERPROFILE%\.cache\yt-dlp`). A portable copy keeps it in its own `cache` folder beside the program
/// (`portable_cache`, see [`portable_cache_dir`]), an installed one in the system's cache folder for the app
/// (`system_cache`). `None` when there is neither.
#[must_use]
pub fn ytdlp_cache_dir(
    portable_cache: Option<&Path>,
    system_cache: Option<&Path>,
) -> Option<PathBuf> {
    portable_cache
        .or(system_cache)
        .map(|dir| dir.join(YTDLP_CACHE))
}

/// Picks the data folder. `old` is the former (Roaming) folder, `new` the Local one.
pub fn resolve(old: Option<&Path>, new: Option<&Path>) -> Resolved {
    let mut notes = Vec::new();
    let dir = match (old, new) {
        (old, None) => old.map(Path::to_path_buf),
        (None, Some(new)) => Some(new.to_path_buf()),
        (Some(old), Some(new)) if same(old, new) => Some(new.to_path_buf()),
        (Some(old), Some(new)) => Some(if migrate(old, new, &mut notes) {
            new.to_path_buf()
        } else {
            old.to_path_buf()
        }),
    };
    Resolved { dir, notes }
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Copies what is in `old` into `new`. `true`: use `new`. `false`: the library could not be brought over, use `old`.
fn migrate(old: &Path, new: &Path, notes: &mut Vec<Note>) -> bool {
    // Nothing to bring over, or the new folder is already in use (its library exists): leave `old` alone.
    if !old.is_dir() || new.join(DB).exists() {
        return true;
    }
    let warn = |notes: &mut Vec<Note>, text: String| notes.push(Note { warn: true, text });
    if let Err(e) = fs::create_dir_all(new) {
        warn(
            notes,
            format!(
                "cannot create {}: {e}; keeping the library and settings in {}",
                new.display(),
                old.display()
            ),
        );
        return false;
    }
    // `library.db` is the commit marker for the whole move (once it exists the old folder is never looked at again),
    // so everything else goes first, and a failure anywhere undoes what this run copied and keeps the old folder:
    // the next start tries again, and nothing (settings included) is silently left behind.
    let mut copied: Vec<&str> = Vec::new();
    let mut names: Vec<&str> = STATE_FILES.to_vec();
    if old.join(DB).is_file() {
        names.extend(DB_FILES);
    }
    for name in names {
        let (src, dst) = (old.join(name), new.join(name));
        if !src.is_file() || (STATE_FILES.contains(&name) && dst.exists()) {
            continue;
        }
        if let Err(e) = copy_atomic(&src, &dst) {
            // A journal without its database, or a stale copy of a file the old folder keeps changing, must not stay.
            for done in &copied {
                let _ = fs::remove_file(new.join(done));
            }
            warn(
                notes,
                format!(
                    "could not copy {name} to {}: {e}; keeping the library and settings in {}",
                    new.display(),
                    old.display()
                ),
            );
            return false;
        }
        copied.push(name);
    }
    if !copied.is_empty() {
        notes.push(Note {
            warn: false,
            text: format!(
                "moved {} from {} to {} (the originals were left in place and can be deleted)",
                copied.join(", "),
                old.display(),
                new.display()
            ),
        });
    }
    true
}

/// Copies `src` to `dst` through `<dst>.tmp`, checking the size and flushing it to disk, so `dst` is either complete or absent.
fn copy_atomic(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut tmp = dst.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let result = (|| {
        let mut from = fs::File::open(src)?;
        let mut to = fs::File::create(&tmp)?;
        let n = std::io::copy(&mut from, &mut to)?;
        if n != from.metadata()?.len() {
            return Err(std::io::Error::other(
                "the copy is not the size of the original",
            ));
        }
        // Flushed before it takes its name, like `atomic::write`: after a power cut `dst` is complete or absent.
        to.sync_all()?;
        drop(to);
        fs::rename(&tmp, dst)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Creates `dir` and any missing parents so that only their owner can open them, where the system has such a thing
/// (Unix: mode 0700, as the XDG base-directory specification asks). The library, history and settings in it say what the
/// person listens to; with the folder at the usual 0755 on a shared Linux machine, anyone logged in could read them.
/// A folder that already exists is left exactly as it is, so nobody's own choice of permissions is changed. Windows keeps
/// a profile folder private by default, so there this is `create_dir_all`.
pub fn create_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh empty folder under the system temp dir, removed on drop.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "pyxee-datadir-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn path(&self, rel: &str) -> PathBuf {
            self.0.join(rel)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write(dir: &Path, name: &str, body: &str) {
        let file = dir.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, body).unwrap();
    }
    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn the_ytdlp_cache_follows_a_portable_folder_and_otherwise_uses_the_system_cache() {
        let data = Path::new("app").join("data");
        let portable = portable_cache_dir(&data).unwrap();
        let cache = Path::new("profile").join("cache");
        assert_eq!(
            portable,
            Path::new("app").join("cache"),
            "beside the program, next to data and not inside it"
        );
        assert_eq!(
            ytdlp_cache_dir(Some(&portable), Some(&cache)),
            Some(portable.join(YTDLP_CACHE))
        );
        assert_eq!(
            ytdlp_cache_dir(None, Some(&cache)),
            Some(cache.join(YTDLP_CACHE))
        );
        assert_eq!(ytdlp_cache_dir(None, None), None);
        assert!(!portable.starts_with(&data), "not in the data folder");
        assert_eq!(portable_cache_dir(Path::new("")), None);
        assert_ne!(YTDLP_CACHE, AUDIO_CACHE, "they must not share a folder");
    }

    #[test]
    fn kept_lyrics_sit_beside_the_kept_songs_in_a_folder_of_their_own() {
        let data = Path::new("app").join("data");
        let cache = Path::new("profile").join("cache");
        assert_eq!(
            lyrics_cache_dir(Some(&data), Some(&cache)),
            Some(data.join(LYRICS_CACHE))
        );
        assert_eq!(
            lyrics_cache_dir(None, Some(&cache)),
            Some(cache.join(LYRICS_CACHE))
        );
        assert_eq!(lyrics_cache_dir(None, None), None);
        assert_ne!(LYRICS_CACHE, AUDIO_CACHE, "they must not share a folder");
        assert_eq!(
            analysis_dir(None, Some(Path::new("c"))),
            Some(Path::new("c").join(ANALYSIS))
        );
        assert_eq!(analysis_dir(None, None), None);
    }

    #[test]
    fn kept_songs_follow_a_portable_folder_and_otherwise_use_the_system_cache() {
        let data = Path::new("app").join("data");
        let cache = Path::new("profile").join("cache");
        assert_eq!(
            audio_cache_dir(Some(&data), Some(&cache)),
            Some(data.join(AUDIO_CACHE)),
            "a portable copy keeps them with its other files"
        );
        assert_eq!(
            audio_cache_dir(None, Some(&cache)),
            Some(cache.join(AUDIO_CACHE))
        );
        assert_eq!(
            audio_cache_dir(Some(&data), None),
            Some(data.join(AUDIO_CACHE))
        );
        assert_eq!(audio_cache_dir(None, None), None);
    }

    #[test]
    fn a_portable_web_view_keeps_its_files_with_the_copy_unless_it_runs_from_a_share() {
        let data = Path::new("stick").join("Pyxee").join(PORTABLE_DATA);
        assert_eq!(webview_dir(Some(&data)), Some(data.join(PORTABLE_WEBVIEW)));
        assert_eq!(
            webview_dir(Some(Path::new(r"\\server\music\Pyxee\data"))),
            None
        );
        assert_eq!(webview_dir(None), None, "installed: the system's folder");
    }

    #[test]
    fn portable_mode_needs_the_marker_next_to_the_program() {
        let t = Tmp::new();
        assert_eq!(portable_dir(&t.0), None, "no marker: installed mode");
        write(&t.0, "data/library.db", "not a marker");
        assert_eq!(
            portable_dir(&t.0),
            None,
            "a data folder alone does not turn it on"
        );
        write(&t.0, PORTABLE_MARKER, "");
        assert_eq!(portable_dir(&t.0), Some(t.0.join("data")));
        assert_eq!(
            portable_dir(&t.path("missing")),
            None,
            "a folder that does not exist is installed mode"
        );
    }

    fn old_with_everything(t: &Tmp) -> PathBuf {
        let old = t.path("roaming");
        write(&old, "library.db", "LIB");
        write(&old, "library.db-wal", "WAL");
        write(&old, "library.db-shm", "SHM");
        write(&old, "session.json", "SESSION");
        write(&old, "shell.json", "SHELL");
        write(&old, "logs/pyxee.log", "old log");
        old
    }

    #[test]
    fn the_library_and_settings_are_copied_and_the_originals_stay() {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        let new = t.path("local");
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(r.dir.as_deref(), Some(new.as_path()));
        for (n, body) in [
            ("library.db", "LIB"),
            ("library.db-wal", "WAL"),
            ("library.db-shm", "SHM"),
            ("session.json", "SESSION"),
            ("shell.json", "SHELL"),
        ] {
            assert_eq!(read(&new, n).as_deref(), Some(body), "{n} copied");
            assert_eq!(read(&old, n).as_deref(), Some(body), "{n} original kept");
        }
        // Logs are not worth moving; no temporary file is left behind.
        assert!(!new.join("logs").exists());
        assert!(
            names(&new).iter().all(|n| {
                !std::path::Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("tmp"))
            }),
            "{:?}",
            names(&new)
        );
        assert!(
            r.notes.iter().any(|n| !n.warn && n.text.contains("moved")),
            "{:?}",
            r.notes
        );
        assert!(r.notes.iter().all(|n| !n.warn));
    }

    #[test]
    fn a_library_already_in_the_new_folder_is_never_overwritten_and_the_old_one_is_not_read_again()
    {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        let new = t.path("local");
        write(&new, "library.db", "NEWER");
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(r.dir.as_deref(), Some(new.as_path()));
        assert_eq!(read(&new, "library.db").as_deref(), Some("NEWER"));
        assert_eq!(
            read(&new, "session.json"),
            None,
            "a stale old session must not come back"
        );
        assert_eq!(r.notes, [] as [Note; 0]);
    }

    #[test]
    fn running_it_twice_changes_nothing_the_second_time() {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        let new = t.path("local");
        resolve(Some(&old), Some(&new));
        write(&new, "library.db", "CHANGED SINCE");
        let again = resolve(Some(&old), Some(&new));
        assert_eq!(read(&new, "library.db").as_deref(), Some("CHANGED SINCE"));
        assert_eq!(again.notes, [] as [Note; 0]);
    }

    #[test]
    fn a_fresh_install_just_uses_the_new_folder() {
        let t = Tmp::new();
        let new = t.path("local");
        let r = resolve(Some(&t.path("never-existed")), Some(&new));
        assert_eq!(r.dir.as_deref(), Some(new.as_path()));
        assert_eq!(r.notes, [] as [Note; 0]);
        assert!(
            !new.exists(),
            "nothing is created until the app writes something"
        );
    }

    #[test]
    fn missing_folders_and_identical_folders_are_handled() {
        let t = Tmp::new();
        let a = t.path("a");
        assert_eq!(resolve(Some(&a), None).dir.as_deref(), Some(a.as_path()));
        assert_eq!(resolve(None, Some(&a)).dir.as_deref(), Some(a.as_path()));
        assert_eq!(resolve(None, None).dir, None);
        write(&a, "library.db", "LIB");
        let r = resolve(Some(&a), Some(&a));
        assert_eq!(r.dir.as_deref(), Some(a.as_path()));
        assert_eq!(read(&a, "library.db").as_deref(), Some("LIB"));
        assert_eq!(r.notes, [] as [Note; 0]);
    }

    #[test]
    fn settings_without_a_library_are_still_moved() {
        let t = Tmp::new();
        let old = t.path("roaming");
        write(&old, "shell.json", "SHELL");
        let new = t.path("local");
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(r.dir.as_deref(), Some(new.as_path()));
        assert_eq!(read(&new, "shell.json").as_deref(), Some("SHELL"));
        assert!(!new.join("library.db").exists());
    }

    #[test]
    fn if_the_new_folder_cannot_be_made_the_old_one_keeps_being_used() {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        // A file where the folder should be: create_dir_all must fail.
        let new = t.path("local");
        fs::write(&new, "i am a file").unwrap();
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(
            r.dir.as_deref(),
            Some(old.as_path()),
            "no data loss: stay on the old folder"
        );
        assert_eq!(read(&old, "library.db").as_deref(), Some("LIB"));
        assert!(
            r.notes
                .iter()
                .any(|n| n.warn && n.text.contains("keeping the library")),
            "{:?}",
            r.notes
        );
    }

    #[test]
    fn a_failed_library_copy_leaves_no_stray_side_files_and_keeps_the_old_folder() {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        let new = t.path("local");
        // The database's temporary name is taken by a folder, so copying library.db fails
        // after its -wal and -shm were already copied.
        fs::create_dir_all(new.join("library.db.tmp")).unwrap();
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(r.dir.as_deref(), Some(old.as_path()));
        assert!(!new.join("library.db").exists());
        assert!(
            !new.join("library.db-wal").exists(),
            "a journal without its database must not be left"
        );
        assert!(!new.join("library.db-shm").exists());
        assert!(
            r.notes
                .iter()
                .any(|n| n.warn && n.text.contains("library.db")),
            "{:?}",
            r.notes
        );
        // The next start can simply try again.
        fs::remove_dir_all(new.join("library.db.tmp")).unwrap();
        let retry = resolve(Some(&old), Some(&new));
        assert_eq!(retry.dir.as_deref(), Some(new.as_path()));
        assert_eq!(read(&new, "library.db").as_deref(), Some("LIB"));
    }

    #[test]
    fn a_state_file_that_cannot_be_copied_keeps_the_old_folder_and_the_move_is_retried() {
        let t = Tmp::new();
        let old = old_with_everything(&t);
        let new = t.path("local");
        // shell.json's temporary name is taken by a folder, so that copy fails.
        fs::create_dir_all(new.join("shell.json.tmp")).unwrap();
        let r = resolve(Some(&old), Some(&new));
        assert_eq!(
            r.dir.as_deref(),
            Some(old.as_path()),
            "nothing is left behind"
        );
        assert!(!new.join("library.db").exists(), "no commit marker");
        assert_eq!(
            read(&new, "session.json"),
            None,
            "no stale half of the move"
        );
        assert!(
            r.notes
                .iter()
                .any(|n| n.warn && n.text.contains("shell.json")),
            "{:?}",
            r.notes
        );
        fs::remove_dir_all(new.join("shell.json.tmp")).unwrap();
        let retry = resolve(Some(&old), Some(&new));
        assert_eq!(retry.dir.as_deref(), Some(new.as_path()));
        assert_eq!(read(&new, "shell.json").as_deref(), Some("SHELL"));
        assert_eq!(read(&new, "library.db").as_deref(), Some("LIB"));
    }

    #[cfg(unix)]
    #[test]
    fn a_new_data_folder_is_private_and_an_existing_one_is_left_as_it_is() {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let t = Tmp::new();

        // Everything it has to create (here two levels) is for the owner alone.
        let fresh = t.path("share/pyxee");
        create_private(&fresh).unwrap();
        assert_eq!(mode(&t.path("share")), 0o700);
        assert_eq!(mode(&fresh), 0o700);

        // A folder that is already there keeps whatever permissions it has, and creating it again is no error.
        let existing = t.path("existing");
        fs::DirBuilder::new().mode(0o755).create(&existing).unwrap();
        let before = mode(&existing);
        create_private(&existing).unwrap();
        assert_eq!(mode(&existing), before);
        create_private(&fresh).unwrap();
        assert_eq!(mode(&fresh), 0o700);
    }
}
