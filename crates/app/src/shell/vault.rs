//! Secrets kept in the Windows Credential Manager (a generic credential of the current user, which Windows keeps
//! encrypted), not in a file anyone could read: the Last.fm session key and the Spotify sign-in. Each has its own
//! `target` name. Without Windows there is no vault: `store` says so and the caller decides what to do instead.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    /// `FILETIME`.
    #[repr(C)]
    #[allow(dead_code)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    /// `CREDENTIALW` of the Win32 API (fields the system reads are only written here).
    #[repr(C)]
    #[allow(dead_code)]
    struct Credential {
        flags: u32,
        kind: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        blob_size: u32,
        blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            credential: *mut *mut Credential,
        ) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Saves the key, replacing the one that was there.
    pub fn store(target: &str, key: &str) -> Result<(), String> {
        let mut target = wide(target);
        let mut user = wide("Pyxee");
        let mut blob = key.as_bytes().to_vec();
        let blob_size = u32::try_from(blob.len()).map_err(|_| "the key is too long".to_string())?;
        let credential = Credential {
            flags: 0,
            kind: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: ptr::null_mut(),
            last_written: FileTime { low: 0, high: 0 },
            blob_size,
            blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        // SAFETY: `credential` matches CREDENTIALW and points at buffers that live until the call returns; the
        // system copies what it needs.
        let ok = unsafe { CredWriteW(&raw const credential, 0) };
        if ok != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }

    /// The saved key, if there is one.
    pub fn load(target: &str) -> Option<String> {
        let target = wide(target);
        let mut found: *mut Credential = ptr::null_mut();
        // SAFETY: `target` is NUL-terminated and `found` is a valid place for the pointer the system hands back.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut found) };
        if ok == 0 || found.is_null() {
            return None;
        }
        // SAFETY: on success `found` points at a credential whose blob is `blob_size` bytes; it is copied out and
        // the system's buffer is released exactly once.
        let key = unsafe {
            let c = &*found;
            let key = if c.blob.is_null() {
                None
            } else {
                let bytes = std::slice::from_raw_parts(c.blob, c.blob_size as usize);
                Some(String::from_utf8_lossy(bytes).into_owned())
            };
            CredFree(found.cast());
            key
        };
        key.filter(|k| !k.is_empty())
    }

    /// Forgets the key (nothing happens when there is none).
    pub fn forget(target: &str) -> Result<(), String> {
        let target = wide(target);
        // SAFETY: `target` is NUL-terminated.
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(1168) {
                // ERROR_NOT_FOUND
                return Err(format!(
                    "Could not delete the saved sign-in from Credential Manager: {e}"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn store(_target: &str, _key: &str) -> Result<(), String> {
        Err("there is no credential store on this system".into())
    }
    pub fn load(_target: &str) -> Option<String> {
        None
    }
    #[allow(clippy::unnecessary_wraps)] // the same signature as on Windows, where deleting can fail
    pub fn forget(_target: &str) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{forget, load, store};
