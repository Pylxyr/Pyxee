//! Secrets kept in the Windows Credential Manager (a generic credential of the current user, which Windows keeps
//! encrypted), not in a file anyone could read: the Last.fm session key and the Spotify sign-in. Each has its own
//! `target` name. On Linux the desktop keyring stands in for it (see below). Elsewhere there is no vault: `store` says
//! so and the caller decides what to do instead.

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

/// Linux: the desktop's keyring (the Secret Service: GNOME Keyring, `KWallet`), through `secret-tool` from libsecret,
/// which keeps the secret encrypted with the login. Without it there is no vault, as before: the key stays in the
/// settings file, which only its owner can read. The secret goes through a pipe, never the command line, and a keyring
/// that does not answer (a locked one waiting for a password) is given up on after a while. The tests never reach the
/// real keyring.
#[cfg(all(target_os = "linux", not(test)))]
mod imp {
    use std::io::{Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(20);

    fn run(args: &[&str], input: Option<&str>) -> Result<String, String> {
        let mut child = Command::new("secret-tool")
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("there is no keyring on this system ({e})"))?;
        if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
            pipe.write_all(text.as_bytes())
                .map_err(|e| format!("the keyring did not take the key ({e})"))?;
        }
        let status = wait(&mut child)?;
        let mut out = String::new();
        if let Some(mut pipe) = child.stdout.take() {
            let _ = pipe.read_to_string(&mut out);
        }
        if status.success() {
            Ok(out)
        } else {
            Err("the keyring refused".into())
        }
    }

    fn wait(child: &mut Child) -> Result<std::process::ExitStatus, String> {
        let deadline = Instant::now() + WAIT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("the keyring did not answer".into());
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    pub fn store(target: &str, key: &str) -> Result<(), String> {
        run(
            &[
                "store",
                "--label",
                target,
                "application",
                "pyxee",
                "target",
                target,
            ],
            Some(key),
        )
        .map(drop)
    }

    pub fn load(target: &str) -> Option<String> {
        run(&["lookup", "application", "pyxee", "target", target], None)
            .ok()
            .filter(|k| !k.is_empty())
    }

    pub fn forget(target: &str) -> Result<(), String> {
        // Nothing stored is not a failure: `clear` then says nothing and succeeds; without the tool there is nothing.
        match run(&["clear", "application", "pyxee", "target", target], None) {
            Err(e) if e.starts_with("there is no keyring") => Ok(()),
            other => other.map(drop),
        }
    }
}

#[cfg(not(any(windows, all(target_os = "linux", not(test)))))]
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
