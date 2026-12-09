//! The video behind Now Playing, from a file on this PC the listener chose (Settings > Layout). The window plays it from a
//! `pyxeevideo` address, answered here in byte ranges so it can seek and loop. Only the one chosen file is ever opened:
//! the address carries no path (only a version, so a new choice is a new address), the choice is made in the system's
//! file dialog, and it is kept in the data folder as one line so it is there again after a restart.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
#[cfg(desktop)]
use tauri::AppHandle;
use tauri::State;
use tauri::http::{Response, StatusCode, header};
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;
use ts_rs::TS;

use crate::state::AppState;

pub const VIDEO_SCHEME: &str = "pyxeevideo";
/// Where the choice is kept, in the data folder.
const CHOICE_FILE: &str = "backdrop-video.txt";
/// The kinds of video the window's engine (`WebView2`, `WebKit`) plays without extra codecs.
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "webm"];
/// The most one answer carries; the window asks for the next part as it plays.
const CHUNK_MAX: u64 = 4 << 20;

static CHOSEN: Mutex<Option<PathBuf>> = Mutex::new(None);

fn chosen() -> Option<PathBuf> {
    CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn set_chosen(path: Option<PathBuf>) {
    *CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = path;
}

/// The chosen video as the window sees it: its file name and the address it plays from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BackdropVideoDto {
    pub name: String,
    pub url: String,
}

/// Whether `path` is a video the window can play (by its extension).
#[must_use]
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn mime_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("webm") => "video/webm",
        _ => "video/mp4",
    }
}

/// The address for `path`: no path in it, only a version taken from the file's size and modified time.
fn url_for(path: &Path) -> String {
    let meta = std::fs::metadata(path).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let version = format!("{:x}-{:x}", meta.map_or(0, |m| m.len()), modified);
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{VIDEO_SCHEME}.localhost/video?v={version}")
    } else {
        format!("{VIDEO_SCHEME}://localhost/video?v={version}")
    }
}

fn dto_for(path: &Path) -> BackdropVideoDto {
    BackdropVideoDto {
        name: path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        url: url_for(path),
    }
}

/// The bytes `start..=end` a `Range` header asks for, in a file of `len` bytes; at most `CHUNK_MAX` of them. No header
/// is read as "from the start". `None`: a range the file cannot answer.
#[must_use]
pub fn range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let (start, end) = match header {
        None => (0, len - 1),
        Some(h) => {
            let spec = h.trim().strip_prefix("bytes=")?;
            // One range only; a list is answered with its first.
            let spec = spec.split(',').next()?.trim();
            let (a, b) = spec.split_once('-')?;
            match (a.trim(), b.trim()) {
                ("", "") => return None,
                // The last `b` bytes.
                ("", b) => {
                    let n: u64 = b.parse().ok()?;
                    (len.saturating_sub(n), len - 1)
                }
                (a, "") => (a.parse().ok()?, len - 1),
                (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(len - 1)),
            }
        }
    };
    if start > end || start >= len {
        return None;
    }
    Some((start, end.min(start + CHUNK_MAX - 1)))
}

/// The answer to a request with `Range` header `range_header`, for the chosen file `path`.
pub fn answer(path: Option<&Path>, range_header: Option<&str>) -> Response<Vec<u8>> {
    let built = (|| {
        let Some(path) = path.filter(|p| is_video(p)) else {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new());
        };
        let Ok(mut file) = std::fs::File::open(path) else {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new());
        };
        let len = file.metadata().map_or(0, |m| m.len());
        let Some((start, end)) = range(range_header, len) else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Vec::new());
        };
        let mut body = Vec::new();
        let read = file
            .seek(SeekFrom::Start(start))
            .and_then(|_| (&mut file).take(end - start + 1).read_to_end(&mut body));
        if read.is_err() {
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Vec::new());
        }
        Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, mime_of(path))
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
            .header(header::CONTENT_LENGTH, body.len().to_string())
            .header(header::CACHE_CONTROL, "no-store")
            .body(body)
    })();
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

/// Registers the scheme on the app: each request is answered on a worker thread.
pub fn register<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.register_asynchronous_uri_scheme_protocol(VIDEO_SCHEME, |_ctx, request, responder| {
        let range_header = request
            .headers()
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        std::thread::spawn(move || {
            responder.respond(answer(chosen().as_deref(), range_header.as_deref()));
        });
    })
}

fn choice_file(state: &AppState) -> Option<PathBuf> {
    state
        .session_path
        .as_deref()
        .and_then(Path::parent)
        .map(|d| d.join(CHOICE_FILE))
}

/// Reads back the choice kept in the data folder, at start. A file that has gone or is no video is forgotten.
pub fn load(data_dir: Option<&Path>) {
    let path = data_dir
        .and_then(|d| std::fs::read_to_string(d.join(CHOICE_FILE)).ok())
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| is_video(p) && p.is_file());
    set_chosen(path);
}

/// The chosen video, if there is one.
#[tauri::command]
pub fn backdrop_video_get() -> Option<BackdropVideoDto> {
    chosen().filter(|p| p.is_file()).map(|p| dto_for(&p))
}

/// Asks for a video file in the system's dialog and makes it the one behind Now Playing. `None` when the dialog was
/// closed without a choice.
#[cfg(desktop)]
#[tauri::command]
pub async fn backdrop_video_pick(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<BackdropVideoDto>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a video for behind Now Playing")
            .add_filter("Video", VIDEO_EXTENSIONS)
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    if !is_video(&path) || !path.is_file() {
        return Err("Choose an MP4 or WebM video on this PC.".into());
    }
    if let Some(file) = choice_file(&state) {
        pyxee_shell::atomic::write(&file, path.display().to_string().as_bytes())
            .map_err(|e| format!("Could not remember the video: {e}"))?;
    }
    set_chosen(Some(path.clone()));
    Ok(Some(dto_for(&path)))
}

/// Forgets the chosen video.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // Tauri hands commands their state by value.
pub fn backdrop_video_clear(state: State<'_, AppState>) -> Result<(), String> {
    set_chosen(None);
    if let Some(file) = choice_file(&state) {
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not forget the video: {e}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_read_as_the_window_asks_and_capped() {
        assert_eq!(range(None, 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=0-"), 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=2-5"), 10), Some((2, 5)));
        assert_eq!(range(Some("bytes=8-99"), 10), Some((8, 9)));
        assert_eq!(range(Some("bytes=-3"), 10), Some((7, 9)));
        assert_eq!(range(Some("bytes=10-"), 10), None);
        assert_eq!(range(Some("bytes=5-2"), 10), None);
        assert_eq!(range(Some("items=0-1"), 10), None);
        assert_eq!(range(Some("bytes=0-"), 0), None);
        let big = CHUNK_MAX * 3;
        assert_eq!(range(Some("bytes=0-"), big), Some((0, CHUNK_MAX - 1)));
    }

    #[test]
    fn only_the_chosen_video_is_answered_in_parts() {
        let dir = std::env::temp_dir().join(format!("pyxee-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("loop.webm");
        std::fs::write(&video, b"0123456789").unwrap();

        let part = answer(Some(&video), Some("bytes=2-4"));
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(part.body(), b"234");
        assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 2-4/10");
        assert_eq!(part.headers()[header::CONTENT_TYPE], "video/webm");

        assert_eq!(
            answer(Some(&video), Some("bytes=20-")).status(),
            StatusCode::RANGE_NOT_SATISFIABLE
        );
        assert_eq!(answer(None, None).status(), StatusCode::NOT_FOUND);
        // Something that is not a video is never read, even if it were chosen somehow.
        let text = dir.join("notes.txt");
        std::fs::write(&text, b"secret").unwrap();
        assert_eq!(answer(Some(&text), None).status(), StatusCode::NOT_FOUND);

        // The choice is kept in the data folder and read back; one that is gone is forgotten.
        std::fs::write(dir.join(CHOICE_FILE), video.display().to_string()).unwrap();
        load(Some(&dir));
        assert_eq!(chosen(), Some(video.clone()));
        let shown = backdrop_video_get().unwrap();
        assert_eq!(shown.name, "loop.webm");
        assert!(shown.url.contains("pyxeevideo") && !shown.url.contains("loop"));
        std::fs::remove_file(&video).unwrap();
        load(Some(&dir));
        assert_eq!(chosen(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
