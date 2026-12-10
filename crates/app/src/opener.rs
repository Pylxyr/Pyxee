//! Starts the system's own programs: the file manager for a folder, the default browser for an address. On Android
//! the browser is asked for through an intent (`shell::android::open_url`); there is no file manager to show a folder.

#[cfg(desktop)]
use std::process::{Command, Stdio};

/// What the "Open release page" button opens. A fixed address, so the page can never ask for another one.
#[cfg(desktop)]
pub const RELEASES_URL: &str = "https://github.com/Pylxyr/Pyxee/releases/latest";

/// Starts the program without waiting for it, and reaps it when it ends: a child that is never waited for stays in the
/// process table as a zombie until Pyxee quits (`xdg-open` ends within moments, so every use would leave one).
/// Its output is dropped so a chatty `xdg-open` cannot write into the terminal Pyxee was started from.
#[cfg(desktop)]
pub fn spawn_reaped(mut command: Command) -> std::io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens the folder in the system file manager.
#[cfg(desktop)]
pub fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut command = Command::new(program);
    command.arg(dir);
    // Explorer reports failure even when it opened the folder, so only a failure to start counts.
    spawn_reaped(command)
        .map_err(|e| format!("could not open {} with {program}: {e}", dir.display()))
}

/// Opens the address in the default browser. On Windows that is the shell's own address handler, started directly
/// (no `cmd`, so the `&` in the address is safe); `explorer <address>` can open a File Explorer window instead.
///
/// Only a plain `https://` address is opened: the handlers also run programs and open files and network paths, so
/// nothing else may reach them, whoever made the address.
#[cfg(desktop)]
pub fn open_url(url: &str) -> Result<(), String> {
    if !is_web_address(url) {
        return Err("Pyxee only opens web addresses.".into());
    }
    let mut command = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    command.arg(url);
    spawn_reaped(command).map_err(|e| format!("could not start the browser: {e}"))
}

/// Opens the address in the browser the listener chose on the phone.
#[cfg(mobile)]
pub fn open_url(url: &str) -> Result<(), String> {
    if !is_web_address(url) {
        return Err("Pyxee only opens web addresses.".into());
    }
    crate::shell::android::open_url(url)
}

/// Whether `url` is a plain `https://` address: a host made of letters, digits, `.` and `-`, and no spaces, quotes or
/// control characters anywhere that a shell or handler could read as something more.
fn is_web_address(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    url.len() <= 4096
        && !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && url.chars().all(|c| {
            c.is_ascii_graphic()
                && !matches!(c, '"' | '\\' | '<' | '>' | '`' | '^' | '|' | '{' | '}')
        })
}

#[cfg(test)]
mod tests {
    use super::is_web_address;

    #[test]
    fn only_plain_web_addresses_are_opened() {
        assert!(is_web_address(
            "https://github.com/Pylxyr/Pyxee/releases/latest"
        ));
        assert!(is_web_address(
            "https://www.last.fm/api/auth/?api_key=abc&token=a%20b"
        ));
        assert!(is_web_address(
            "https://accounts.spotify.com/authorize?client_id=x&redirect_uri=http%3A%2F%2F127.0.0.1%3A1%2Fcb"
        ));
        for bad in [
            "http://example.com",
            "file:///C:/Windows/System32/calc.exe",
            "C:\\Windows\\System32\\calc.exe",
            "\\\\host\\share\\x.exe",
            "javascript:alert(1)",
            "https://",
            "https://user@host.com/",
            "https://host.com/a b",
            "https://host.com/\"x",
            "https://host.com/\n",
            "--help",
        ] {
            assert!(!is_web_address(bad), "{bad}");
        }
    }
}
