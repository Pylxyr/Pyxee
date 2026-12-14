//! Decisions for the in-app updaters: is a release newer, which release file is the installer, does a download match
//! its published SHA-256, and how a verified program replaces the old one. No network and no Tauri here; the app
//! downloads, this module judges and writes, so all of it is tested on any OS.
//!
//! Nothing is installed until it has been checked: the checksum must match, the file must be a Windows program, and
//! (for yt-dlp) the new program must run and answer `--version`. A failure at any step leaves the working program
//! exactly as it was.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("{0} is not listed in the published checksums, so it was not installed.")]
    NotListed(String),
    #[error(
        "The download does not match its published checksum (expected {expected}, got {got}). It is corrupt or is not the file the release lists; nothing was installed."
    )]
    ChecksumMismatch { expected: String, got: String },
    #[error("The download is not a Windows program; nothing was installed.")]
    NotAnExecutable,
    #[error("The new program did not start ({0}); the old one is still in place.")]
    ProbeFailed(String),
    #[error("Could not write the update: {0}")]
    Io(String),
    #[error("The release information could not be read: {0}")]
    BadRelease(String),
    #[error("{name} is not the installer of version {version}; nothing was installed.")]
    WrongVersion { name: String, version: String },
    #[error(
        "This copy of Pyxee is signed by {expected}, but the installer is not validly signed ({found}); nothing was installed."
    )]
    InstallerNotSigned { expected: String, found: String },
    #[error(
        "This copy of Pyxee is signed by {expected}, but the installer is signed by {got}; nothing was installed."
    )]
    PublisherMismatch { expected: String, got: String },
    #[error("The installer's signature could not be checked ({0}); nothing was installed.")]
    SignatureCheck(String),
    #[error(
        "This release has no signature for its checksum list, and this copy of Pyxee only installs signed releases; nothing was installed."
    )]
    SumsNotSigned,
    #[error(
        "The signature of the release's checksum list is not valid for this copy of Pyxee; nothing was installed."
    )]
    SumsSignatureInvalid,
}

// ------------------------------------------------------------------ versions

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// `rc1`, `beta.2`... Empty for a stable release.
    pub pre: Vec<String>,
}

impl Version {
    /// Reads `1.2.3`, `v1.2.3`, `1.2.3-rc1`. Anything else (including build metadata after `+`, which is ignored) is `None`.
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim().trim_start_matches(['v', 'V']);
        let t = t.split('+').next()?;
        let (nums, pre) = match t.split_once('-') {
            Some((n, p)) => (n, Some(p)),
            None => (t, None),
        };
        let mut it = nums.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next()?.parse().ok()?;
        let patch = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        let pre: Vec<String> = pre.map_or_default(|p| p.split('.').map(str::to_string).collect());
        if pre.iter().any(String::is_empty) {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }

    #[must_use]
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(o.major, o.minor, o.patch))
            .then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater, // 1.0.0 is newer than 1.0.0-rc1
                (false, true) => Ordering::Less,
                (false, false) => cmp_pre(&self.pre, &o.pre),
            })
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Semver's rule for pre-release parts: numbers compare as numbers and sort below words; a longer list wins a tie.
fn cmp_pre(a: &[String], b: &[String]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(n), Ok(m)) => n.cmp(&m),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            // `rc2` before `rc10`: split a trailing number off so it compares as a number (plain semver would not).
            (Err(_), Err(_)) => {
                let (px, nx) = split_number(x);
                let (py, ny) = split_number(y);
                px.cmp(py).then(nx.cmp(&ny)).then_with(|| x.cmp(y))
            }
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

/// `"rc10"` -> (`"rc"`, 10); an identifier without trailing digits has the number 0.
fn split_number(id: &str) -> (&str, u64) {
    let cut = id.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    (&id[..cut], id[cut..].parse().unwrap_or(0))
}

/// True only when both parse and `latest` is strictly newer: an unreadable version never offers an update.
#[must_use]
pub fn is_newer(current: &str, latest: &str) -> bool {
    matches!((Version::parse(current), Version::parse(latest)), (Some(c), Some(l)) if l > c)
}

// ------------------------------------------------------------------ releases

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    pub page_url: String,
    /// The release description (Markdown), shown as the changelog. Empty when the release has none.
    pub notes: String,
    pub installer: Option<Asset>,
    pub sums_url: Option<String>,
    /// The detached signature of the checksum list (`SUMS_SIGNATURE_NAME`), when the release has one.
    pub sums_signature_url: Option<String>,
}

/// The asset holding the Ed25519 signature (hex) of `SHA256SUMS.txt`, exactly as published.
pub const SUMS_SIGNATURE_NAME: &str = "SHA256SUMS.txt.sig";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    html_url: String,
    // GitHub sends `null` for a release without a description.
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}
#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
}

/// The installer to offer: the NSIS `-setup.exe` first, then any other `.exe`. Releases carry no MSI any more, and an
/// MSI left on an older release is not offered.
fn pick_installer(assets: &[RawAsset]) -> Option<Asset> {
    let find = |f: &dyn Fn(&str) -> bool| {
        assets
            .iter()
            .find(|a| f(&a.name.to_ascii_lowercase()))
            .map(|a| Asset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
            })
    };
    find(&|n| n.ends_with("-setup.exe")).or_else(|| {
        find(&|n| {
            std::path::Path::new(n)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        })
    })
}

/// Every usable release of GitHub's `/releases` list, in the order GitHub gave them. Drafts never count; pre-releases
/// count only when `include_prereleases` (the running build is itself one), so a stable user is not moved onto a
/// release candidate.
fn usable_releases(json: &str, include_prereleases: bool) -> Result<Vec<Release>, UpdateError> {
    let raw: Vec<RawRelease> =
        serde_json::from_str(json).map_err(|e| UpdateError::BadRelease(e.to_string()))?;
    let mut out = Vec::new();
    for r in raw {
        if r.draft || (r.prerelease && !include_prereleases) {
            continue;
        }
        let Some(version) = Version::parse(&r.tag_name) else {
            continue;
        };
        if version.is_prerelease() && !include_prereleases {
            continue;
        }
        let sums_url = r
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
            .map(|a| a.browser_download_url.clone());
        let sums_signature_url = r
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(SUMS_SIGNATURE_NAME))
            .map(|a| a.browser_download_url.clone());
        out.push(Release {
            installer: pick_installer(&r.assets),
            version,
            tag: r.tag_name,
            page_url: r.html_url,
            notes: clip_notes(&r.body.unwrap_or_default()),
            sums_url,
            sums_signature_url,
        });
    }
    Ok(out)
}

/// Whether the update check looks at pre-releases: when the person asked for them, or when the running build is
/// itself one (so a release candidate is not left behind by the next one).
#[must_use]
pub fn include_prereleases(current: &str, wanted: bool) -> bool {
    wanted || Version::parse(current).is_some_and(|v| v.is_prerelease())
}

/// Picks the newest release from GitHub's `/releases` list (see `usable_releases` for what counts).
pub fn newest_release(
    json: &str,
    include_prereleases: bool,
) -> Result<Option<Release>, UpdateError> {
    Ok(usable_releases(json, include_prereleases)?
        .into_iter()
        .reduce(|best, r| if r.version > best.version { r } else { best }))
}

/// What a version-by-version changelog allows each release, and all of them together: someone updating from far back
/// gets every release in between, but the panel stays readable (the release pages have the rest).
const MAX_SECTION_CHARS: usize = 6_000;
const MAX_TOTAL_CHARS: usize = 60_000;

/// The changelog of an update from `current`: the notes of every release newer than it, newest first, each under a
/// `## <version>` heading. With just one newer release that is its notes alone, as written. Empty when nothing is
/// newer; when `current` cannot be read only the newest release's notes are given.
pub fn changelog_since(
    json: &str,
    current: &str,
    include_prereleases: bool,
) -> Result<String, UpdateError> {
    let mut all = usable_releases(json, include_prereleases)?;
    all.sort_by(|a, b| b.version.cmp(&a.version));
    let newer: Vec<&Release> = match Version::parse(current) {
        Some(c) => all.iter().filter(|r| r.version > c).collect(),
        None => all.iter().take(1).collect(),
    };
    match newer.as_slice() {
        [] => Ok(String::new()),
        [only] => Ok(only.notes.clone()),
        many => {
            let mut text = String::new();
            for (i, r) in many.iter().enumerate() {
                let notes = if r.notes.is_empty() {
                    "No written notes for this release.".to_string()
                } else {
                    clip_chars(&r.notes, MAX_SECTION_CHARS)
                };
                let section = format!("## {}\n\n{notes}", r.version_text());
                if text.chars().count() + section.chars().count() > MAX_TOTAL_CHARS {
                    let _ = write!(
                        text,
                        "\n\n## Earlier releases\n\n{} more, on the releases page.",
                        many.len() - i
                    );
                    break;
                }
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(&section);
            }
            Ok(text)
        }
    }
}

/// A changelog longer than this is cut (at a character boundary): it only has to be readable in a panel, and the
/// full text is one click away on the release page.
const MAX_NOTES_CHARS: usize = 20_000;

fn clip_notes(body: &str) -> String {
    clip_chars(body, MAX_NOTES_CHARS)
}

fn clip_chars(body: &str, max: usize) -> String {
    let body = body.replace("\r\n", "\n");
    let body = body.trim();
    match body.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", body[..cut].trim_end()),
        None => body.to_string(),
    }
}

impl Release {
    /// The version as people write it: `0.2.0` or `0.2.0-rc1`, without the tag's `v`.
    #[must_use]
    pub fn version_text(&self) -> String {
        self.tag.trim_start_matches(['v', 'V']).to_string()
    }
}

/// Whether the installer was made for this release: its name carries the version, as every release build's does
/// (release.yml checks it). The signature of the checksum list covers the names in it, so this is what stops an older,
/// genuinely signed installer, published again under a newer tag, from being installed as that newer version.
#[must_use]
pub fn is_installer_of(name: &str, version: &str) -> bool {
    name.contains(&format!("_{version}_"))
}

// ----------------------------------------------------- signed checksum list

/// The checksum list comes from the same place as the installer, so on its own it only proves the download is intact,
/// not who made it. A release signed with the project's key proves that: the key's public half is built into the
/// program, so whoever can change the release page still cannot make an installer this copy accepts.
///
/// `message` is the checksum list exactly as downloaded; `signature_hex` and `public_key_hex` are Ed25519 values in
/// hex (128 and 64 characters; surrounding whitespace is ignored).
pub fn verify_sums_signature(
    message: &[u8],
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<(), UpdateError> {
    let (Some(sig), Some(key)) = (
        decode_hex(signature_hex.trim()),
        decode_hex(public_key_hex.trim()),
    ) else {
        return Err(UpdateError::SumsSignatureInvalid);
    };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(message, &sig)
        .map_err(|_| UpdateError::SumsSignatureInvalid)
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// What to do about the signature, given whether this build has a key and whether the release has a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SumsTrust {
    /// This build has no key: only the checksum protects the download (today's behaviour).
    ChecksumOnly,
    /// This build has a key: the signature at this address must verify before the checksum list is believed.
    MustVerify,
}

#[must_use]
pub fn sums_trust(public_key: Option<&str>) -> SumsTrust {
    match public_key {
        Some(k) if !k.trim().is_empty() => SumsTrust::MustVerify,
        _ => SumsTrust::ChecksumOnly,
    }
}

// ----------------------------------------------------------------- checksums

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// `name`'s hash in a checksum file (`<hash>  <name>` or `<hash> *<name>`), lower-cased.
#[must_use]
pub fn parse_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, file) = (parts.next()?, parts.next()?);
        (file.trim_start_matches('*') == name && hash.len() == 64)
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn verify(bytes: &[u8], expected: &str) -> Result<(), UpdateError> {
    let got = sha256_hex(bytes);
    if got.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(UpdateError::ChecksumMismatch {
            expected: expected.trim().to_ascii_lowercase(),
            got,
        })
    }
}

/// Windows programs start with "MZ".
#[must_use]
pub fn is_windows_exe(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MZ")
}

/// Linux programs start with the four bytes 0x7F "ELF".
#[must_use]
pub fn is_elf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x7fELF")
}

/// A program for the system this is running on: a Windows program on Windows, an ELF program anywhere else.
#[must_use]
pub fn is_native_executable(bytes: &[u8]) -> bool {
    if cfg!(windows) {
        is_windows_exe(bytes)
    } else {
        is_elf(bytes)
    }
}

/// Lets the downloaded file run (a file written by `fs::write` is not executable on Linux).
#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(io)
}

// Nothing to do where a downloaded file is already runnable; the signature stays the one of the unix version above.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn make_executable(_path: &Path) -> Result<(), UpdateError> {
    Ok(())
}

/// What yt-dlp's published checksum says about the program in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    UpToDate,
    /// The published program differs from the one in use; this is its expected SHA-256.
    Available {
        expected: String,
    },
}

/// Compares the SHA-256 of the program in use with the one `sums` publishes for `file`. Comparing hashes instead of
/// version strings means no date format to parse and no way to be fooled by a renamed binary.
pub fn tool_status(current_sha: &str, sums: &str, file: &str) -> Result<ToolStatus, UpdateError> {
    let expected =
        parse_sums(sums, file).ok_or_else(|| UpdateError::NotListed(file.to_string()))?;
    Ok(if expected.eq_ignore_ascii_case(current_sha) {
        ToolStatus::UpToDate
    } else {
        ToolStatus::Available { expected }
    })
}

// ------------------------------------------------------------------- install

fn io<E: std::fmt::Display>(e: E) -> UpdateError {
    UpdateError::Io(e.to_string())
}

/// Renames `from` over `to`. Windows refuses while the old file is running or being scanned, which usually
/// ends within a second, so a refusal is tried again a few times before it counts as a failure.
fn rename_when_free(from: &Path, to: &Path) -> std::io::Result<()> {
    const RETRIES: u32 = 5;
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(e) if tries < RETRIES && is_in_use(&e) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            other => return other,
        }
    }
}

/// Access denied or a sharing violation (Windows error 32): the file is in use.
fn is_in_use(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32)
}

/// Puts `bytes` at `target` only if they are the program `expected` describes and the new program runs.
/// `probe` starts the written file (given its temporary path) and returns what it printed, e.g. its `--version`.
/// The file is written beside `target` and renamed over it, so an interrupted update never leaves a half-written
/// program, and every failure removes the temporary file and leaves `target` untouched. Returns the probe's output.
pub fn install_verified(
    target: &Path,
    bytes: &[u8],
    expected: &str,
    probe: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<String, UpdateError> {
    verify(bytes, expected)?;
    if !is_native_executable(bytes) {
        return Err(UpdateError::NotAnExecutable);
    }
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp: PathBuf = target.with_extension("exe.part");
    let result = (|| {
        fs::write(&tmp, bytes).map_err(io)?;
        make_executable(&tmp)?;
        let out = probe(&tmp).map_err(UpdateError::ProbeFailed)?;
        let out = out.trim().to_string();
        if out.is_empty() {
            return Err(UpdateError::ProbeFailed("it printed nothing".into()));
        }
        rename_when_free(&tmp, target).map_err(|e| {
            UpdateError::Io(format!(
                "could not replace {} ({e}); close anything that is using it and try again",
                target.display()
            ))
        })?;
        Ok(out)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

// ------------------------------------------------------------------ publisher check

/// What the platform says about the Authenticode signature of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signature {
    /// No signature at all.
    Unsigned,
    /// A signature that does not verify (altered file, untrusted or expired chain, ...); the text says why.
    Invalid(String),
    /// A signature that verifies, by the certificate with this subject (its distinguished name).
    Valid { subject: String },
}

/// Reads signatures. A trait so the decision below is tested without Windows; the app implements it with the
/// system's own verification (see `crates/app/src/updater.rs`).
pub trait SignatureChecker {
    fn signature(&self, file: &Path) -> Result<Signature, String>;
}

/// What the publisher check decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublisherCheck {
    /// Windows explicitly reported an unsigned program. Manifest checks still apply.
    NotRequired,
    /// The running program is validly signed and the installer is validly signed by the same subject.
    Matched { subject: String },
}

fn same_subject(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// The extra gate after the checksum: when the running Pyxee has a valid signature, the installer must have one too,
/// by the same signer subject. Only an explicitly unsigned copy skips this additional check.
pub fn check_publisher(
    checker: &dyn SignatureChecker,
    running: &Path,
    installer: &Path,
) -> Result<PublisherCheck, UpdateError> {
    let expected = match checker.signature(running) {
        Ok(Signature::Valid { subject }) => subject,
        Ok(Signature::Unsigned) => return Ok(PublisherCheck::NotRequired),
        Ok(Signature::Invalid(why)) => return Err(UpdateError::SignatureCheck(why)),
        // Not knowing is not the same as "not signed": a signed copy must not lose its publisher check because
        // Windows could not be asked. The release page has the installer for anyone this stops.
        Err(e) => {
            return Err(UpdateError::SignatureCheck(format!(
                "this copy's own signature could not be read: {e}"
            )));
        }
    };
    match checker.signature(installer) {
        Ok(Signature::Valid { subject }) if same_subject(&subject, &expected) => {
            Ok(PublisherCheck::Matched { subject })
        }
        Ok(Signature::Valid { subject }) => Err(UpdateError::PublisherMismatch {
            expected,
            got: subject,
        }),
        Ok(Signature::Unsigned) => Err(UpdateError::InstallerNotSigned {
            expected,
            found: "it has no signature".into(),
        }),
        Ok(Signature::Invalid(why)) => Err(UpdateError::InstallerNotSigned {
            expected,
            found: why,
        }),
        Err(e) => Err(UpdateError::SignatureCheck(e)),
    }
}

/// [`check_publisher`] for a downloaded installer on disk: when it fails, the file is deleted so it cannot be run by
/// accident.
pub fn gate_installer_file(
    checker: &dyn SignatureChecker,
    running: &Path,
    installer: &Path,
) -> Result<PublisherCheck, UpdateError> {
    let result = check_publisher(checker, running, installer);
    if result.is_err() {
        let _ = fs::remove_file(installer);
    }
    result
}

/// The script that reports a file's signature. The path travels in the environment variable `path_var`, never inside
/// the script text, so no file name can change what runs. Output: `STATUS=<status>` and, when there is a signer,
/// `SUBJECT=<certificate subject>`.
#[must_use]
pub fn signature_script(path_var: &str) -> String {
    format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         $s = Get-AuthenticodeSignature -LiteralPath $env:{path_var}; \
         [Console]::Out.WriteLine('STATUS=' + $s.Status); \
         if ($s.SignerCertificate) {{ [Console]::Out.WriteLine('SUBJECT=' + $s.SignerCertificate.Subject) }}"
    )
}

/// Reads the output of [`signature_script`]. Only the status `Valid` with a subject counts as signed.
#[must_use]
pub fn parse_signature_output(out: &str) -> Signature {
    if ["STATUS=", "SUBJECT="].iter().any(|prefix| {
        out.lines()
            .filter(|line| line.trim().starts_with(prefix))
            .count()
            > 1
    }) {
        return Signature::Invalid("Windows gave conflicting answers".into());
    }
    let field = |name: &str| {
        out.lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .map(|v| v.trim().to_string())
    };
    match (field("STATUS="), field("SUBJECT=")) {
        (Some(status), Some(subject)) if status == "Valid" && !subject.is_empty() => {
            Signature::Valid { subject }
        }
        (Some(status), _) if status == "NotSigned" => Signature::Unsigned,
        (Some(status), _) if status.is_empty() => {
            Signature::Invalid("Windows gave no answer".into())
        }
        (Some(status), _) => Signature::Invalid(format!("Windows reports: {status}")),
        (None, _) => Signature::Invalid("Windows gave no answer".into()),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn only_an_installer_named_for_the_release_is_that_releases_installer() {
        assert!(is_installer_of("Pyxee_0.8.0_x64-setup.exe", "0.8.0"));
        assert!(is_installer_of(
            "Pyxee_0.8.0-rc1_x64-setup.exe",
            "0.8.0-rc1"
        ));
        // An older installer under a newer tag, and versions that only share a beginning or an end.
        assert!(!is_installer_of("Pyxee_0.1.0_x64-setup.exe", "0.8.0"));
        assert!(!is_installer_of("Pyxee_0.8.0-rc1_x64-setup.exe", "0.8.0"));
        assert!(!is_installer_of("Pyxee_10.8.0_x64-setup.exe", "0.8.0"));
        assert!(!is_installer_of("setup.exe", "0.8.0"));
    }

    // ---- signed checksum list

    fn keypair(seed_byte: u8) -> (ring::signature::Ed25519KeyPair, String) {
        use ring::signature::KeyPair;
        let kp = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[seed_byte; 32]).unwrap();
        let hex = kp
            .public_key()
            .as_ref()
            .iter()
            .fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            });
        (kp, hex)
    }

    fn sign(kp: &ring::signature::Ed25519KeyPair, msg: &[u8]) -> String {
        kp.sign(msg)
            .as_ref()
            .iter()
            .fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            })
    }

    #[test]
    fn a_checksum_list_signed_with_the_projects_key_verifies() {
        let (kp, public) = keypair(7);
        let sums = b"abc123  Pyxee_0.5.0_x64-setup.exe\n";
        let sig = sign(&kp, sums);
        assert_eq!(sig.len(), 128);
        assert_eq!(verify_sums_signature(sums, &sig, &public), Ok(()));
        // The published file ends with a newline; so may the .sig and the key in the build.
        assert_eq!(
            verify_sums_signature(sums, &format!("{sig}\n"), &format!(" {public}\n")),
            Ok(())
        );
    }

    #[test]
    fn a_changed_list_a_foreign_key_or_garbage_is_rejected() {
        let (kp, public) = keypair(7);
        let (other, other_public) = keypair(8);
        let sums = b"abc123  Pyxee_0.5.0_x64-setup.exe\n";
        let sig = sign(&kp, sums);
        let bad = UpdateError::SumsSignatureInvalid;
        // Someone swapped the installer and its checksum.
        let forged = b"fff999  Pyxee_0.5.0_x64-setup.exe\n";
        assert_eq!(
            verify_sums_signature(forged, &sig, &public),
            Err(bad.clone())
        );
        // Signed by a different key (an attacker with their own key pair).
        assert_eq!(
            verify_sums_signature(forged, &sign(&other, forged), &public),
            Err(bad.clone())
        );
        assert_eq!(
            verify_sums_signature(sums, &sig, &other_public),
            Err(bad.clone())
        );
        for junk in ["", "zz", "abc", &sig[..126], &"é".repeat(64)] {
            assert_eq!(
                verify_sums_signature(sums, junk, &public),
                Err(bad.clone()),
                "{junk}"
            );
        }
        assert_eq!(verify_sums_signature(sums, &sig, "not hex"), Err(bad));
    }

    #[test]
    fn a_build_with_a_key_demands_the_signature_and_one_without_does_not() {
        assert_eq!(sums_trust(None), SumsTrust::ChecksumOnly);
        assert_eq!(sums_trust(Some("  ")), SumsTrust::ChecksumOnly);
        assert_eq!(
            sums_trust(Some("ab".repeat(32).as_str())),
            SumsTrust::MustVerify
        );
    }

    #[test]
    fn the_release_lists_the_signature_asset_when_there_is_one() {
        let json = r#"[{"tag_name":"v9.0.0","html_url":"u","assets":[
            {"name":"P-setup.exe","browser_download_url":"https://x/i"},
            {"name":"SHA256SUMS.txt","browser_download_url":"https://x/s"},
            {"name":"SHA256SUMS.txt.sig","browser_download_url":"https://x/g"}]},
            {"tag_name":"v8.0.0","html_url":"u","assets":[]}]"#;
        let r = newest_release(json, false).unwrap().unwrap();
        assert_eq!(r.sums_signature_url.as_deref(), Some("https://x/g"));
        let older = newest_release(&json.replace("v9.0.0", "v7.0.0"), false)
            .unwrap()
            .unwrap();
        assert_eq!(older.sums_signature_url, None);
    }
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_parse_with_or_without_a_v_and_reject_nonsense() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("0.2.0-rc1").pre, vec!["rc1"]);
        assert_eq!(v("1.0.0+build5"), v("1.0.0"));
        for bad in ["", "1.2", "1.2.3.4", "a.b.c", "1.2.3-", "v"] {
            assert!(Version::parse(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn newer_means_strictly_newer_and_a_release_beats_its_own_candidates() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.9.0", "0.10.0"), "numbers compare as numbers");
        assert!(is_newer("0.2.0-rc1", "0.2.0"));
        assert!(is_newer("0.2.0-rc1", "0.2.0-rc2"));
        assert!(is_newer("0.2.0-rc2", "0.2.0-rc10"));
        assert!(is_newer("0.2.0-beta", "0.2.0-rc1"));
        assert!(!is_newer("0.2.0", "0.2.0-rc3"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.3.0", "0.2.9"));
        assert!(
            !is_newer("0.1.0", "garbage"),
            "an unreadable version never offers an update"
        );
    }

    const RELEASES: &str = r#"[
      {"tag_name":"v0.3.0-rc1","html_url":"https://x/rc1","draft":false,"prerelease":true,"assets":[
        {"name":"Pyxee_0.3.0-rc1_x64-setup.exe","browser_download_url":"https://x/rc1.exe"},
        {"name":"SHA256SUMS.txt","browser_download_url":"https://x/rc1.sums"}]},
      {"tag_name":"v0.2.0","html_url":"https://x/v020","draft":false,"prerelease":false,"assets":[
        {"name":"Pyxee_0.2.0_x64_en-US.msi","browser_download_url":"https://x/020.msi"},
        {"name":"Pyxee_0.2.0_x64-setup.exe","browser_download_url":"https://x/020.exe"},
        {"name":"SHA256SUMS.txt","browser_download_url":"https://x/020.sums"}]},
      {"tag_name":"v0.9.9","html_url":"https://x/draft","draft":true,"prerelease":false,"assets":[]},
      {"tag_name":"nightly","html_url":"https://x/n","draft":false,"prerelease":false,"assets":[]},
      {"tag_name":"v0.1.0","html_url":"https://x/v010","draft":false,"prerelease":false,"assets":[]}
    ]"#;

    #[test]
    fn a_stable_build_is_offered_the_newest_stable_release_not_a_candidate_or_a_draft() {
        let r = newest_release(RELEASES, false).unwrap().unwrap();
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(
            r.installer.unwrap().name,
            "Pyxee_0.2.0_x64-setup.exe",
            "an MSI on an older release is never the one offered"
        );
        assert_eq!(r.sums_url.as_deref(), Some("https://x/020.sums"));
    }

    #[test]
    fn a_release_with_only_an_msi_offers_no_installer() {
        let json = r#"[{"tag_name":"v0.2.0","html_url":"https://x","draft":false,"prerelease":false,"assets":[
          {"name":"Pyxee_0.2.0_x64_en-US.msi","browser_download_url":"https://x/a.msi"},
          {"name":"SHA256SUMS.txt","browser_download_url":"https://x/s"}]}]"#;
        let r = newest_release(json, false).unwrap().unwrap();
        assert!(r.installer.is_none());
    }

    #[test]
    fn a_prerelease_build_also_sees_prereleases() {
        let r = newest_release(RELEASES, true).unwrap().unwrap();
        assert_eq!(r.tag, "v0.3.0-rc1");
    }

    #[test]
    fn prereleases_are_included_when_asked_for_or_when_the_running_build_is_one() {
        assert!(!include_prereleases("0.2.0", false));
        assert!(include_prereleases("0.2.0", true));
        assert!(include_prereleases("0.3.0-rc1", false));
        assert!(!include_prereleases("garbage", false));
    }

    #[test]
    fn a_stable_build_that_asked_for_prereleases_is_offered_the_candidate() {
        let r = newest_release(RELEASES, include_prereleases("0.2.0", true))
            .unwrap()
            .unwrap();
        assert_eq!(r.tag, "v0.3.0-rc1");
        assert!(is_newer("0.2.0", &r.tag));
        let r = newest_release(RELEASES, include_prereleases("0.2.0", false))
            .unwrap()
            .unwrap();
        assert_eq!(r.tag, "v0.2.0", "without the setting nothing changes");
    }

    #[test]
    fn no_usable_release_is_none_and_garbage_is_a_typed_error() {
        assert_eq!(newest_release("[]", false).unwrap(), None);
        assert!(matches!(
            newest_release("{not json", false),
            Err(UpdateError::BadRelease(_))
        ));
    }

    #[test]
    fn a_release_without_an_installer_still_reports_its_page() {
        let r = newest_release(
            r#"[{"tag_name":"v1.0.0","html_url":"https://x/p","assets":[]}]"#,
            false,
        )
        .unwrap()
        .unwrap();
        assert!(r.installer.is_none() && r.sums_url.is_none());
        assert_eq!(r.page_url, "https://x/p");
    }

    #[test]
    fn the_release_description_becomes_the_changelog() {
        let r = newest_release(
            r###"[{"tag_name":"v1.0.0","html_url":"https://x/p","body":"## New\r\n- one\r\n- two\r\n\r\n","assets":[]}]"###,
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(r.notes, "## New\n- one\n- two");
    }

    #[test]
    fn a_release_without_a_description_has_empty_notes() {
        for body in [r#""body":null,"#, ""] {
            let json =
                format!(r#"[{{"tag_name":"v1.0.0","html_url":"https://x/p",{body}"assets":[]}}]"#);
            let r = newest_release(&json, false).unwrap().unwrap();
            assert_eq!(r.notes, "");
        }
    }

    #[test]
    fn a_very_long_changelog_is_cut_on_a_character_boundary() {
        let long = "é".repeat(MAX_NOTES_CHARS + 50);
        let clipped = clip_notes(&long);
        assert_eq!(clipped.chars().count(), MAX_NOTES_CHARS + 1);
        assert!(clipped.ends_with('…'));
    }

    fn feed() -> String {
        let release = |tag: &str, pre: bool, draft: bool, body: &str| {
            format!(
                r#"{{"tag_name":"{tag}","html_url":"https://x/{tag}","prerelease":{pre},"draft":{draft},"body":"{body}","assets":[]}}"#
            )
        };
        format!(
            "[{}]",
            [
                release("v0.4.3", false, false, "- three"),
                release("v0.4.2-rc1", true, false, "- candidate"),
                release("v0.4.1", false, false, "- one"),
                release("v0.4.9", false, true, "- draft"),
                release("v0.4.0", false, false, ""),
                release("v0.3.8", false, false, "- old"),
            ]
            .join(",")
        )
    }

    #[test]
    fn someone_far_behind_gets_every_release_since_theirs_newest_first() {
        let text = changelog_since(&feed(), "0.3.8", false).unwrap();
        let (a, b, c) = (
            text.find("## 0.4.3").unwrap(),
            text.find("## 0.4.1").unwrap(),
            text.find("## 0.4.0").unwrap(),
        );
        assert!(a < b && b < c, "{text}");
        assert!(text.contains("- three") && text.contains("- one"));
        assert!(text.contains("No written notes for this release."));
        assert!(!text.contains("candidate") && !text.contains("draft") && !text.contains("old"));
        assert!(!text.contains("## 0.3.8"));
    }

    #[test]
    fn a_candidate_build_also_sees_the_candidates_in_between() {
        let text = changelog_since(&feed(), "0.4.0", true).unwrap();
        assert!(
            text.contains("## 0.4.2-rc1") && text.contains("- candidate"),
            "{text}"
        );
    }

    #[test]
    fn one_newer_release_is_just_its_notes_and_none_is_empty() {
        assert_eq!(changelog_since(&feed(), "0.4.1", false).unwrap(), "- three");
        assert_eq!(changelog_since(&feed(), "0.4.3", false).unwrap(), "");
        assert_eq!(changelog_since(&feed(), "1.0.0", false).unwrap(), "");
    }

    #[test]
    fn an_unreadable_current_version_gets_the_newest_notes_only() {
        assert_eq!(changelog_since(&feed(), "dev", false).unwrap(), "- three");
    }

    #[test]
    fn a_long_history_is_cut_short_with_a_pointer_to_the_releases_page() {
        let body = "x".repeat(MAX_SECTION_CHARS);
        let releases: Vec<String> = (1..=30)
            .map(|n| {
                format!(r#"{{"tag_name":"v0.5.{n}","html_url":"u","body":"{body}","assets":[]}}"#)
            })
            .collect();
        let text = changelog_since(&format!("[{}]", releases.join(",")), "0.4.0", false).unwrap();
        assert!(text.chars().count() <= MAX_TOTAL_CHARS + 200);
        assert!(text.contains("## Earlier releases"));
        assert!(text.contains("## 0.5.30"));
    }

    const SUMS: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA *yt-dlp.exe\n\
                        bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  yt-dlp\n";

    #[test]
    fn checksums_are_found_by_exact_name_in_both_formats() {
        assert_eq!(parse_sums(SUMS, "yt-dlp.exe").unwrap(), "a".repeat(64));
        assert_eq!(parse_sums(SUMS, "yt-dlp").unwrap(), "b".repeat(64));
        assert_eq!(parse_sums(SUMS, "nope"), None);
        assert_eq!(
            parse_sums("tooshort  yt-dlp.exe", "yt-dlp.exe"),
            None,
            "not a SHA-256"
        );
    }

    #[test]
    fn sha256_matches_the_known_test_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_tool_is_up_to_date_when_its_hash_is_the_published_one() {
        let current = "A".repeat(64);
        assert_eq!(
            tool_status(&current, SUMS, "yt-dlp.exe").unwrap(),
            ToolStatus::UpToDate
        );
        assert_eq!(
            tool_status(&"c".repeat(64), SUMS, "yt-dlp.exe").unwrap(),
            ToolStatus::Available {
                expected: "a".repeat(64)
            }
        );
        assert_eq!(
            tool_status("x", SUMS, "other.exe"),
            Err(UpdateError::NotListed("other.exe".into()))
        );
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pyxee-update-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Something that looks like a program for this system (the first bytes are what is checked).
    fn prog(rest: &str) -> Vec<u8> {
        let mut v: Vec<u8> = if cfg!(windows) {
            b"MZ ".to_vec()
        } else {
            b"\x7fELF ".to_vec()
        };
        v.extend_from_slice(rest.as_bytes());
        v
    }

    #[test]
    fn a_verified_program_replaces_the_old_one_and_reports_what_it_printed() {
        let dir = temp("ok");
        let target = dir.join("tools").join("yt-dlp.exe");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, prog("old")).unwrap();
        let new_owned = prog("new program");
        let new = &new_owned[..];
        let out = install_verified(&target, new, &sha256_hex(new), |p| {
            assert_eq!(
                fs::read(p).unwrap(),
                new,
                "the probe runs the new file, not the old one"
            );
            Ok("2026.10.01\n".into())
        })
        .unwrap();
        assert_eq!(out, "2026.10.01");
        assert_eq!(fs::read(&target).unwrap(), new);
        assert!(!target.with_extension("exe.part").exists());
    }

    #[test]
    fn a_program_is_told_apart_by_its_first_bytes() {
        assert!(is_windows_exe(b"MZ\x90\x00"));
        assert!(!is_windows_exe(b"\x7fELF\x02"));
        assert!(is_elf(b"\x7fELF\x02\x01"));
        assert!(!is_elf(b"MZ\x90\x00"));
        assert!(is_native_executable(&prog("x")));
        assert!(!is_native_executable(b"<html>"));
    }

    #[cfg(unix)]
    #[test]
    fn the_downloaded_program_is_made_runnable_before_it_is_tried() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("exec");
        let target = dir.join("tools").join("yt-dlp");
        let new_owned = prog("runs");
        let new = &new_owned[..];
        install_verified(&target, new, &sha256_hex(new), |p| {
            let mode = fs::metadata(p).unwrap().permissions().mode();
            assert_eq!(
                mode & 0o111,
                0o111,
                "the file the probe runs can be executed"
            );
            Ok("2026.10.01".into())
        })
        .unwrap();
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o111,
            0o111
        );
    }

    #[test]
    fn a_wrong_checksum_installs_nothing_and_never_runs_the_download() {
        let dir = temp("sum");
        let target = dir.join("yt-dlp.exe");
        fs::write(&target, prog("old")).unwrap();
        let err = install_verified(&target, &prog("new"), &"0".repeat(64), |_| {
            panic!("must not run")
        })
        .unwrap_err();
        assert!(matches!(err, UpdateError::ChecksumMismatch { .. }));
        assert_eq!(fs::read(&target).unwrap(), prog("old"));
        assert!(!target.with_extension("exe.part").exists());
    }

    #[test]
    fn something_that_is_not_a_program_for_this_system_is_refused() {
        let dir = temp("mz");
        let target = dir.join("yt-dlp.exe");
        let html = b"<html>rate limited</html>";
        let err = install_verified(&target, html, &sha256_hex(html), |_| panic!("must not run"))
            .unwrap_err();
        assert_eq!(err, UpdateError::NotAnExecutable);
        assert!(!target.exists());
    }

    #[test]
    fn a_program_that_will_not_run_leaves_the_old_one_in_place() {
        let dir = temp("probe");
        let target = dir.join("yt-dlp.exe");
        fs::write(&target, prog("old")).unwrap();
        let new_owned = prog("broken");
        let new = &new_owned[..];
        let err = install_verified(
            &target,
            new,
            &sha256_hex(new),
            |_| Err("exit code 1".into()),
        )
        .unwrap_err();
        assert_eq!(err, UpdateError::ProbeFailed("exit code 1".into()));
        assert_eq!(fs::read(&target).unwrap(), prog("old"));
        assert!(
            !target.with_extension("exe.part").exists(),
            "no partial file is left behind"
        );

        let err =
            install_verified(&target, new, &sha256_hex(new), |_| Ok("  \n".into())).unwrap_err();
        assert!(
            matches!(err, UpdateError::ProbeFailed(_)),
            "silence is a failure too"
        );
        assert_eq!(fs::read(&target).unwrap(), prog("old"));
    }

    // ------------------------------------------------------------ publisher check

    use std::collections::HashMap;

    struct Fake(HashMap<PathBuf, Result<Signature, String>>);
    impl SignatureChecker for Fake {
        fn signature(&self, file: &Path) -> Result<Signature, String> {
            self.0.get(file).cloned().unwrap_or(Err("not known".into()))
        }
    }

    // Same shape as the checks that can fail, so they can be listed together.
    #[allow(clippy::unnecessary_wraps)]
    fn valid(subject: &str) -> Result<Signature, String> {
        Ok(Signature::Valid {
            subject: subject.into(),
        })
    }

    fn checker(running: Result<Signature, String>, installer: Result<Signature, String>) -> Fake {
        Fake(HashMap::from([
            (PathBuf::from("Pyxee.exe"), running),
            (PathBuf::from("setup.exe"), installer),
        ]))
    }

    fn gate(c: &Fake) -> Result<PublisherCheck, UpdateError> {
        check_publisher(c, Path::new("Pyxee.exe"), Path::new("setup.exe"))
    }

    const ME: &str = "CN=Pylxyr, O=Pylxyr, C=TW";

    #[test]
    fn a_signed_copy_accepts_an_installer_from_the_same_signer() {
        assert_eq!(
            gate(&checker(valid(ME), valid(ME))),
            Ok(PublisherCheck::Matched { subject: ME.into() })
        );
        // Case and spacing of the subject text do not make a different signer.
        assert!(matches!(
            gate(&checker(valid(ME), valid("cn=pylxyr,   o=PYLXYR, c=tw"))),
            Ok(PublisherCheck::Matched { .. })
        ));
    }

    #[test]
    fn a_signed_copy_refuses_an_installer_from_another_signer() {
        let err = gate(&checker(valid(ME), valid("CN=Somebody Else, C=US"))).unwrap_err();
        assert_eq!(
            err,
            UpdateError::PublisherMismatch {
                expected: ME.into(),
                got: "CN=Somebody Else, C=US".into()
            }
        );
        assert!(err.to_string().contains("nothing was installed"));
    }

    #[test]
    fn a_signed_copy_refuses_an_unsigned_or_broken_installer() {
        assert!(matches!(
            gate(&checker(valid(ME), Ok(Signature::Unsigned))),
            Err(UpdateError::InstallerNotSigned { .. })
        ));
        assert!(matches!(
            gate(&checker(
                valid(ME),
                Ok(Signature::Invalid("HashMismatch".into()))
            )),
            Err(UpdateError::InstallerNotSigned { .. })
        ));
        assert!(matches!(
            gate(&checker(valid(ME), Err("powershell did not start".into()))),
            Err(UpdateError::SignatureCheck(_))
        ));
    }

    #[test]
    fn an_unsigned_copy_keeps_the_checksum_only_path_whatever_the_installer_says() {
        for installer in [
            valid(ME),
            valid("CN=Somebody Else"),
            Ok(Signature::Unsigned),
            Ok(Signature::Invalid("x".into())),
        ] {
            assert_eq!(
                gate(&checker(Ok(Signature::Unsigned), installer)),
                Ok(PublisherCheck::NotRequired)
            );
        }
    }

    #[test]
    fn a_running_copy_whose_signature_cannot_be_read_does_not_skip_the_check() {
        let err = gate(&checker(Err("no".into()), valid(ME))).unwrap_err();
        assert!(matches!(err, UpdateError::SignatureCheck(_)));
        assert!(err.to_string().contains("nothing was installed"));
    }

    #[test]
    fn an_invalid_or_indeterminate_running_signature_blocks_installation() {
        for text in [
            "",
            "STATUS=NotTrusted",
            "STATUS=Valid",
            "STATUS=NotSigned\nSTATUS=Valid",
        ] {
            assert!(matches!(
                gate(&checker(
                    Ok(parse_signature_output(text)),
                    Ok(Signature::Unsigned)
                )),
                Err(UpdateError::SignatureCheck(_))
            ));
        }
    }

    #[test]
    fn a_refused_installer_file_is_deleted_and_an_accepted_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("pyxee-gate-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("setup.exe");
        let c = Fake(HashMap::from([
            (PathBuf::from("Pyxee.exe"), valid(ME)),
            (installer.clone(), valid("CN=Other")),
        ]));
        fs::write(&installer, b"x").unwrap();
        assert!(gate_installer_file(&c, Path::new("Pyxee.exe"), &installer).is_err());
        assert!(
            !installer.exists(),
            "a refused installer must not stay on disk"
        );
        let ok = Fake(HashMap::from([
            (PathBuf::from("Pyxee.exe"), valid(ME)),
            (installer.clone(), valid(ME)),
        ]));
        fs::write(&installer, b"x").unwrap();
        assert!(gate_installer_file(&ok, Path::new("Pyxee.exe"), &installer).is_ok());
        assert!(installer.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn powershell_output_is_read_strictly() {
        assert_eq!(
            parse_signature_output("STATUS=Valid\r\nSUBJECT=CN=Pylxyr, O=Pylxyr\r\n"),
            Signature::Valid {
                subject: "CN=Pylxyr, O=Pylxyr".into()
            }
        );
        assert_eq!(
            parse_signature_output("STATUS=NotSigned\n"),
            Signature::Unsigned
        );
        for bad in [
            "STATUS=HashMismatch\nSUBJECT=CN=X",
            "STATUS=NotTrusted",
            "STATUS=UnknownError",
        ] {
            assert!(
                matches!(parse_signature_output(bad), Signature::Invalid(_)),
                "{bad}"
            );
        }
        assert!(
            matches!(
                parse_signature_output("STATUS=Valid\n"),
                Signature::Invalid(_)
            ),
            "valid without a signer"
        );
        assert!(matches!(parse_signature_output(""), Signature::Invalid(_)));
        assert_eq!(
            parse_signature_output("STATUS=\r\n"),
            Signature::Invalid("Windows gave no answer".into()),
            "an empty status is no answer"
        );
        assert!(
            matches!(
                parse_signature_output("SUBJECT=CN=X"),
                Signature::Invalid(_)
            ),
            "no status is never valid"
        );
    }

    #[test]
    fn the_signature_script_takes_the_path_from_the_environment_only() {
        let script = signature_script("PYXEE_SIGCHECK_PATH");
        assert!(script.contains("-LiteralPath $env:PYXEE_SIGCHECK_PATH"));
        assert!(script.contains("Get-AuthenticodeSignature"));
        assert!(
            !script.contains('\n'),
            "one line, so it survives the command line"
        );
    }
}
