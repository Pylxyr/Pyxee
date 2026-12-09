# Development

Everything for building, running and testing Pyxee from source. Users: see the [README](../README.md) and [data-folder.md](data-folder.md); Linux: [linux.md](linux.md).

Rust (audio, queue, library) + Tauri 2 (WebView2) + Svelte/TypeScript/Tailwind UI.

Status: released (the [Releases page](https://github.com/Pylxyr/Pyxee/releases) has the current version). The audio, yt-dlp and
library parts are covered by automated tests that use local files and local servers, and CI runs them on Windows and Linux. What only a real
PC can show (YouTube itself, a real sound card, a real Windows profile) is checked with `scripts\check-windows.cmd`: see `engine.md` and
`library.md`. Set `PYXEE_SIM=1` to run the UI against the built-in simulator instead (developer builds only: a release build, and its UI bundle, have no simulator, mock backend, performance log or seek-fill modes; to build with them, use `cargo build --features dev-tools` and `VITE_PYXEE_DEV_TOOLS=1 npm run build --prefix ui`).

## Prerequisites (Windows)
Rust 1.100.1 (MSVC; `rust-toolchain.toml` selects it and rustup installs it on first use), Visual Studio Build Tools (C++ workload; it also compiles Signalsmith Stretch, which is C++; `.cargo/config.toml` passes MSVC `/Zc:__cplusplus`, without which MSVC 14.5x refuses the `ssstretch` crate's header), Node 22+ and the WebView2 runtime (preinstalled on Windows 11).
The Tauri CLI comes with the UI's npm packages, so there is nothing else to install (no `cargo install`, no long compile).

## Get yt-dlp (optional)
Pyxee plays and searches music without yt-dlp; it is only a fallback for when YouTube does not answer directly. Releases do not include it, and a build never runs one unless Settings > Updates > Use yt-dlp is on (`pyxee.useYtdlp`; off by default). For a debug build from the source tree (audio is decoded inside the app by a built-in libav, so no ffmpeg is needed or started):
```
cargo xtask tools            download yt-dlp
cargo xtask tools --update   refresh to the latest versions
```
This is for development only: it downloads yt-dlp from its official GitHub release, verifies it against the published SHA-256 checksum (nothing is
installed if it does not match) and puts it in `crates/app/binaries`. Development builds find it there automatically, but only use it while Settings > Updates > **Use yt-dlp** is on (off by default,
in development builds too). To use your own copy instead, set `PYXEE_YTDLP` to its path, or put `yt-dlp.exe` next to the app.

### Optional settings (environment variables)
**Developer builds only.** A release build has no Settings > Advanced, no `.env` file and ignores these variables (`vars_to_ignore` in `crates/app/src/lib.rs` removes them at start), so the app always runs with its built-in defaults; `tauri dev` and other debug builds read them from the environment.

| Variable | Effect |
|---|---|
| `PYXEE_YTDLP` | Path to `yt-dlp` (it still runs only while Settings > Updates > Use yt-dlp is on). |
| `PYXEE_YTDLP_PLAYER_CLIENT` | The `--extractor-args youtube:player_client=` value yt-dlp gets, for example `visionos` or `web_safari,mweb` (`default` and `-name` work as in yt-dlp). `none`: nothing is passed. Unset: `-tv_samsung` (yt-dlp's own list without the client whose stream URLs answer HTTP 403). Only letters, digits and `_ , - .` are accepted. |
| `PYXEE_JS_RUNTIME` | The JavaScript runtime passed to yt-dlp as `--js-runtimes`: `deno`, `node`, `quickjs` or `bun`, optionally `runtime:path` (a binary or its folder), or `none` to pass nothing. Unset: Deno, then Node, from `PATH`. |
| `PYXEE_COOKIES` | Path to a Netscape-format `cookies.txt`. A logged-in session is much less likely to get HTTP 429 or "sign in to confirm you're not a bot". yt-dlp may rewrite this file. A path that is not an existing file is ignored (with a warning). |
| `PYXEE_COOKIES_FROM_BROWSER` | yt-dlp's `BROWSER[+KEYRING][:PROFILE][::CONTAINER]`, e.g. `firefox`. Ignored if `PYXEE_COOKIES` is usable. Chromium browsers on Windows often lock their cookie store; an exported `cookies.txt` is more reliable. |
| `PYXEE_DIRECT_STREAMS` | `0`/`off`: every song's stream address is found by yt-dlp alone. Unset (the default): Pyxee asks YouTube's own `player` endpoint first and uses yt-dlp only when that gives nothing (see `engine.md`). |
| `PYXEE_STREAM_CLIENTS` | Comma list of client names (`VISIONOS,IOS,ANDROID_MUSIC`, any case) that narrows which `player` clients are tried for a song and in what order. Unset or empty: the whole ladder. A name that is not in `innertube::CLIENTS` is logged and skipped. `probeclients` prints the line that fits a network. |
| `PYXEE_LOG` | `error`, `warn`, `info`, `debug`, `trace`. Unset (the default) or `off`: logging is off, no log file or folder is made and Settings has no Diagnostics section. A panic still writes `logs/last-panic.txt`. |
| `PYXEE_DISCORD_CLIENT_ID` | Build time only: the Discord application ID (17 to 20 digits) baked into the build, which turns on Rich Presence ("Listening to Pyxee" with the current song). Unset: the feature is off. Not read at run time. See `shell.md`. |
| `PYXEE_LASTFM_API_KEY`, `PYXEE_LASTFM_API_SECRET` | Build time only: the Last.fm API account's key and shared secret (32 hex characters each, from <https://www.last.fm/api/account/create>) baked into the build, which makes Settings > "Scrobble what I play to Last.fm" work. Both unset: the toggle only says scrobbling is not available. Set both or neither. Not read at run time; never logged. |

yt-dlp runs (not the single direct requests to YouTube's own endpoints) are paced by the app (one run at a time, 1 s apart (a quarter of a second before something you are waiting for), at most 150 background runs an hour, 2 minutes of refusals after a rate limit, doubling each time it repeats, up to 30 minutes); see `engine.md`.

### yt-dlp and a JavaScript runtime (recommended, not required)
Recent yt-dlp prints a warning that YouTube extraction without an external JavaScript runtime is deprecated, and some
formats may disappear without one. This is yt-dlp's requirement, not Pyxee's: the app binary stays pure MSVC and does not
bundle, start or need a runtime itself. The `yt-dlp.exe` that `cargo xtask tools` (or Settings > Updates) downloads already contains yt-dlp's solver
scripts (EJS), so only a runtime is missing. Either of these silences the warning (see yt-dlp's
[EJS wiki page](https://github.com/yt-dlp/yt-dlp/wiki/EJS)):

* **Deno 2.x on `PATH`** (the one yt-dlp enables by default): `winget install DenoLand.Deno`, then open a new terminal (and
  sign out/in, or restart the app launcher, for the installed app to see the new `PATH`).
* **Node, which developers here already have**: nothing to configure. Pyxee starts yt-dlp with `--ignore-config`, so a
  `--js-runtimes` line in `%APPDATA%\yt-dlp\config` is **not** read by Pyxee's runs. Instead Pyxee looks for `deno`, then
  `node`, on `PATH` when it starts and passes `--js-runtimes deno` or `--js-runtimes node` itself (nothing is added when it
  finds neither). To choose another runtime or a path, set `PYXEE_JS_RUNTIME` (below). Needs a recent yt-dlp
  (`cargo xtask tools --update`); an old one rejects the option. Pyxee does not run the runtime to check its version.

`scripts\check-windows.cmd` reports which of these it found (`ytdlp-js-runtime`).

## Run
In PowerShell (use separate lines; PowerShell 5 has no `&&`). First time only: install the UI packages (and, if you want the search filters that need it, download yt-dlp).
```
npm install --prefix ui
cargo xtask tools
```
Then start the UI dev server and leave it running in one terminal:
```
npm run dev --prefix ui
```
and in a second terminal:
```
cd crates\app
..\..\ui\node_modules\.bin\tauri dev
```
Without Tauri, `npm run dev --prefix ui` also works in a browser against a built-in mock backend.

## Build the installer
```
cargo xtask installer
```
Builds the FFmpeg libraries if missing and the UI, then runs `tauri build` with `crates/app/tauri.bundle.conf.json`, which
bundles the licence notices (no yt-dlp: it is optional and installed from Settings > Updates), and makes the installer
download the WebView2 runtime when a machine lacks it. The NSIS installer (`.exe`) ends up in `target/release/bundle/`. Its icon and the two pictures it shows (`crates/app/icons/installer/header.bmp` and `sidebar.bmp`) come from the app icon: after changing `icons/icon.png`, run `python scripts/make_installer_art.py` (needs Pillow) and commit the result.
Until a code-signing certificate is configured they are unsigned, so Windows SmartScreen warns on first run: choose "More info", then "Run anyway". `cargo xtask portable` builds a portable zip (everything stays in a `data` folder beside `Pyxee.exe`). Both are described in `releasing.md`, which also says how signing is switched on.

## Release
On GitHub: **Actions -> Cut release -> Run workflow -> patch / minor / major**. It runs CI, bumps the version, tags, builds and tests the
installer, writes AI-assisted release notes and publishes. See `releasing.md`.

## Test
Run each line on its own (PowerShell 5 does not accept `&&`):
```
npm run check --prefix ui
npm test --prefix ui
npm run build --prefix ui          # Tauri embeds ui/dist
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```
`cargo test -p pyxee-app` regenerates the TypeScript types in `ui/src/lib/bindings` from the Rust types.

## Screenshots

`node scripts/shots/capture.mjs --shots` writes `docs/screenshots/<view>-<width>-<light|dark>.webp`: Home and Now Playing
at 1000, 1280, 1600 and 2560 px wide, in both colour schemes, with a demo song playing. It builds the UI with the demo
backend itself and drives Edge or Chrome without a window over the DevTools protocol (Node 22 or newer, nothing to
install; `--browser PATH` if neither is found). `--frames` runs the frame check in `docs/performance.md`.

`--layout [DIR]` opens nine views (Home, Explore, Library, Queue, an artist, a search, Settings, Now Playing, Lyrics) at
26 window sizes: 720p, 1080p, 1440p and 4K screens full, snapped to a half or a third and as a tall strip at the edge,
their ultrawide versions, 32:9 and the app's minimum (360 x 560), in CSS pixels after Windows' scaling and without the
taskbar. For each it prints what looks wrong: the page scrolling sideways, a control cut at the window's edge, a target
under 24 px, text cut without an ellipsis, the sidebar, page, player bar or queue overlapping, a page under 300 x 260 px,
text lines over 100 characters, cover tiles over 320 px. With DIR it also writes a screenshot of each. `--sizes` and
`--views` (comma-separated names) take a subset. The floating navigation bar on narrow windows and the Queue page's own
Now Playing card are reported as overlaps by design.

## Dependency checks
CI has a `deny` job (cargo-deny: advisories, licences and sources) and an `npm audit --omit=dev` step. Run them locally with `cargo deny --locked check advisories licenses sources` and `npm audit --omit=dev --prefix ui`.

* **Licences and sources: blocking.** Every crate must be under one of the licences listed in `deny.toml` (the ones `crates/app/licenses/THIRD_PARTY.txt` names), and must come from crates.io or the vendored `souvlaki` path. Adding a crate under another licence (a GPL one, say) fails the job until somebody has decided it is acceptable and added it to the list. `cargo deny --locked list` shows which licences are in use.

* **Advisories: blocking.** The `deny` job fails CI, and so a release, on a known vulnerability, and on an unmaintained or unsound crate that a Pyxee crate depends on directly. Baseline on 2026-12-06, after the move to Rust 1.100.1 and a refresh of both lockfiles (`cargo update`: 80 packages, all within their semver range, plus `lofty` 0.26): no vulnerabilities and no locked version is yanked, and cargo-deny 0.22.3 with its default settings reports `advisories ok`. Only with `unmaintained = "all"` does it list warnings (`paste` via `lofty`, `zbus_names`, `zvariant`, `zvariant_derive`); they come from crates `lofty` and `souvlaki` pull in and go away when those move. Tauri 2.13's move to GTK 0.22 removed the `glib` 0.18 soundness advisory and `proc-macro-error` from the list. `deny.toml` at the repository root pins this (`unmaintained = "workspace"`) because cargo-deny's built-in default differs between versions: without it the CI action failed on those transitive crates. To accept an advisory that cannot be fixed yet, add `ignore = ["RUSTSEC-YYYY-NNNN"]` to its `[advisories]` section, and say why in a comment.
* **Held back on purpose:** `windows-core` stays at 0.62.2 (0.100.0 exists and needs Rust 1.95): `cpal`, `tao`, `webview2-com` and `wry` all use 0.62.2, and the WebView2 interface types must come from the same version. `toml`/`toml_edit` 0.8/0.20 are pinned by `system-deps` and `generic-array` 0.14.7 by `crypto-common`, both inside Tauri's and RustCrypto's own stacks. On the UI side `typescript` stays on 6.0.3, because `svelte-check` 4.7.8 refuses 7.x.
* **npm audit: informational.** Zero vulnerabilities in all dependencies (runtime and dev) on 2026-11-22.

## Changing `session.json`, `shell.json` or `ui-prefs.json`

All carry a `version` (`pyxee_shell::schema`); a file without one is version 1. Adding a field with a default needs
nothing: the files are read with `#[serde(default)]` and unknown fields are ignored. For a change an older reader of the
same file cannot cope with (a field renamed, a value that means something else), raise `schema::CURRENT`, add a step to
`schema::MIGRATIONS` that turns a document of version `n` into version `n + 1`, and add a test with an old file. A file
from a newer release is set aside as `<file>.v<version>` and the app starts from defaults, so going back to an older
release never overwrites newer data.

`ui-prefs.json` (`pyxee_shell::uiprefs`) is a copy of the web view's `pyxee.*` `localStorage` entries so that appearance settings survive an update or a web view reset; its keys belong to the UI (`ui/src/lib/persist.ts`), so a new UI setting needs no change here, only a `persist.touch()` after it is written.

## Layout
`crates/core` queue + state machine (no I/O) · `crates/audio` decode, resample, gapless, output · `crates/sources` yt-dlp, local ·
`crates/library` SQLite library · `crates/net` HTTP defaults (certificate store, one retry for a stale connection) ·
`crates/app` Tauri glue (a library, `pyxee_app_lib`, with a thin desktop `main.rs`; `crates/app/gen/android` is the Android project) · `crates/spike` milestone 1 harness · `ui/` Svelte frontend · `xtask/` installer and portable builds (and the development yt-dlp download).
Settings > Updates checks for a newer Pyxee (GitHub releases, installer checked against `SHA256SUMS.txt`) and installs or updates yt-dlp in place (checksum-verified,
test-run, then swapped in; a failure changes nothing). A portable copy is updated by downloading the new zip instead.

## Checking a build on Windows
`scripts\check-windows.cmd` builds, runs every test, proves no ffmpeg process is ever started (a fake `ffmpeg.exe` sits first on `PATH` and logs
any attempt), and runs live YouTube checks of the real search / resolve / decode / seek / gapless path. It writes one report to
`pyxee-check\` (stream URLs, cookies and tokens, your user and computer name and your profile, AppData and Temp folders are redacted, and a self-test proves
that first in every run). The default run is the full one: formatting, clippy, every test (with `--locked`), the UI checks and the live YouTube checks; a live check that
cannot run (no FFmpeg libraries, rate limited) is a failure, not a skip, and any FAIL gives a non-zero exit code. Options: `-Installer` (also builds and inspects the installer and the portable zip), `-Ci` (replays the release workflow's portable step the way a clean runner meets it, including MSYS2's first-ever login),
`-UpdateYtdlp`, `-SelfTest` (only the redaction test), and, not recommended, `-SkipTests` / `-SkipLive` (a run with either does not prove the build), `-CookieFile <cookies.txt>`, `-CookieBrowser firefox`, `-Manual` (answer y/n for things to try in the
app) and `-AnalyzeLog` (summarise the app's own log). Details: the comment block at the top of `scripts\check-windows.ps1`. To measure idle CPU, GPU and memory while Pyxee is hidden, see `docs/measuring.md`.

## Android

The phone app is built from the same workspace: see [android.md](android.md) for the toolchain, the build, the emulator
checks and what is different on a phone. Desktop-only parts are behind `cfg(desktop)` (Tauri's own cfg) and the
desktop target section of `crates/app/Cargo.toml`.

## Linux

The whole workspace builds, passes clippy and passes its tests on Linux (the `linux` job in CI). Windows-only code
(WebView2 power handling, the working-set trim, the installer, the tray buttons) is behind `cfg(windows)`.

System packages (Arch: `pacman -S --needed base-devel git nasm webkit2gtk-4.1 gtk3 libayatana-appindicator alsa-lib
librsvg openssl`; Debian/Ubuntu: `apt install pkg-config nasm make libwebkit2gtk-4.1-dev libgtk-3-dev
libayatana-appindicator3-dev librsvg2-dev libasound2-dev libdbus-1-dev libssl-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libxdo-dev`). Then:

```
npm ci --prefix ui && npm run build --prefix ui   # Tauri embeds ui/dist
cargo xtask ffmpeg                                # the minimal static FFmpeg, once (needs git, make, nasm, gcc)
cargo test --workspace
cargo run -p pyxee-app --features tauri/custom-protocol
```
`tauri/custom-protocol` makes the program show the built page; without it a plain `cargo build` loads `localhost`.

Every release build (`release` profile: the Windows installer and portable zip) is compiled for speed: `opt-level = 3`,
whole-program optimisation (`lto = "fat"`) and one code-generation unit, with `panic = "unwind"` (the audio code catches
panics). That makes the build slow: for trying something in an optimised build, `cargo build --profile release-quick`
skips the whole-program step. The Linux package (`packaging/arch/PKGBUILD`) uses `--profile release-linux` (the same,
with symbols stripped) with `RUSTFLAGS="-C target-cpu=<_march>"`, and builds FFmpeg with `PYXEE_FF_MARCH=<_march>` (see
`scripts/build-ffmpeg.sh`). The installer sets no `target-cpu`: it has to run on any x86-64 PC.
`tauri build` on Linux does not work yet: `tauri.conf.json` lists only the `nsis` bundle.

## Probing the stream clients

YouTube changes which of its app clients it serves without notice. `probeclients` asks as every client in
`innertube::CLIENTS` for two songs and tries the stream each one picks, at its first byte and at one from its middle:

```
cargo run --release -p pyxee-spike --bin probeclients
cargo run --release -p pyxee-spike --bin probeclients -- --id <video id> --only IOS,VISIONOS --out target/report.md
cargo run --release -p pyxee-spike --bin probeclients -- --no-visitor --out target/without-visitor.md
```

Requests are made as a visitor (see `engine.md`); `--no-visitor` leaves the visitor id out, so two runs show what it changes.

It makes 3 requests per client and song (about 160 for the defaults) one second apart, and writes a Markdown report
(default `target/probe-report.md`, a folder git ignores, so a report is never committed by accident) with a PASS / PARTIAL / FAIL verdict per client, why the others failed (cipher needed, only
the preview, 403 from the media host, the error message of an HTTP 400, ...), what each answer's `streamingData` holds (so an
answer with no addresses shows whether it is SABR), how many songs every client was asked to prove it is not a bot for,
whether `loudnessDb` was reported, and the `PYXEE_STREAM_CLIENTS` line to use. No stream address, cookie or IP address is written. Exit code 1 if no client passes.
