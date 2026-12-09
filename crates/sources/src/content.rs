//! Files that are not paths: Android hands out the songs of its media store and the documents its picker returns as
//! `content://` addresses, which only the system can open. A `file:` key holds one as its "path"
//! (`file:content://media/external/audio/media/42`), so the queue, the library, the playlists and the history keep them
//! like any other song on the device; whatever reads the file goes through [`open`], which hands a `content://`
//! address to the opener the app registered ([`set_opener`]: on Android, `ContentResolver.openFileDescriptor`) and a
//! path to the file system. Where no opener is registered (the desktop), a `content://` address cannot be opened, and
//! says so.

use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

/// The scheme of the addresses this module opens.
pub const SCHEME: &str = "content://";

/// What a file is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    /// Writing from the start, replacing what was there (a playlist exported to a document the listener chose).
    Write,
}

/// Opens a `content://` address: the whole address, and what for.
pub type Opener = dyn Fn(&str, Access) -> io::Result<File> + Send + Sync;

static OPENER: OnceLock<Box<Opener>> = OnceLock::new();

/// Registers the system's opener of `content://` addresses, once per process. `false` when one was registered already
/// (it is kept).
pub fn set_opener(opener: Box<Opener>) -> bool {
    OPENER.set(opener).is_ok()
}

/// Whether `path` is a `content://` address rather than a path.
#[must_use]
pub fn is_content(path: &Path) -> bool {
    path.to_str().is_some_and(|p| p.starts_with(SCHEME))
}

fn through_opener(path: &Path, access: Access) -> io::Result<File> {
    through(OPENER.get().map(AsRef::as_ref), path, access)
}

fn through(opener: Option<&Opener>, path: &Path, access: Access) -> io::Result<File> {
    let address = path.to_str().unwrap_or_default();
    match opener {
        Some(opener) => opener(address, access),
        None => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a content:// address can only be opened on Android",
        )),
    }
}

/// Opens `path` for reading: a file on disk, or a `content://` address through the system.
pub fn open(path: &Path) -> io::Result<File> {
    if is_content(path) {
        through_opener(path, Access::Read)
    } else {
        File::open(path)
    }
}

/// Opens `path` for writing from the start (made if needed, emptied if not).
pub fn create(path: &Path) -> io::Result<File> {
    if is_content(path) {
        through_opener(path, Access::Write)
    } else {
        File::create(path)
    }
}

/// The modified time (seconds since 1970, 0 when unknown) and size of `path`. A `content://` address is opened and
/// asked (`fstat`): a document provider may not report a time, but always the size.
pub fn stamp(path: &Path) -> io::Result<(u64, u64)> {
    let meta = if is_content(path) {
        open(path)?.metadata()?
    } else {
        std::fs::metadata(path)?
    };
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Ok((modified, meta.len()))
}

/// Whether `path` can be opened as a file now.
#[must_use]
pub fn is_openable(path: &Path) -> bool {
    stamp(path).is_ok()
}

#[cfg(test)]
pub(crate) mod testing {
    //! One opener for the whole test process: `content://test/<name>` is the file `<name>` in a folder of its own, and
    //! `content://test/denied/...` is refused like a document whose permission was taken back.
    use super::{Access, File, OPENER, io};
    use std::path::PathBuf;

    pub fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pyxee-content-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        OPENER.get_or_init(|| {
            Box::new(|address: &str, access: Access| {
                let name = address
                    .strip_prefix("content://test/")
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such provider"))?;
                if name.starts_with("denied/") {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "permission taken back",
                    ));
                }
                let path = std::env::temp_dir()
                    .join(format!("pyxee-content-{}", std::process::id()))
                    .join(name);
                match access {
                    Access::Read => File::open(path),
                    Access::Write => File::create(path),
                }
            })
        });
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn content_addresses_go_through_the_opener_and_paths_do_not() {
        let dir = testing::folder();
        std::fs::write(dir.join("a.ogg"), b"song").unwrap();
        let mut text = String::new();
        open(Path::new("content://test/a.ogg"))
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "song");
        assert_eq!(stamp(Path::new("content://test/a.ogg")).unwrap().1, 4);
        assert!(is_openable(Path::new("content://test/a.ogg")));
        // A plain path is the file system's, whatever opener is registered.
        assert!(open(&dir.join("a.ogg")).is_ok());
        assert!(is_content(Path::new(
            "content://media/external/audio/media/1"
        )));
        assert!(!is_content(&dir.join("a.ogg")));
        assert!(!is_content(Path::new("contents://x")));
    }

    #[test]
    fn a_document_can_be_written_through_the_opener() {
        let dir = testing::folder();
        create(Path::new("content://test/list.json"))
            .unwrap()
            .write_all(b"{}")
            .unwrap();
        assert_eq!(std::fs::read(dir.join("list.json")).unwrap(), b"{}");
    }

    #[test]
    fn a_gone_or_refused_document_says_so() {
        testing::folder();
        let gone = open(Path::new("content://test/missing.mp3")).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        let refused = open(Path::new("content://test/denied/a.mp3")).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert!(!is_openable(Path::new("content://test/denied/a.mp3")));
        assert!(stamp(Path::new("content://test/missing.mp3")).is_err());
    }

    #[test]
    fn without_an_opener_a_content_address_cannot_be_opened() {
        let e = through(
            None,
            Path::new("content://media/external/audio/media/1"),
            Access::Read,
        )
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn a_second_opener_is_refused() {
        testing::folder();
        assert!(!set_opener(Box::new(|_, _| {
            Err(io::Error::other("never used"))
        })));
    }
}
