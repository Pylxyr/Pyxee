//! Asking the listener for a file through the system's file dialogs. What comes back is a path, with the name the
//! listener sees.

use std::path::PathBuf;
use tauri::AppHandle;

/// A file the listener chose.
#[derive(Debug, Clone)]
pub struct Picked {
    pub path: PathBuf,
    /// The file's name as the listener knows it (a `content://` address has none of its own).
    pub name: String,
}

/// What may be chosen, by extension.
pub struct Filter {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

mod imp {
    use super::{Filter, Picked};
    use tauri::AppHandle;
    use tauri_plugin_dialog::DialogExt;

    fn picked(path: tauri_plugin_dialog::FilePath) -> Result<Picked, String> {
        let path = path.into_path().map_err(|e| e.to_string())?;
        let name = path.file_name().map_or_else(
            || "the file".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        Ok(Picked { path, name })
    }

    pub async fn open(
        app: &AppHandle,
        title: &'static str,
        filter: &'static Filter,
        _persist: bool,
    ) -> Result<Option<Picked>, String> {
        let asker = app.clone();
        let chosen = tauri::async_runtime::spawn_blocking(move || {
            asker
                .dialog()
                .file()
                .set_title(title)
                .add_filter(filter.name, filter.extensions)
                .blocking_pick_file()
        })
        .await
        .map_err(|e| e.to_string())?;
        chosen.map(picked).transpose()
    }

    pub async fn save(
        app: &AppHandle,
        title: &'static str,
        file_name: String,
        filter: &'static Filter,
    ) -> Result<Option<Picked>, String> {
        let asker = app.clone();
        let chosen = tauri::async_runtime::spawn_blocking(move || {
            asker
                .dialog()
                .file()
                .set_title(title)
                .set_file_name(file_name)
                .add_filter(filter.name, filter.extensions)
                .blocking_save_file()
        })
        .await
        .map_err(|e| e.to_string())?;
        chosen.map(picked).transpose()
    }
}

/// Asks for one file. `persist`: the app will read it again after a restart (Android keeps the permission then).
/// `None` when the listener closed the picker.
pub async fn open(
    app: &AppHandle,
    title: &'static str,
    filter: &'static Filter,
    persist: bool,
) -> Result<Option<Picked>, String> {
    imp::open(app, title, filter, persist).await
}

/// Asks where to save a file offered as `file_name`. `None` when the listener closed the picker.
pub async fn save(
    app: &AppHandle,
    title: &'static str,
    file_name: String,
    filter: &'static Filter,
) -> Result<Option<Picked>, String> {
    imp::save(app, title, file_name, filter).await
}
