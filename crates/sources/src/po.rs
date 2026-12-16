//! Optional desktop provider. CLI v1, <https://codeberg.org/ThetaDev/rustypipe-botguard>
//! No persistent tokens, helper snapshots or logging of identifiers and responses.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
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

/// The most a helper may print; more than this is not a token.
const MAX_OUTPUT: u64 = 4096;
/// How long one helper run may take.
const RUN_LIMIT: Duration = Duration::from_secs(15);

fn stop(child: &mut std::process::Child) -> Option<String> {
    let _ = child.kill();
    let _ = child.wait();
    None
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
    // Read while it runs: a helper that prints more than the pipe holds would otherwise wait for room until the
    // deadline. One byte past the limit is enough to know the answer is too long.
    let Some(stdout) = child.stdout.take() else {
        return stop(&mut child);
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = stdout.take(MAX_OUTPUT + 1).read_to_end(&mut bytes);
        let _ = tx.send(read.map(|_| bytes));
    });
    let deadline = Instant::now() + RUN_LIMIT;
    let mut read = None;
    loop {
        if read.is_none()
            && let Ok(answer) = rx.try_recv()
        {
            match answer {
                Ok(bytes) if bytes.len() as u64 <= MAX_OUTPUT => read = Some(bytes),
                // Too long, or unreadable: not a token, and no reason to wait for the end.
                _ => return stop(&mut child),
            }
        }
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => return stop(&mut child),
        }
    }
    let bytes = match read {
        Some(bytes) => bytes,
        None => rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()?
            .ok()?,
    };
    if bytes.len() as u64 > MAX_OUTPUT {
        return None;
    }
    String::from_utf8(bytes).ok()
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

/// Tokens kept at most; when full, the one that expires soonest makes room.
const MAX_TOKENS: usize = 256;

struct Helper {
    path: PathBuf,
    tokens: Mutex<HashMap<(bool, String), Token>>,
    /// The helper said it speaks this protocol (`--version`): asked once, not before every token.
    speaks_v1: AtomicBool,
}
impl Helper {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            tokens: Mutex::default(),
            speaks_v1: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(bool, String), Token>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn speaks_v1(&self) -> bool {
        if self.speaks_v1.load(Ordering::Relaxed) {
            return true;
        }
        let ok = output(&self.path, &["--version"])
            .is_some_and(|v| v.lines().any(|l| l.trim() == "rustypipe-botguard-api 1"));
        // A failed check is asked again next time: the helper may have been replaced or the PC was busy.
        self.speaks_v1.store(ok, Ordering::Relaxed);
        ok
    }

    fn get(&self, session: bool, id: &str) -> Option<Token> {
        if id.is_empty() || id.len() > 300 || id.contains(char::is_whitespace) {
            return None;
        }
        let key = (session, id.to_string());
        {
            let mut tokens = self.lock();
            let at = now();
            tokens.retain(|_, t| t.valid_until > at);
            if let Some(token) = tokens.get(&key) {
                return Some(token.clone());
            }
        }
        // The helper runs without the cache locked: a caller whose token is kept does not wait behind it.
        if !self.speaks_v1() {
            return None;
        }
        let token = parse(&output(&self.path, &["--no-snapshot", "--", id])?, now())?;
        let mut tokens = self.lock();
        make_room(&mut tokens);
        tokens.insert(key, token.clone());
        Some(token)
    }
}

/// When `tokens` is full, drops the one that expires soonest, so there is room for one more.
fn make_room(tokens: &mut HashMap<(bool, String), Token>) {
    if tokens.len() >= MAX_TOKENS
        && let Some(soonest) = tokens
            .iter()
            .min_by_key(|(_, t)| t.valid_until)
            .map(|(k, _)| k.clone())
    {
        tokens.remove(&soonest);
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
/// Where the helper is installed: the `tools` folder of the app's data folder, where the update screen puts the pinned
/// build after checking it. Nowhere else (not the data folder itself, not PATH): a file planted there would be run.
#[must_use]
pub fn installed(dir: &Path) -> PathBuf {
    dir.join("tools").join(NAME)
}
fn find(dir: &Path) -> Option<PathBuf> {
    Some(installed(dir)).filter(|p| p.is_absolute() && p.is_file())
}
static ACTIVE: OnceLock<Mutex<Option<std::sync::Arc<Helper>>>> = OnceLock::new();
/// Only called by the desktop settings command, which passes `trusted`: whether the installed file is the pinned build.
/// An absent or untrusted file leaves the provider disabled.
#[must_use]
pub fn enable(dir: &Path, on: bool, trusted: impl FnOnce(&Path) -> bool) -> bool {
    let mut slot = ACTIVE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    *slot = on
        .then(|| find(dir))
        .flatten()
        .filter(|path| trusted(path))
        .map(|path| std::sync::Arc::new(Helper::new(path)));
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
        assert!(find(Path::new("relative")).is_none());
        assert!(parse("abc valid_until=99 from_snapshot=false", 99).is_none());
        assert!(parse("abc from_snapshot=false", 5).is_none());
        assert_eq!(
            parse("abc valid_until=99 from_snapshot=false", 98)
                .unwrap()
                .value,
            "abc"
        );
    }
    /// A stand-in helper in a new folder: `body` is the script after its first line. Returns the folder and the file.
    fn stand_in(name: &str, windows: &str, unix: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pyxee-po-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(if cfg!(windows) {
            "helper.cmd"
        } else {
            "helper.sh"
        });
        if cfg!(windows) {
            std::fs::write(&file, format!("@echo off\r\n{windows}\r\n")).unwrap();
        } else {
            std::fs::write(&file, format!("#!/bin/sh\n{unix}\n")).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        (dir, file)
    }

    #[test]
    fn the_helper_is_looked_for_only_in_the_tools_folder() {
        let dir = std::env::temp_dir().join(format!("pyxee-po-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tools")).unwrap();
        // One planted next to the data is never found (nor is PATH looked at: `find` is not given it).
        std::fs::write(dir.join(NAME), b"planted").unwrap();
        assert_eq!(find(&dir), None);
        std::fs::write(installed(&dir), b"installed").unwrap();
        assert_eq!(find(&dir), Some(dir.join("tools").join(NAME)));
        assert!(
            !enable(&dir, true, |_| false),
            "a file that is not the pinned build is not used"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_helper_that_prints_too_much_is_stopped_at_once_instead_of_at_the_deadline() {
        let (dir, file) = stand_in(
            "loud",
            "for /l %%i in (1,1,3000) do echo 0123456789012345678901234567890123456789\r\nping -n 30 127.0.0.1 >nul",
            "i=0; while [ $i -lt 3000 ]; do echo 0123456789012345678901234567890123456789; i=$((i+1)); done; sleep 30",
        );
        let started = Instant::now();
        assert_eq!(output(&file, &[]), None);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_version_is_asked_once_and_a_kept_token_does_not_wait_for_a_running_helper() {
        let (dir, file) = stand_in(
            "busy",
            "if \"%1\"==\"--version\" (echo v>>\"%~dp0versions\" & echo rustypipe-botguard-api 1 & exit /b 0)\r\nif \"%3\"==\"slow\" ping -n 4 127.0.0.1 >nul\r\necho tok%3 valid_until=4102444800 from_snapshot=false",
            "if [ \"$1\" = --version ]; then echo v >> \"$(dirname \"$0\")/versions\"; echo rustypipe-botguard-api 1; exit 0; fi\n[ \"$3\" = slow ] && sleep 3\necho tok$3 valid_until=4102444800 from_snapshot=false",
        );
        let h = std::sync::Arc::new(Helper::new(file));
        assert_eq!(h.content("kept").unwrap().value, "tokkept");
        let slow = {
            let h = std::sync::Arc::clone(&h);
            std::thread::spawn(move || h.content("slow"))
        };
        std::thread::sleep(Duration::from_millis(500));
        let asked = Instant::now();
        assert_eq!(h.content("kept").unwrap().value, "tokkept");
        assert!(
            asked.elapsed() < Duration::from_secs(1),
            "waited {:?} behind the helper",
            asked.elapsed()
        );
        assert_eq!(slow.join().unwrap().unwrap().value, "tokslow");
        let versions = std::fs::read_to_string(dir.join("versions")).unwrap();
        assert_eq!(
            versions.lines().count(),
            1,
            "--version ran {} times",
            versions.lines().count()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_cache_drops_the_token_that_expires_soonest() {
        let mut tokens = HashMap::new();
        for i in 0..MAX_TOKENS {
            tokens.insert(
                (false, format!("v{i}")),
                Token {
                    value: "t".into(),
                    valid_until: 4_102_444_800 - i as u64,
                },
            );
        }
        make_room(&mut tokens);
        assert_eq!(
            tokens.len(),
            MAX_TOKENS - 1,
            "one made room for, not all dropped"
        );
        let last = (false, format!("v{}", MAX_TOKENS - 1));
        assert!(
            !tokens.contains_key(&last),
            "the one that expires soonest went"
        );
        assert!(tokens.contains_key(&(false, "v0".to_string())));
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
        let h = Helper::new(file.clone());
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
