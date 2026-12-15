//! Developer tasks. `cargo xtask ffmpeg` builds the minimal static `FFmpeg` the audio crate links; `cargo xtask
//! installer` builds the Windows installer with it. Audio is decoded in-process (libav) and no helper program is
//! bundled: yt-dlp is optional and not shipped (`cargo xtask tools` downloads it, with checksum verification, for
//! development only). `cargo xtask portable` makes the portable zip; both it and the installer are code-signed when a
//! certificate is configured (see `release.rs`).

mod kotlin_dtos;
mod release;

use release::{
    BUNDLES, Cert, PORTABLE_MARKER, PORTABLE_README, Signing, check_portable_entries,
    portable_entries, portable_folder_name, portable_zip_name, redacted, signed_tauri_config,
    unsigned_notice, write_zip, zip_names,
};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where yt-dlp's releases are. `cargo xtask tools` fetches the newest one (see `latest_ytdlp_tag`) for development;
/// nothing is pinned. Installers and the portable zip do not include it: the in-app updater
/// (crates/app/src/updater.rs) installs and updates it on the user's machine when they ask.
const YTDLP_RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";

/// Where the files of the yt-dlp release `tag` are.
fn ytdlp_release_base(tag: &str) -> String {
    format!("{YTDLP_RELEASES}/download/{tag}")
}

/// The release tag in the address that `releases/latest` redirects to (`.../releases/tag/2026.11.05`). Only a plain
/// date-style tag (digits and dots) is let through, because it goes into a download address.
fn tag_from_location(location: &str) -> Option<String> {
    let tag = location.rsplit_once("/tag/")?.1.trim_end_matches('/');
    let plain = tag.len() <= 32
        && tag.starts_with(|c: char| c.is_ascii_digit())
        && tag.chars().all(|c| c.is_ascii_digit() || c == '.');
    plain.then(|| tag.to_owned())
}

/// The tag of the newest stable yt-dlp release. It is read from the redirect of `releases/latest`, not from the GitHub
/// API, which lets an unauthenticated address make only a few requests an hour (CI runners share addresses).
fn latest_ytdlp_tag() -> Res<String> {
    let url = format!("{YTDLP_RELEASES}/latest");
    let agent: ureq::Agent = pyxee_net::agent_config()
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_per_read(Some(std::time::Duration::from_mins(1)))
        .max_redirects(0)
        .build()
        .into();
    let resp = pyxee_net::retry_stale(|| agent.get(url.as_str()).call())
        .map_err(|e| format!("could not ask {url} for the newest yt-dlp release: {e}"))?;
    let location = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            format!(
                "{url} answered HTTP {} without a redirect to a release",
                resp.status().as_u16()
            )
        })?;
    tag_from_location(location)
        .ok_or_else(|| format!("{url} redirected to {location}, which is not a yt-dlp release tag"))
}
/// Tauri finds sidecars by `<name>-<target triple>.exe`.
const TRIPLE: &str = "x86_64-pc-windows-msvc";

type Res<T> = Result<T, String>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("tools") => tools(&args[1..]),
        Some("ffmpeg") => ffmpeg(&args[1..]),
        Some("installer") => installer(),
        Some("portable") => portable(),
        Some("sign-file") => sign_file(&args[1..]),
        Some("signing-config") => signing_config(),
        Some("update-keygen") => update_keygen(),
        Some("sign-sums") => sign_sums(&args[1..]),
        Some("kotlin-dtos") => kotlin_dtos(),
        _ => Err("usage:\n  cargo xtask tools [--update] [--dir <folder>]   development only: download the newest yt-dlp into crates/app/binaries (not shipped)\n  cargo xtask ffmpeg [--target <android triple>]  build the minimal static FFmpeg (once per FFmpeg change); --target aarch64-linux-android, armv7-linux-androideabi or x86_64-linux-android cross-compiles it with the NDK (ANDROID_NDK_HOME)\n  cargo xtask installer                           build the Windows installer (signed when a certificate is configured)\n  cargo xtask portable                            build the portable zip (signed program when a certificate is configured)\n  cargo xtask signing-config                      print the tauri bundle config to use (CI builds the installer with it)\n  cargo xtask sign-file <file>                    sign one file with the configured certificate (used by tauri build)\n  cargo xtask update-keygen                       make the key pair that signs release checksum lists (once; see docs/releasing.md)\n  cargo xtask sign-sums <SHA256SUMS.txt>          write <file>.sig, signed with PYXEE_UPDATE_SIGNING_SEED (used by the release workflow)".into()),
    };
    if let Err(e) = result {
        eprintln!("\nerror: {e}");
        std::process::exit(1);
    }
}

// ------------------------------------------------------------------ update signing

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// The key pair the release workflow signs `SHA256SUMS.txt` with: the seed (64 hex characters) is the secret, the
/// public key (64 hex characters) is built into the program.
pub fn keypair_from_seed(seed_hex: &str) -> Res<ring::signature::Ed25519KeyPair> {
    let seed = from_hex(seed_hex)
        .filter(|s| s.len() == 32)
        .ok_or("the signing seed must be 64 hex characters")?;
    ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| "the signing seed was rejected".to_string())
}

/// The detached signature of `message`, in hex.
pub fn sign_hex(seed_hex: &str, message: &[u8]) -> Res<String> {
    Ok(to_hex(keypair_from_seed(seed_hex)?.sign(message).as_ref()))
}

fn update_keygen() -> Res<()> {
    use ring::signature::KeyPair;
    let mut seed = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut seed)
        .map_err(|_| "no random numbers available")?;
    let seed_hex = to_hex(&seed);
    let public = to_hex(keypair_from_seed(&seed_hex)?.public_key().as_ref());
    println!(
        "Signing seed (SECRET: store it as the repository secret PYXEE_UPDATE_SIGNING_SEED, then delete this output):"
    );
    println!("{seed_hex}\n");
    println!(
        "Public key (store it as the repository variable PYXEE_UPDATE_PUBLIC_KEY; it is built into releases):"
    );
    println!("{public}");
    Ok(())
}

fn check_update_key(seed: &str, public: &str) -> Res<()> {
    use ring::signature::KeyPair;
    let expected = to_hex(keypair_from_seed(seed)?.public_key().as_ref());
    if !expected.eq_ignore_ascii_case(public.trim()) {
        return Err("PYXEE_UPDATE_PUBLIC_KEY does not match the signing seed".into());
    }
    Ok(())
}

fn sign_sums(args: &[String]) -> Res<()> {
    let file = args
        .first()
        .ok_or("usage: cargo xtask sign-sums <SHA256SUMS.txt>")?;
    let seed = std::env::var("PYXEE_UPDATE_SIGNING_SEED")
        .map_err(|_| "PYXEE_UPDATE_SIGNING_SEED is not set")?;
    let public = std::env::var("PYXEE_UPDATE_PUBLIC_KEY")
        .map_err(|_| "PYXEE_UPDATE_PUBLIC_KEY is not set")?;
    check_update_key(&seed, &public)?;
    // The exact bytes that are published: the app verifies the file as downloaded.
    let bytes = std::fs::read(file).map_err(|e| format!("could not read {file}: {e}"))?;
    let signature = sign_hex(&seed, &bytes)?;
    let out = format!("{file}.sig");
    std::fs::write(&out, format!("{signature}\n"))
        .map_err(|e| format!("could not write {out}: {e}"))?;
    println!("signed {file} -> {out}");
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace")
        .to_path_buf()
}

// ------------------------------------------------------------------ helpers (tested)

/// Finds `name`'s hash in a checksum file (`<hash>  <name>` or `<hash> *<name>`).
#[must_use]
pub fn parse_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, file) = (parts.next()?, parts.next()?);
        (file.trim_start_matches('*') == name).then(|| hash.to_ascii_lowercase())
    })
}

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

pub fn verify(what: &str, bytes: &[u8], expected: &str) -> Res<()> {
    let got = sha256_hex(bytes);
    if got == expected.to_ascii_lowercase() {
        Ok(())
    } else {
        Err(format!(
            "{what}: checksum mismatch (expected {expected}, got {got}). The download is corrupt or is not the file the release lists; nothing was installed."
        ))
    }
}

/// Windows executables start with "MZ".
#[must_use]
pub fn is_windows_exe(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MZ")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Res<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("exe.part");
    std::fs::write(&tmp, bytes).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| format!("cannot move into place {}: {e}", path.display()))
}

// ------------------------------------------------------------------------- FFmpeg

/// The `host:` line of `rustc -vV`, e.g. `x86_64-pc-windows-msvc`.
#[must_use]
pub fn parse_host(rustc_vv: &str) -> Option<String> {
    rustc_vv
        .lines()
        .find_map(|l| l.strip_prefix("host:"))
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
}

/// The Android targets `FFmpeg` is cross-compiled for (the app's ABIs, and `x86_64` for the emulator).
pub const ANDROID_TARGETS: [&str; 3] = [
    "aarch64-linux-android",
    "armv7-linux-androideabi",
    "x86_64-linux-android",
];
/// The lowest Android API level the app runs on: `minSdk` in `android/app/build.gradle.kts`.
pub const ANDROID_MIN_API: u32 = 26;

/// What `cargo xtask ffmpeg` was asked to build for: `None` for this computer, or an Android target triple.
pub fn ffmpeg_target(args: &[String]) -> Res<Option<String>> {
    match args {
        [] => Ok(None),
        [flag, triple] if flag == "--target" => {
            if ANDROID_TARGETS.contains(&triple.as_str()) {
                Ok(Some(triple.clone()))
            } else {
                Err(format!(
                    "no FFmpeg build for {triple}; the targets are this computer's (no --target) and {}",
                    ANDROID_TARGETS.join(", ")
                ))
            }
        }
        _ => Err("usage: cargo xtask ffmpeg [--target <android triple>]".into()),
    }
}

/// The Android NDK: `ANDROID_NDK_HOME`, else `NDK_HOME`, else `ANDROID_NDK_ROOT` (what the SDK manager, Tauri and the
/// GitHub runners set).
fn android_ndk() -> Res<PathBuf> {
    ["ANDROID_NDK_HOME", "NDK_HOME", "ANDROID_NDK_ROOT"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|p| p.join("toolchains/llvm").is_dir())
        .ok_or_else(|| {
            "the Android NDK was not found: set ANDROID_NDK_HOME to its folder (the SDK manager installs it in \
             <sdk>/ndk/<version>)"
                .into()
        })
}

/// Where the audio crate's `build.rs` looks for the libraries: `PYXEE_FFMPEG_DIR`, else
/// `target/ffmpeg/<target triple>` (this computer's, unless an Android target was asked for). Keep in sync with
/// `crates/audio/build.rs`.
fn ffmpeg_prefix(root: &Path, target: Option<&str>) -> Res<PathBuf> {
    if let Some(dir) = std::env::var_os("PYXEE_FFMPEG_DIR") {
        return Ok(PathBuf::from(dir));
    }
    if let Some(target) = target {
        return Ok(root.join("target/ffmpeg").join(target));
    }
    let out = Command::new("rustc")
        .arg("-vV")
        .output()
        .map_err(|e| format!("cannot run rustc: {e}"))?;
    let host = parse_host(&String::from_utf8_lossy(&out.stdout))
        .ok_or("rustc -vV did not report a host triple")?;
    Ok(root.join("target/ffmpeg").join(host))
}

/// The arguments for bash to run the build script. On Windows bash must be a *login* shell (`-l`): that is
/// what puts MSYS2's `/usr/bin` (mkdir, make, sha256sum...) on PATH; without it the script dies on its first
/// command with "mkdir: command not found".
#[must_use]
pub fn bash_args(windows: bool, script: &Path, prefix: &Path) -> Vec<String> {
    let mut args = Vec::new();
    if windows {
        args.push("-l".to_string());
    }
    args.push(bash_path(script));
    args.push(bash_path(prefix));
    args
}

/// bash needs forward slashes even for Windows paths.
fn bash_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// What to run once to get the Windows build tools for `FFmpeg`.
const MSYS2_SETUP: &str = r#"winget install --id MSYS2.MSYS2 -e   then   C:\msys64\usr\bin\bash.exe -lc "pacman -S --noconfirm --needed make nasm diffutils pkgconf""#;
/// MSYS2 programs `FFmpeg`'s `configure` and `make` need.
const MSYS2_TOOLS: [&str; 3] = ["make", "nasm", "diff"];

/// The MSYS2 bash to use: `PYXEE_BASH`, else the default install. `exists` is injected so this is testable.
pub fn locate_bash(from_env: Option<String>, exists: impl Fn(&Path) -> bool) -> Res<PathBuf> {
    let path = PathBuf::from(from_env.unwrap_or_else(|| r"C:\msys64\usr\bin\bash.exe".into()));
    if exists(&path) {
        Ok(path)
    } else {
        Err(format!(
            "MSYS2 (bash) was not found at {}. FFmpeg's build needs it, once: {MSYS2_SETUP}. \
             (Or set PYXEE_BASH to your MSYS2 bash.exe.)",
            path.display()
        ))
    }
}

/// An error naming the MSYS2 tools that are missing, from the one-per-line output of the probe.
pub fn missing_tools_error(probe_output: &str) -> Option<String> {
    let missing: Vec<&str> = probe_output
        .lines()
        .map(str::trim)
        // A first MSYS2 login shell also prints its "Copying skeleton files" notice to stdout; only tool names count.
        .filter(|l| MSYS2_TOOLS.contains(l))
        .collect();
    (!missing.is_empty()).then(|| {
        format!(
            "MSYS2 is missing {}. Install them once: C:\\msys64\\usr\\bin\\bash.exe -lc \"pacman -S --noconfirm --needed make nasm diffutils pkgconf\"",
            missing.join(", ")
        )
    })
}

// ------------------------------------------------------------ MSVC environment (tested)

const MSVC_MISSING: &str = "the MSVC compiler (cl.exe) is not on PATH and no Visual Studio C++ build tools were found (vswhere). Install them, or run this from an \"x64 Native Tools Command Prompt for VS\".";

/// The Visual Studio folder: the first non-empty line of `vswhere -property installationPath`.
pub fn parse_vswhere_install(stdout: &str) -> Option<PathBuf> {
    stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(PathBuf::from)
}

/// The `NAME=value` lines printed by cmd's `set`. Lines without a name (cmd's own `=C:=...` entries) are skipped.
#[must_use]
pub fn parse_env_dump(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let (name, value) = l.trim_end_matches('\r').split_once('=')?;
            (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

/// Where Visual Studio keeps the script that puts the x64 compiler on PATH.
#[must_use]
pub fn vcvars_path(vs: &Path) -> PathBuf {
    vs.join("VC")
        .join("Auxiliary")
        .join("Build")
        .join("vcvars64.bat")
}

/// A batch file that runs `vcvars64.bat` and prints the resulting environment. (A file, not `cmd /c "..."`: the
/// path has spaces and often parentheses, which `cmd /c` mis-handles when Rust quotes the argument.)
#[must_use]
pub fn msvc_env_script(vcvars: &Path) -> String {
    [
        "@echo off".to_string(),
        // `set` prints in the console code page; UTF-8 keeps non-ASCII profile paths intact.
        "chcp 65001 >nul".to_string(),
        format!("call \"{}\" >nul", vcvars.display()),
        "if errorlevel 1 exit /b 1".to_string(),
        "set".to_string(),
    ]
    .join("\r\n")
        + "\r\n"
}

/// The variables to add to child processes so the MSVC tools are found: nothing when `cl` is already on PATH (an
/// "x64 Native Tools" prompt), else what `vcvars64.bat` sets. The lookups are injected so this is testable.
pub fn msvc_environment(
    cl_on_path: bool,
    vs_install: impl FnOnce() -> Option<PathBuf>,
    dump_env: impl FnOnce(&Path) -> Res<String>,
) -> Res<Vec<(String, String)>> {
    if cl_on_path {
        return Ok(Vec::new());
    }
    let vs = vs_install().ok_or(MSVC_MISSING)?;
    let env = parse_env_dump(&dump_env(&vcvars_path(&vs))?);
    if !env.iter().any(|(k, _)| k.eq_ignore_ascii_case("path")) {
        return Err(format!(
            "vcvars64.bat under {} did not produce an environment (no PATH was printed)",
            vs.display()
        ));
    }
    Ok(env)
}

/// Windows only (not compiled to run anywhere else): the newest Visual Studio with the x64 C++ tools, via vswhere.
fn find_vs_install() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from);
    let vswhere = pf.join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    let out = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
        .ok()?;
    parse_vswhere_install(&String::from_utf8_lossy(&out.stdout))
}

/// Runs `vcvars64.bat` in a throwaway cmd and returns the environment it ends with.
fn dump_msvc_env(vcvars: &Path) -> Res<String> {
    if !vcvars.is_file() {
        return Err(format!("{} does not exist", vcvars.display()));
    }
    let bat = std::env::temp_dir().join(format!("pyxee-msvc-env-{}.cmd", std::process::id()));
    std::fs::write(&bat, msvc_env_script(vcvars))
        .map_err(|e| format!("cannot write {}: {e}", bat.display()))?;
    let out = Command::new(&bat).output();
    let _ = std::fs::remove_file(&bat);
    let out = out.map_err(|e| format!("could not run vcvars64.bat: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("vcvars64.bat failed ({})", out.status))
    }
}

/// Builds the minimal static `FFmpeg` with `scripts/build-ffmpeg.sh` (skipped when it is current).
/// Windows: needs MSYS2 (`make`, `nasm`, `diffutils`) and the MSVC tools. When `cl` is not on PATH (a plain shell,
/// a CI step) the Visual Studio environment is imported with vswhere + `vcvars64.bat` for the build only.
fn ffmpeg(args: &[String]) -> Res<()> {
    let target = ffmpeg_target(args)?;
    let root = workspace_root();
    let prefix = ffmpeg_prefix(&root, target.as_deref())?;
    let script = root.join("scripts/build-ffmpeg.sh");
    let mut cmd;
    if let Some(target) = &target {
        // On Windows the NDK's own clang does the compiling; MSYS2 gives configure and make their shell.
        cmd = if cfg!(windows) {
            let mut c = Command::new(locate_bash(
                std::env::var("PYXEE_BASH").ok(),
                std::path::Path::is_file,
            )?);
            c.env("MSYS2_PATH_TYPE", "inherit")
                .env("CHERE_INVOKING", "1");
            c
        } else {
            Command::new("bash")
        };
        cmd.env("PYXEE_FF_TARGET", target)
            .env("PYXEE_FF_NDK", android_ndk()?)
            .env("PYXEE_FF_API", ANDROID_MIN_API.to_string());
    } else if cfg!(windows) {
        let msvc_env = msvc_environment(
            Command::new("cl").output().is_ok(),
            find_vs_install,
            dump_msvc_env,
        )?;
        let bash = locate_bash(std::env::var("PYXEE_BASH").ok(), std::path::Path::is_file)?;
        // Keep the MSVC tools on PATH inside MSYS2 (and its `link.exe` must not shadow MSVC's).
        let probe = format!(
            "for t in {}; do command -v $t >/dev/null || echo $t; done",
            MSYS2_TOOLS.join(" ")
        );
        let out = Command::new(&bash)
            .args(["-lc", &probe])
            .envs(msvc_env.iter().map(|(k, v)| (k, v)))
            .env("MSYS2_PATH_TYPE", "inherit")
            .output()
            .map_err(|e| format!("could not run {}: {e}", bash.display()))?;
        if let Some(e) = missing_tools_error(&String::from_utf8_lossy(&out.stdout)) {
            return Err(e);
        }
        cmd = Command::new(bash);
        cmd.envs(msvc_env.iter().map(|(k, v)| (k, v)))
            .env("MSYS2_PATH_TYPE", "inherit")
            .env("PYXEE_FF_TOOLCHAIN", "msvc")
            // A login shell starts in $HOME unless told otherwise.
            .env("CHERE_INVOKING", "1");
    } else {
        cmd = Command::new("bash");
    }
    cmd.args(bash_args(cfg!(windows), &script, &prefix));
    run(cmd.current_dir(&root), "build the minimal static FFmpeg")
}

/// Writes the Android app's DTOs (see `kotlin_dtos`).
fn kotlin_dtos() -> Res<()> {
    let root = workspace_root();
    let text = kotlin_dtos::generate_from(&root)?;
    let out = root.join(kotlin_dtos::OUTPUT);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {}", kotlin_dtos::OUTPUT);
    Ok(())
}

// ---------------------------------------------------------------------- network

fn get(url: &str) -> Res<Vec<u8>> {
    let agent: ureq::Agent = pyxee_net::agent_config()
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_per_read(Some(std::time::Duration::from_mins(2)))
        .build()
        .into();
    let resp = pyxee_net::retry_stale(|| agent.get(url).call()).map_err(|e| match e {
        ureq::Error::StatusCode(c) => format!("{url} answered HTTP {c}"),
        e => format!("could not reach {url}: {e}. Check your internet connection (and any proxy or firewall)."),
    })?;
    let mut bytes = Vec::new();
    resp.into_body()
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("download of {url} was interrupted: {e}"))?;
    Ok(bytes)
}

fn mb(bytes: &[u8]) -> String {
    format!("{:.1} MB", bytes.len() as f64 / 1_048_576.0)
}

/// Downloads `url` and refuses it unless its SHA-256 is exactly `expected`.
fn fetch_checked(label: &str, url: &str, expected: &str) -> Res<Vec<u8>> {
    println!("{label}: downloading {url}");
    let bytes = get(url)?;
    verify(label, &bytes, expected)?;
    println!(
        "{label}: {} downloaded, sha256 matches ({expected})",
        mb(&bytes)
    );
    Ok(bytes)
}

// ------------------------------------------------------------------------ tools

fn tools(args: &[String]) -> Res<()> {
    let mut update = false;
    let mut dir = workspace_root().join("crates/app/binaries");
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--update" => update = true,
            "--dir" => dir = PathBuf::from(it.next().ok_or("--dir needs a folder")?),
            other => return Err(format!("unknown option {other}")),
        }
    }

    let ytdlp = dir.join(format!("yt-dlp-{TRIPLE}.exe"));
    // A copy that is already here is kept (`--update` fetches the newest release again). It is for running Pyxee from
    // the source tree; no release build calls this, and nothing downloaded here is put in an installer or a zip.
    let present = std::fs::read(&ytdlp).is_ok_and(|b| is_windows_exe(&b));
    if present && !update {
        println!(
            "yt-dlp: already present ({}); `cargo xtask tools --update` fetches the newest release.",
            ytdlp.display()
        );
    } else {
        let tag = latest_ytdlp_tag()?;
        let base = ytdlp_release_base(&tag);
        println!("yt-dlp: the newest release is {tag}");
        let sums = String::from_utf8(get(&format!("{base}/SHA2-256SUMS"))?)
            .map_err(|_| format!("{base}/SHA2-256SUMS is not text"))?;
        let expected = parse_sums(&sums, "yt-dlp.exe")
            .ok_or_else(|| format!("yt-dlp {tag}: its SHA2-256SUMS has no line for yt-dlp.exe"))?;
        let bytes = fetch_checked(
            &format!("yt-dlp {tag}"),
            &format!("{base}/yt-dlp.exe"),
            &expected,
        )?;
        if !is_windows_exe(&bytes) {
            return Err("the yt-dlp download is not a Windows executable".into());
        }
        write_atomic(&ytdlp, &bytes)?;
        println!("yt-dlp: installed {}", ytdlp.display());
    }

    println!(
        "\nDone. A debug build of the app finds it in this folder; the installer and the portable zip do not include it."
    );
    Ok(())
}

// --------------------------------------------------------------------- installer

fn run(cmd: &mut Command, what: &str) -> Res<()> {
    println!("\n> {what}");
    let status = cmd
        .status()
        .map_err(|e| format!("could not run {what}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed ({status})"))
    }
}

fn npm() -> Command {
    Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
}

/// Where npm puts the Tauri CLI launcher for this repo.
#[must_use]
pub fn tauri_cli(root: &Path) -> PathBuf {
    root.join("ui/node_modules/.bin")
        .join(if cfg!(windows) { "tauri.cmd" } else { "tauri" })
}

// ---------------------------------------------------------------------- signing

fn signing_from_env() -> Res<Option<Signing>> {
    Signing::from_env(|k| std::env::var(k).ok())
}

fn signing_required() -> bool {
    std::env::var("PYXEE_REQUIRE_SIGNING").is_ok_and(|v| v.trim() == "1")
}

/// `PYXEE_SIGNTOOL`, else the newest signtool in the Windows SDK, else whatever is on PATH.
fn find_signtool() -> PathBuf {
    if let Some(p) = std::env::var_os("PYXEE_SIGNTOOL").filter(|p| !p.is_empty()) {
        return p.into();
    }
    let pf = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from);
    let kits = pf.join(r"Windows Kits\10\bin");
    let names: Vec<String> = std::fs::read_dir(&kits).map_or_default(|rd| {
        rd.flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    });
    release::newest_sdk(&names)
        .map(|n| kits.join(n).join("x64").join("signtool.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("signtool"))
}

/// `cargo xtask sign-file <file>`: signs one file. `tauri build` calls this for every file it signs (its
/// `signCommand`), so the certificate password is read from the environment here and never appears in a config.
fn sign_file(args: &[String]) -> Res<()> {
    let file = args.first().ok_or("usage: cargo xtask sign-file <file>")?;
    let signing = signing_from_env()?.ok_or(
        "no signing certificate is configured (PYXEE_SIGN_CERT_FILE or PYXEE_SIGN_THUMBPRINT)",
    )?;
    if let Cert::File { path, .. } = &signing.cert
        && !path.is_file()
    {
        return Err(format!(
            "the certificate file {} does not exist",
            path.display()
        ));
    }
    let argv = signing.signtool_args(Path::new(file));
    println!("signing: signtool {}", redacted(&argv).join(" "));
    let out = Command::new(find_signtool())
        .args(&argv)
        .output()
        .map_err(|e| format!("could not run signtool: {e}. Install the Windows SDK (signtool.exe) or set PYXEE_SIGNTOOL."))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "signtool failed ({}):\n{}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// Single-quotes `s` for a `PowerShell` command line.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The Authenticode status of `file` (`Valid`, `NotSigned`, `HashMismatch`, `NotTrusted`...).
fn signature_status(file: &Path) -> Res<String> {
    let script = format!(
        "(Get-AuthenticodeSignature -LiteralPath {}).Status",
        ps_quote(&file.to_string_lossy())
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Every file must verify as `Valid`; a build that was meant to be signed and is not is an error.
fn verify_signed(files: &[PathBuf]) -> Res<()> {
    for f in files {
        let status = signature_status(f)?;
        if status != "Valid" {
            return Err(format!(
                "{} is not validly signed (Authenticode status: {status}). A certificate that Windows does not trust (self-signed, or the chain is not installed) also reports this.",
                f.display()
            ));
        }
        println!("signed: {} (Valid)", f.display());
    }
    Ok(())
}

/// The bundle config for `tauri build`: the plain one, or (when signing) one that also makes Tauri call `sign-file`.
fn bundle_config(root: &Path, signing: Option<&Signing>) -> Res<PathBuf> {
    let base_path = root.join("crates/app/tauri.bundle.conf.json");
    if signing.is_none() {
        return Ok(base_path);
    }
    let text = std::fs::read_to_string(&base_path)
        .map_err(|e| format!("cannot read {}: {e}", base_path.display()))?;
    let base: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", base_path.display()))?;
    let me = std::env::current_exe().map_err(|e| format!("cannot find xtask itself: {e}"))?;
    let conf = signed_tauri_config(&base, &me);
    let out = root.join("target/signing/tauri.bundle.signed.conf.json");
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let pretty = serde_json::to_string_pretty(&conf).map_err(|e| e.to_string())?;
    std::fs::write(&out, pretty).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    Ok(out)
}

/// Prints the path of the bundle config `tauri build` should use: the plain one, or the signing one when a
/// certificate is configured (and an error when signing is required but nothing is configured).
fn signing_config() -> Res<()> {
    let signing = signing_from_env()?;
    if signing.is_none() {
        unsigned_notice(signing_required())?;
    }
    println!(
        "{}",
        bundle_config(&workspace_root(), signing.as_ref())?.display()
    );
    Ok(())
}

// ---------------------------------------------------------- installer and portable

struct Prepared {
    root: PathBuf,
    cli: PathBuf,
    signing: Option<Signing>,
}

/// `PYXEE_UI_READY=1` says the UI is already installed and built (the release workflow has just done both before it
/// calls `cargo xtask portable`), so `prepare` does not repeat `npm ci` and `npm run build`. Unset, empty or `0`: it
/// always does them, as it does on a developer's machine. `PYXEE_APP_BUILT` is read the same way: the program in
/// `target/release` is already built (by the installer build just before), so `cargo xtask portable` packs it as it is.
fn ui_ready(value: Option<std::ffi::OsString>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0")
}

/// What both packages need first: `FFmpeg` libraries, the built UI, the Tauri CLI, the signing setup.
fn prepare() -> Res<Prepared> {
    let root = workspace_root();
    let signing = signing_from_env()?;
    if signing.is_none() {
        unsigned_notice(signing_required())?;
    }
    ffmpeg(&[])?;
    if ui_ready(std::env::var_os("PYXEE_UI_READY")) {
        if !root.join("ui/dist/index.html").is_file() {
            return Err("PYXEE_UI_READY is set, but ui/dist/index.html is missing (run `npm run build --prefix ui` first)".into());
        }
        println!(
            "UI: already installed and built (PYXEE_UI_READY), not repeating npm ci and the build."
        );
    } else {
        run(
            npm().args(["ci", "--prefix", "ui"]).current_dir(&root),
            "npm ci (UI dependencies)",
        )?;
        run(
            npm()
                .args(["run", "build", "--prefix", "ui"])
                .current_dir(&root),
            "npm run build (UI)",
        )?;
    }
    // The Tauri CLI comes from the UI's npm dependencies (installed by `npm ci` above): no `cargo install`.
    let cli = tauri_cli(&root);
    if !cli.is_file() {
        return Err(format!(
            "the Tauri CLI was not found at {} (did `npm ci --prefix ui` succeed?)",
            cli.display()
        ));
    }
    Ok(Prepared { root, cli, signing })
}

fn installer() -> Res<()> {
    if !cfg!(windows) {
        return Err("the installer can only be built on Windows".into());
    }
    let p = prepare()?;
    let conf = bundle_config(&p.root, p.signing.as_ref())?;
    run(
        Command::new(&p.cli)
            .args(["build", "--bundles", BUNDLES, "--config"])
            .arg(&conf)
            .current_dir(p.root.join("crates/app")),
        "tauri build (the installer)",
    )?;
    let bundle = p.root.join("target/release/bundle");
    println!("\nInstallers are in {}:", bundle.display());
    let mut built = Vec::new();
    if let Ok(rd) = std::fs::read_dir(bundle.join("nsis")) {
        for e in rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "exe"))
        {
            println!("  {}", e.path().display());
            built.push(e.path());
        }
    }
    if p.signing.is_some() {
        verify_signed(&built)?;
    } else {
        println!(
            "\nThe installer is {}.",
            unsigned_notice(false).unwrap_or_default()
        );
    }
    Ok(())
}

/// The portable zip: `Pyxee.exe`, the licence texts, `portable.txt` (which turns on portable mode: the
/// data folder is `data\` beside the program) and a readme, all in one folder inside the zip.
fn portable() -> Res<()> {
    if !cfg!(windows) {
        return Err("the portable build can only be made on Windows".into());
    }
    let p = prepare()?;
    if ui_ready(std::env::var_os("PYXEE_APP_BUILT")) {
        // The release workflow has just built the installer, and with it this very program: building it again would
        // repeat the whole optimised build (minutes) for the same file. The workflow then checks that the zip and the
        // installer carry the same program.
        let exe = p.root.join("target/release/pyxee-app.exe");
        if !exe.is_file() {
            return Err(format!(
                "PYXEE_APP_BUILT is set, but {} is missing (build the installer first)",
                exe.display()
            ));
        }
        println!(
            "Program: already built (PYXEE_APP_BUILT), using {}.",
            exe.display()
        );
    } else {
        let conf = bundle_config(&p.root, p.signing.as_ref())?;
        run(
            Command::new(&p.cli)
                .args(["build", "--no-bundle", "--config"])
                .arg(&conf)
                .current_dir(p.root.join("crates/app")),
            "tauri build --no-bundle (the program, no installer)",
        )?;
    }
    let version = env!("CARGO_PKG_VERSION");
    let top = portable_folder_name(version);
    let out_dir = p.root.join("target/portable");
    let stage = out_dir.join(&top);
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)
        .map_err(|e| format!("cannot create {}: {e}", stage.display()))?;
    for e in portable_entries() {
        let dest = stage.join(e.name);
        if let Some(rel) = e.from {
            let src = p.root.join(rel);
            std::fs::copy(&src, &dest).map_err(|err| {
                format!(
                    "cannot copy {} for the portable zip: {err} (did the build above produce it?)",
                    src.display()
                )
            })?;
        } else {
            let body = if e.name == PORTABLE_MARKER {
                "This file turns on Pyxee's portable mode: the library, settings and logs are kept in the data folder next to Pyxee.exe. Delete it to use the normal per-user folder.\r\n"
            } else {
                PORTABLE_README
            };
            std::fs::write(&dest, body)
                .map_err(|err| format!("cannot write {}: {err}", dest.display()))?;
        }
    }
    // Only Pyxee.exe is signed (there is no other program in the zip).
    let exe = stage.join("Pyxee.exe");
    if p.signing.is_some() {
        // Tauri signs the program when it builds the installer: a program that is already validly signed is kept as it
        // is, so the zip and the installer carry the same file.
        if signature_status(&exe)? != "Valid" {
            sign_file(&[exe.to_string_lossy().into_owned()])?;
        }
        verify_signed(&[exe])?;
    } else {
        println!(
            "\nPyxee.exe is {}.",
            unsigned_notice(false).unwrap_or_default()
        );
    }
    let mut files = Vec::new();
    for e in portable_entries() {
        let path = stage.join(e.name);
        let bytes =
            std::fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        files.push((e.name.to_string(), bytes));
    }
    let zip = out_dir.join(portable_zip_name(version));
    write_zip(&zip, &top, &files)?;
    check_portable_entries(&top, &zip_names(&zip)?)?;
    let bytes = std::fs::read(&zip).map_err(|e| format!("cannot read {}: {e}", zip.display()))?;
    println!(
        "\nPortable build: {}  ({}, sha256 {})",
        zip.display(),
        mb(&bytes),
        sha256_hex(&bytes)
    );
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn ui_ready_only_for_a_real_value() {
        use super::*;
        use std::ffi::OsString;
        assert!(!ui_ready(None));
        assert!(!ui_ready(Some(OsString::new())));
        assert!(!ui_ready(Some(OsString::from("0"))));
        assert!(ui_ready(Some(OsString::from("1"))));
    }

    #[test]
    fn a_signed_checksum_list_verifies_with_the_public_key_and_not_after_a_change() {
        use ring::signature::{ED25519, KeyPair, UnparsedPublicKey};
        let seed = "07".repeat(32);
        let public = keypair_from_seed(&seed)
            .unwrap()
            .public_key()
            .as_ref()
            .to_vec();
        let sums = b"abc  Pyxee_1.0.0_x64-setup.exe\n";
        assert!(check_update_key(&seed, "").is_err());
        assert!(check_update_key(&seed, &"00".repeat(32)).is_err());
        assert!(check_update_key(&seed, &to_hex(&public)).is_ok());
        let sig = from_hex(&sign_hex(&seed, sums).unwrap()).unwrap();
        let key = UnparsedPublicKey::new(&ED25519, &public);
        assert!(key.verify(sums, &sig).is_ok());
        assert!(
            key.verify(b"abd  Pyxee_1.0.0_x64-setup.exe\n", &sig)
                .is_err()
        );
        assert!(keypair_from_seed("zz").is_err());
        assert!(keypair_from_seed(&"07".repeat(31)).is_err());
    }
    use super::*;

    const SUMS: &str = "AAAA1111  yt-dlp\nbbbb2222  yt-dlp.exe\ncccc3333 *tool-win64.zip\n\ndddd4444  tool-win64-shared.zip\n";

    #[test]
    fn finds_the_exact_file_in_a_checksum_list_in_both_formats() {
        assert_eq!(parse_sums(SUMS, "yt-dlp.exe").as_deref(), Some("bbbb2222"));
        assert_eq!(
            parse_sums(SUMS, "yt-dlp").as_deref(),
            Some("aaaa1111"),
            "lowercased, exact name only"
        );
        assert_eq!(
            parse_sums(SUMS, "tool-win64.zip").as_deref(),
            Some("cccc3333"),
            "binary-mode '*' prefix"
        );
        assert_eq!(
            parse_sums(SUMS, "tool-win64-shared.zip").as_deref(),
            Some("dddd4444")
        );
        assert_eq!(parse_sums(SUMS, "missing.zip"), None);
        assert_eq!(parse_sums("", "x"), None);
    }

    #[test]
    fn the_newest_release_tag_is_read_from_the_redirect_and_nothing_odd_gets_through() {
        for (location, tag) in [
            (
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.05",
                "2026.11.05",
            ),
            ("/yt-dlp/yt-dlp/releases/tag/2026.11.05/", "2026.11.05"),
            (
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.05.1",
                "2026.11.05.1",
            ),
        ] {
            assert_eq!(
                tag_from_location(location).as_deref(),
                Some(tag),
                "{location}"
            );
        }
        for bad in [
            "",
            "https://github.com/yt-dlp/yt-dlp/releases",
            "https://github.com/yt-dlp/yt-dlp/releases/tag/",
            "https://github.com/yt-dlp/yt-dlp/releases/tag/../x",
            "https://github.com/yt-dlp/yt-dlp/releases/tag/nightly",
            "https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.05?x=1",
            "https://github.com/yt-dlp/yt-dlp/releases/tag/2026110520261105202611052026110520261105",
        ] {
            assert_eq!(tag_from_location(bad), None, "{bad}");
        }
    }

    #[test]
    fn yt_dlp_is_downloaded_from_the_release_that_was_asked_for() {
        assert_eq!(
            ytdlp_release_base("2026.11.05"),
            "https://github.com/yt-dlp/yt-dlp/releases/download/2026.11.05"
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
    fn a_wrong_checksum_is_refused_with_both_hashes_in_the_message() {
        assert!(
            verify(
                "x",
                b"abc",
                "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
            )
            .is_ok(),
            "case-insensitive"
        );
        let err = verify("yt-dlp", b"abc", "deadbeef").unwrap_err();
        assert!(
            err.contains("deadbeef")
                && err.contains("ba7816bf")
                && err.contains("nothing was installed"),
            "{err}"
        );
    }

    #[test]
    fn the_tauri_cli_is_taken_from_the_ui_dependencies() {
        let p = tauri_cli(Path::new("repo"));
        assert!(
            p.starts_with("repo/ui/node_modules/.bin")
                || p.starts_with("repo\\ui\\node_modules\\.bin"),
            "{p:?}"
        );
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("tauri")
        );
    }

    #[test]
    fn ffmpeg_builds_for_this_computer_or_an_android_abi_and_nothing_else() {
        let args = |a: &[&str]| a.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(ffmpeg_target(&[]), Ok(None));
        assert_eq!(
            ffmpeg_target(&args(&["--target", "armv7-linux-androideabi"])),
            Ok(Some("armv7-linux-androideabi".into()))
        );
        assert!(ffmpeg_target(&args(&["--target", "aarch64-apple-ios"])).is_err());
        assert!(ffmpeg_target(&args(&["--target"])).is_err());
        assert!(ffmpeg_target(&args(&["aarch64-linux-android"])).is_err());
    }

    #[test]
    fn the_ffmpeg_api_level_is_the_apps_minimum() {
        // FFmpeg, the engine's Rust (linked in android/engine) and the app must agree on the
        // lowest API level: code built for a newer one fails to load on older phones.
        // Whole lines, trimmed: a Windows checkout may end them with CRLF.
        let has = |text: &str, line: String| text.lines().any(|l| l.trim() == line);
        assert!(
            has(
                include_str!("../../android/app/build.gradle.kts"),
                format!("minSdk = {ANDROID_MIN_API}")
            ),
            "android/app/build.gradle.kts: minSdk is not {ANDROID_MIN_API}"
        );
        assert!(
            has(
                include_str!("../../android/engine/build.gradle.kts"),
                format!("val minApi = {ANDROID_MIN_API}")
            ),
            "android/engine/build.gradle.kts: minApi is not {ANDROID_MIN_API}"
        );
    }

    #[test]
    fn the_host_triple_is_read_from_rustc_output() {
        let text = "rustc 1.91.1\nbinary: rustc\nhost: x86_64-pc-windows-msvc\nrelease: 1.91.1\n";
        assert_eq!(parse_host(text).as_deref(), Some("x86_64-pc-windows-msvc"));
        assert_eq!(parse_host("no host here"), None);
    }

    #[test]
    fn a_missing_msys2_is_explained_with_the_one_time_setup() {
        let missing = locate_bash(None, |_| false).unwrap_err();
        assert!(
            missing.contains("MSYS2")
                && missing.contains("winget install")
                && missing.contains("pacman"),
            "{missing}"
        );
        assert!(missing.contains("PYXEE_BASH"), "{missing}");
        // An explicit path is used as given, and found when it exists.
        let custom = locate_bash(Some(r"D:\tools\bash.exe".into()), |p| {
            p == Path::new(r"D:\tools\bash.exe")
        })
        .unwrap();
        assert_eq!(custom, PathBuf::from(r"D:\tools\bash.exe"));
        assert!(
            locate_bash(Some(r"D:\nope\bash.exe".into()), |_| false)
                .unwrap_err()
                .contains(r"D:\nope\bash.exe")
        );
    }

    #[test]
    fn missing_msys2_tools_are_named() {
        assert_eq!(
            missing_tools_error("\n"),
            None,
            "nothing printed means nothing is missing"
        );
        assert_eq!(
            missing_tools_error(
                "Copying skeleton files.\nThese files are for the users to personalise their msys2 experience.\n"
            ),
            None
        );
        let e = missing_tools_error("nasm\nmake\n").unwrap();
        assert!(e.contains("nasm, make") && e.contains("pacman"), "{e}");
    }

    #[test]
    fn on_windows_the_build_script_runs_in_a_login_shell_so_msys2_tools_are_on_path() {
        let (script, prefix) = (
            Path::new(r"D:\r\scripts\build-ffmpeg.sh"),
            Path::new(r"D:\r\target\ffmpeg\x"),
        );
        assert_eq!(
            bash_args(true, script, prefix),
            ["-l", "D:/r/scripts/build-ffmpeg.sh", "D:/r/target/ffmpeg/x"]
        );
        assert_eq!(
            bash_args(false, script, prefix),
            ["D:/r/scripts/build-ffmpeg.sh", "D:/r/target/ffmpeg/x"]
        );
    }

    #[test]
    fn bash_gets_forward_slashes() {
        assert_eq!(
            bash_path(Path::new(r"C:\repo\scripts\build.sh")),
            "C:/repo/scripts/build.sh"
        );
    }

    #[test]
    fn powershell_arguments_are_single_quoted_with_quotes_doubled() {
        assert_eq!(ps_quote(r"C:\a b\Pyxee.exe"), r"'C:\a b\Pyxee.exe'");
        assert_eq!(ps_quote("it's"), "'it''s'");
    }

    #[test]
    fn recognises_windows_executables() {
        assert!(is_windows_exe(b"MZ\x90\x00"));
        assert!(!is_windows_exe(b"<html>rate limited</html>"));
        assert!(!is_windows_exe(b""));
    }

    #[test]
    fn writing_replaces_the_file_without_leaving_partial_files() {
        let dir = std::env::temp_dir().join(format!("pyxee-xtask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("tool.exe");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("tool.exe")]);
    }

    #[test]
    fn vswhere_output_gives_the_first_non_empty_line() {
        assert_eq!(
            parse_vswhere_install(
                "\r\nC:\\Program Files\\Microsoft Visual Studio\\2022\\Enterprise\r\n"
            )
            .as_deref(),
            Some(Path::new(
                r"C:\Program Files\Microsoft Visual Studio\2022\Enterprise"
            ))
        );
        assert_eq!(parse_vswhere_install(""), None);
        assert_eq!(parse_vswhere_install("  \r\n\r\n"), None);
    }

    #[test]
    fn an_environment_dump_is_split_at_the_first_equals_sign() {
        let dump = "Path=C:\\VC\\bin;C:\\Windows\r\nINCLUDE=C:\\VC\\include\r\nodd=a=b\r\n=C:=C:\\work\r\nnot a variable\r\nEMPTY=\r\n";
        assert_eq!(
            parse_env_dump(dump),
            vec![
                ("Path".to_string(), r"C:\VC\bin;C:\Windows".to_string()),
                ("INCLUDE".to_string(), r"C:\VC\include".to_string()),
                ("odd".to_string(), "a=b".to_string()),
                ("EMPTY".to_string(), String::new()),
            ],
            "CRLF stripped, '=' inside a value kept, nameless and non-variable lines skipped"
        );
    }

    #[test]
    fn the_vcvars_script_is_quoted_and_prints_the_environment() {
        let vcvars = Path::new(
            r"C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvars64.bat",
        );
        let script = msvc_env_script(vcvars);
        let lines: Vec<&str> = script.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert!(
            lines.contains(&format!("call \"{}\" >nul", vcvars.display()).as_str()),
            "a path with spaces and parentheses must be quoted: {script}"
        );
        assert_eq!(
            lines.last(),
            Some(&"set"),
            "the environment is printed last"
        );
        assert!(
            lines.iter().any(|l| l.starts_with("if errorlevel 1")),
            "a failing vcvars64.bat must fail the script"
        );
    }

    const VS: &str = r"C:\Program Files\Microsoft Visual Studio\2022\Enterprise";

    #[test]
    fn vcvars_lives_under_vc_auxiliary_build() {
        let p = vcvars_path(Path::new(VS));
        let tail: Vec<_> = p.components().rev().take(4).collect();
        let names: Vec<String> = tail
            .iter()
            .rev()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["VC", "Auxiliary", "Build", "vcvars64.bat"]);
        assert!(p.starts_with(VS));
    }

    #[test]
    fn a_native_tools_prompt_is_left_alone() {
        let env = msvc_environment(
            true,
            || panic!("vswhere must not run when cl is already on PATH"),
            |_| panic!("vcvars must not run when cl is already on PATH"),
        );
        assert_eq!(env, Ok(Vec::new()));
    }

    #[test]
    fn a_plain_shell_gets_the_vcvars_environment() {
        // The GitHub Actions case: Visual Studio is installed but cl.exe is not on PATH.
        let env = msvc_environment(
            false,
            || Some(PathBuf::from(VS)),
            |vcvars| {
                assert_eq!(vcvars, vcvars_path(Path::new(VS)));
                Ok(
                    "Path=C:\\VC\\bin\\Hostx64\\x64;C:\\Windows\r\nINCLUDE=C:\\VC\\include\r\n"
                        .into(),
                )
            },
        )
        .expect("the environment is imported");
        assert!(
            env.iter()
                .any(|(k, v)| k == "Path" && v.contains(r"C:\VC\bin\Hostx64\x64"))
        );
        assert!(env.iter().any(|(k, _)| k == "INCLUDE"));
    }

    #[test]
    fn no_visual_studio_keeps_the_helpful_error() {
        let e = msvc_environment(false, || None, |_| panic!("nothing to run")).unwrap_err();
        assert!(e.contains("cl.exe") && e.contains("Native Tools"), "{e}");
    }

    #[test]
    fn a_vcvars_run_that_prints_no_path_is_an_error_not_a_silent_no_op() {
        for dump in ["", "INCLUDE=C:\\VC\\include\r\n"] {
            let e = msvc_environment(false, || Some(PathBuf::from(VS)), |_| Ok(dump.to_string()));
            assert!(e.is_err(), "dump {dump:?} must be refused");
        }
        let e = msvc_environment(false, || Some(PathBuf::from(VS)), |_| Err("boom".into()));
        assert_eq!(e, Err("boom".to_string()));
    }
}
