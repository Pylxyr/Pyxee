//! Asking the listener for a file: the system's file dialogs on the desktop, the system's document picker on Android.
//! What comes back is a path, or on Android a `content://` address held in a `PathBuf` (`pyxee_sources::content` opens
//! both), with the name the listener sees.

use std::path::PathBuf;
use tauri::AppHandle;

/// A file the listener chose.
#[derive(Debug, Clone)]
pub struct Picked {
    pub path: PathBuf,
    /// The file's name as the listener knows it (a `content://` address has none of its own).
    pub name: String,
}

/// What may be chosen: the desktop filters by extension, Android by media type.
pub struct Filter {
    #[cfg_attr(
        mobile,
        expect(dead_code, reason = "Android's picker shows no filter name")
    )]
    pub name: &'static str,
    #[cfg_attr(
        mobile,
        expect(dead_code, reason = "Android's picker filters by media type")
    )]
    pub extensions: &'static [&'static str],
    #[cfg_attr(
        desktop,
        expect(dead_code, reason = "the desktop's dialogs filter by extension")
    )]
    pub mime_types: &'static [&'static str],
}

#[cfg(desktop)]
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

#[cfg(mobile)]
mod imp {
    use super::{Filter, Picked};
    use crate::shell::android::{self, Document};
    use std::path::PathBuf;
    use tauri::AppHandle;

    fn picked(d: Document) -> Picked {
        Picked {
            name: d.name.unwrap_or_else(|| "the file".to_string()),
            path: PathBuf::from(d.uri),
        }
    }

    pub async fn open(
        _app: &AppHandle,
        _title: &'static str,
        filter: &'static Filter,
        persist: bool,
    ) -> Result<Option<Picked>, String> {
        let docs = android::pick_documents(filter.mime_types, false, persist).await?;
        Ok(docs.into_iter().next().map(picked))
    }

    pub async fn open_many(filter: &'static Filter) -> Result<Vec<Picked>, String> {
        let docs = android::pick_documents(filter.mime_types, true, true).await?;
        Ok(docs.into_iter().map(picked).collect())
    }

    pub async fn save(
        _app: &AppHandle,
        _title: &'static str,
        file_name: String,
        filter: &'static Filter,
    ) -> Result<Option<Picked>, String> {
        let mime = filter
            .mime_types
            .first()
            .copied()
            .unwrap_or("application/octet-stream");
        Ok(android::create_document(&file_name, mime)
            .await?
            .map(picked))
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

/// Asks for any number of files, kept readable after a restart (songs added to the library on Android).
#[cfg(mobile)]
pub async fn open_many(filter: &'static Filter) -> Result<Vec<Picked>, String> {
    imp::open_many(filter).await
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
