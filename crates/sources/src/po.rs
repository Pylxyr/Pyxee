//! Optional desktop provider. CLI v1, <https://codeberg.org/ThetaDev/rustypipe-botguard>
//! No persistent tokens, helper snapshots or logging of identifiers and responses.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct Token {
    pub value: String,
    pub valid_until: u64,
}
pub trait PoTokenProvider: Send + Sync {
    fn content(&self, video: &str) -> Option<Token>;
    fn session(&self, visitor: &str) -> Option<Token>;
}
#[derive(Default)]
pub struct NoTokens;
impl PoTokenProvider for NoTokens {
    fn content(&self, _: &str) -> Option<Token> {
        None
    }
    fn session(&self, _: &str) -> Option<Token> {
        None
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn output(path: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut s = String::new();
    child
        .stdout
        .take()?
        .take(4097)
        .read_to_string(&mut s)
        .ok()?;
    (s.len() <= 4096).then_some(s)
}

fn parse(s: &str, at: u64) -> Option<Token> {
    let mut parts = s.split_ascii_whitespace();
    let value = parts.next()?;
    if value.is_empty()
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_=+/".contains(&b))
    {
        return None;
    }
    let valid_until = parts.find_map(|m| m.strip_prefix("valid_until=")?.parse::<u64>().ok())?;
    (valid_until > at).then(|| Token {
        value: value.into(),
        valid_until,
    })
}

struct Helper {
    path: PathBuf,
    tokens: Mutex<HashMap<(bool, String), Token>>,
}
impl Helper {
    fn get(&self, session: bool, id: &str) -> Option<Token> {
        if id.is_empty() || id.len() > 300 || id.contains(char::is_whitespace) {
            return None;
        }
        let mut tokens = self.tokens.lock().unwrap_or_else(PoisonError::into_inner);
        let at = now();
        tokens.retain(|_, t| t.valid_until > at);
        let key = (session, id.to_string());
        if let Some(token) = tokens.get(&key) {
            return Some(token.clone());
        }
        if !output(&self.path, &["--version"])?
            .lines()
            .any(|l| l.trim() == "rustypipe-botguard-api 1")
        {
            return None;
        }
        let token = parse(&output(&self.path, &["--no-snapshot", "--", id])?, now())?;
        if tokens.len() >= 256 {
            tokens.clear();
        }
        tokens.insert(key, token.clone());
        Some(token)
    }
}
impl PoTokenProvider for Helper {
    fn content(&self, video: &str) -> Option<Token> {
        self.get(false, video)
    }
    fn session(&self, visitor: &str) -> Option<Token> {
        self.get(true, visitor)
    }
}

pub const NAME: &str = if cfg!(windows) {
    "rustypipe-botguard.exe"
} else {
    "rustypipe-botguard"
};
fn find(dir: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    [dir.join("tools"), dir.to_owned()]
        .into_iter()
        .chain(std::env::split_paths(path))
        .filter(|p| p.is_absolute())
        .map(|p| p.join(NAME))
        .find(|p| p.is_file())
}
static ACTIVE: OnceLock<Mutex<Option<std::sync::Arc<Helper>>>> = OnceLock::new();
/// Only called by the desktop settings command. An absent binary leaves the provider disabled.
#[must_use]
pub fn enable(dir: &Path, on: bool) -> bool {
    let mut slot = ACTIVE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    *slot = on
        .then(|| find(dir, &std::env::var_os("PATH").unwrap_or_default()))
        .flatten()
        .map(|path| {
            std::sync::Arc::new(Helper {
                path,
                tokens: Mutex::default(),
            })
        });
    slot.is_some()
}
pub(crate) fn provider() -> Option<std::sync::Arc<dyn PoTokenProvider>> {
    let p = ACTIVE
        .get()?
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()?;
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_provider_or_expired_value() {
        assert!(NoTokens.content("video").is_none() && NoTokens.session("visitor").is_none());
        assert!(find(Path::new("relative"), std::ffi::OsStr::new("")).is_none());
        assert!(parse("abc valid_until=99 from_snapshot=false", 99).is_none());
        assert!(parse("abc from_snapshot=false", 5).is_none());
        assert_eq!(
            parse("abc valid_until=99 from_snapshot=false", 98)
                .unwrap()
                .value,
            "abc"
        );
    }
    #[test]
    fn fake_executable_separates_scopes_and_caches_until_expiry() {
        let file = std::env::temp_dir().join(format!(
            "pyxee-test-helper-{}{}",
            std::process::id(),
            if cfg!(windows) { ".cmd" } else { ".sh" }
        ));
        let script = if cfg!(windows) {
            "@echo off\r\nif \"%1\"==\"--version\" (echo rustypipe-botguard-api 1) else (echo fake%3 valid_until=4102444800 from_snapshot=false)\r\n"
        } else {
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo rustypipe-botguard-api 1; else echo fake$3 valid_until=4102444800 from_snapshot=false; fi\n"
        };
        std::fs::write(&file, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let h = Helper {
            path: file.clone(),
            tokens: Mutex::default(),
        };
        assert_eq!(h.content("example").unwrap().value, "fakeexample");
        std::fs::remove_file(&file).unwrap();
        assert!(h.content("example").is_some());
        assert!(h.session("example").is_none());
        h.tokens
            .lock()
            .unwrap()
            .values_mut()
            .next()
            .unwrap()
            .valid_until = 0;
        assert!(h.content("example").is_none());
    }
}
