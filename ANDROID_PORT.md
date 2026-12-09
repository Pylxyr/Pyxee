# Native Android app: checklist

Status: `[x]` done, `[ ]` open, `[!]` blocked (reason given). Updated as the work goes.

## 0. Docs split
- [x] Inventory and classify every doc (user / licence / maintainer)
- [x] `dev` branch (orphan) with the maintainer docs, pushed to origin, worktree at `../Pyxee-dev`
- [x] Maintainer docs removed from `main`, every reference fixed (main 7f45a16)
- [x] CI check: dead relative links, moved paths reappearing (`scripts/check_docs.py`, CI `scripts` job)
- [x] Script tests, `bump_version.py --check`, UI tests after the move

## 1. Environment
- [x] OS and shells checked (Windows 11 Pro 26300, PowerShell 5.1 + Git Bash; MSYS2 for FFmpeg); tools installed (listed below)
- [x] Emulator acceleration checked: WHPX installed and usable (`emulator -accel-check`); no BIOS or Windows feature changed
- [x] Device identified: POCO F7 Pro (24117RK2CG), HyperOS 4 (OS4.0) on Android 17 / API 37, Snapdragon SM8650, arm64-v8a, 4 KB pages, 1440×3200 at 120 Hz. Reached over wireless debugging (USB adb fails on this PC: connects, then "offline"); every adb install needs a tap on the phone
- [x] Skills used: listed below

### Installed on this PC (user-level)
| Tool | Version | Where |
|---|---|---|
| Android CLI (`android`) | 1.1.17123800 | `%LOCALAPPDATA%\AndroidCLI` (Google's installer) |
| Android SDK: platforms 37.0 and 37.2 (current libraries need compile SDK 37.1+), build-tools 37.0.0, platform-tools, emulator, NDK 30.0.16248370, system images 36.1 (16 KB pages) and 37.0 | latest stable | `%LOCALAPPDATA%\Android\Sdk` (`ANDROID_HOME`, user variable) |
| JDK (Eclipse Temurin) | 25.0.5.1+2 | `%LOCALAPPDATA%\Programs\jdk-25.0.5.1+2` (`JAVA_HOME`, user variable; zip checked against Adoptium's SHA-256) |
| Gradle | 9.9.3 | wrapper, `%USERPROFILE%\.gradle` (checksum pinned in `gradle-wrapper.properties`) |
| Rust targets | aarch64-linux-android, x86_64-linux-android | rustup (user) |
| Flutter | 3.50.2 stable (upgraded from 3.50.0; `flutter downgrade` undoes it) | `C:\dev\flutter` (was already there); used only for the bake-off |
| Pillow (Python) | 13.0.0 | `pip install --user`: screenshot crops and side-by-sides |
| trace_processor | Perfetto v59.1 | `%USERPROFILE%\.local\share\perfetto\prebuilts` (fetched by the android-profiler skill's pinned wrapper) |
| AVD `medium_phone` | Android 16, Google Play, x86_64 | `%USERPROFILE%\.android\avd` (`android emulator create medium_phone`) |
| User PATH additions | JDK `bin`, SDK `platform-tools` | user environment only |

### Skills used
android-cli (SDK, project template, devices, AVD), agp-9-upgrade (AGP 9 DSL: `androidComponents.sdkComponents`, built-in Kotlin, variant API), android-profiler (Perfetto recording and trace_processor queries for the bake-off), pyxee-checks; to come: edge-to-edge, navigation-3, navigation-event, adaptive, jetpack-compose-performance, android-profiler, testing-setup, android-jni-security, android-intent-security, android-permissions-security, r8-analyzer, and the Flutter/Dart skills for the bake-off prototype. Note: the Compose prototype was written without the Compose skills (throwaway rig); the real app loads each before the work it covers (edge-to-edge and navigation-3 for the shell, navigation-event for predictive back, jetpack-compose-performance before and while profiling screens, adaptive, testing-setup for the test and screenshot harness).

## 2. Explore and Tauri decoupling
- [x] Engine, sources, library, shell, app orchestration read; review findings confirmed or corrected
- [x] Tauri mobile removed (gen/android, capabilities/android.json, mobile entry point, cfg(mobile), Android workflow steps, the Svelte phone layout)
- [x] Tauri-free shared crate holding the orchestration: `crates/runtime` (engine, runner, session, library service, caches, logging, DTOs, and `api`, the one implementation of every engine-facing command); the desktop's Tauri commands are thin wrappers; bindings unchanged
- [x] CI: `cargo tree` of shared + FFI crates lists no `tauri*` (`scripts/check_tauri_free.py`)

## 3. Toolkit bake-off
- [x] Compose prototype (vertical slice) over the real engine (`android/app/.../proto`)
- [x] Flutter prototype (same slice) over the real engine (`dart:ffi` over the C ABI)
- [x] Measurements on the phone and the emulator (frames via a toolkit-neutral SurfaceFlinger metric, start, size, memory, playback CPU as the battery proxy, build time, integration effort); FFI cost and TalkBack reasoned, not measured: see BAKEOFF.md
- [x] Decision: **Jetpack Compose** (BAKEOFF.md); Flutter prototype discarded, its test app uninstalled from the phone

## 4. Architecture
- [x] FFI layer: `crates/ffi` → `libpyxee.so`; C ABI (for `dart:ffi`) and JNI (`dev.pyxee.engine.Native`) over one core: start / call by name (JSON) / next event / free. Bounded event queue that keeps the newest snapshot per kind. End-to-end test against the real runtime (simulated output)
- [x] Kotlin DTOs generated from the Rust (`cargo xtask kotlin-dtos`, drift test); cross-language contract fixture from the real engine, decoded strictly in Kotlin tests
- [x] FFmpeg for the NDK built on Windows (arm64, x86_64) via `cargo xtask ffmpeg --target`; `libpyxee.so` 16 KB-aligned (LOAD align 0x4000), libc++ linked statically (no `libc++_shared.so`)
- [x] Architecture write-up: ARCHITECTURE-ANDROID.md (one process; UI reads the engine, the MediaSession gets a SimpleBasePlayer adapter; position extrapolated for the session so no ticks; focus, noisy, routes, resumption, Doze)
- [x] Audio backend: cpal 0.18 on AAudio kept (minSdk 26 has AAudio; Oboe's fallback moot); route changes verified on the phone (Bluetooth A2DP ↔ speaker, seamless, legacy-path reroute); a disconnecting stream now reopens instead of pausing
- [ ] API 26 emulator check of AAudio (play, pause, seek, route) for early-8.0 AAudio bugs
- [x] Engine log on Android: opt-in `logLevel` at start (debug builds: info), mirrored to logcat tag `pyxee`
- [x] Every engine thread named within Linux's 15 bytes (`pyxee-engine`, `-load`, `-radio`, `-decode`, `-session`, `-sponsor`, `-prefetch`, `-sim`; `spawn_named` in runtime and audio)
- [x] Position events only while something listens: `positionEvents {on}` gates them in the FFI queue; the Kotlin `Engine` follows `positionMs`'s collectors (off 2 s after the last); UI collects with the lifecycle. Phone, playing in background: 1.49 → 0.82–0.86 s CPU/min
- [x] Native build per variant through the variant API (`CargoJniLibs`): each variant's jniLibs hold exactly the requested ABIs; the app filters its ABIs to the engine's
- [ ] Baseline Profile + startup profile (Macrobenchmark)
- [ ] Lifecycle survival tests (adb) + `dumpsys media_session` / `dumpsys audio`

## 5. Platform work
- [x] Playback service written (android-native 52178a7, 796b5fb): `PlaybackService` + `SessionPlayer` (next/previous to the engine) + `PyxeePlayer`; platform audio focus (`FocusPolicy`), noisy receiver, `onTaskRemoved`, `MediaButtonReceiver` + `onPlaybackResumption` + own-entries-only `handleSetMediaItems`, `onConnectAsync` without the change-items commands; manifest (FGS `mediaPlayback`, permissions, service and receiver); activity binds the service and asks for `POST_NOTIFICATIONS` on first play
  - Verified in a cloud session without the Android SDK: `SessionView`, `SessionCommands`, `FocusPolicy` and their 37 JVM tests compiled and passed with Kotlin 2.0.21 against a constants-only Media3 `Player` stub. **Not compiled:** everything touching Android or Media3 classes (service, focus, player, activity, manifest). First thing on the PC: `.\gradlew.bat :app:assembleDebug :app:testDebugUnitTest :app:lintDebug`
  - Android skills: none were available in that session; the edge-to-edge, navigation-event and android-permissions-security skills are still to be applied on the PC
- [ ] Device test (debug build): build, install, play; notification with title, artist, cover; play/pause, next, previous, seek from the notification and the lock screen
- [ ] Device test: next/previous from the notification with shuffle on, with radio, and at the queue's end with autoplay (must reach the engine)
- [ ] Device test: audio focus. Another player starts (permanent loss: pause, no resume); a voice-assistant prompt (transient: pause, then resume); a phone call while playing (pause, resume after); play pressed during the call (delayed, then plays); navigation prompt (ducks, no pause); pause during a transient loss, then gain (stays paused). Check with `dumpsys audio` (our package's focus stack)
- [ ] Device test: becoming noisy. Unplug wired headphones and turn off the Bluetooth headset while playing: pauses, and doesn't resume when they're back
- [ ] Device test: resumption. Kill the process (`adb shell am kill`) while paused, then the headset's play button: resumes the saved song at its position. Also after force-stop + the lock screen's controls. `dumpsys media_session` shows the session and the MediaButtonReceiver
- [ ] Device test: swipe from recents while playing (keeps playing), while paused (service stops, notification goes), while a song is loading (keeps playing)
- [ ] Device test: `POST_NOTIFICATIONS` prompt appears once, on the first play from the app (Android 13+), and the media notification shows even when refused
- [ ] Device test: the notification's tap opens the existing app (no second activity), from a cold process too
- [ ] Device test: an external controller (e.g. a Bluetooth car unit or `adb shell cmd media_session`) cannot replace the queue
- [ ] System UI resume card after a reboot: needs `MediaLibraryService` (the "recent" root); decide when Auto is planned
- [!] Edge-to-edge, predictive back. Blocked on the real shell: the Compose UI is still the bake-off prototype (to be replaced), and this note says the shell work loads the edge-to-edge, navigation-3 and navigation-event skills first, which a session without the SDK or the skills can't do. Already in place: `enableEdgeToEdge()`, `enableOnBackInvokedCallback="true"`. For the real shell: insets from `safeDrawing` (the prototype hard-codes a 56 dp bar and ignores the gesture or 3-button bar under the mini player), and Now Playing collapsing on a predictive back gesture with its progress
- [!] MediaStore / SAF library. Blocked on the engine: the FFI exposes no local-library calls (`LocalLibraryDto` already has Android fields, `picked` and `musicAccess`, from the Tauri mobile era), and SAF's `content://` files can't be opened by path, so the engine needs file descriptors from Kotlin (`ContentResolver.openFileDescriptor`, handed over through JNI). Also decide in the feature ranking (section 6) whether local files are in. Then: `READ_MEDIA_AUDIO` (API 33+) / `READ_EXTERNAL_STORAGE` (≤ 32) asked in context, a MediaStore scan, and SAF picks kept with `takePersistableUriPermission`
- [!] WorkManager downloads. Blocked on the feature ranking: the engine keeps played songs in its cache (`audioCache*` calls), but has no "download for offline" feature yet. If kept: a `CoroutineWorker` per song (or batch) with network and battery constraints, a foreground notification for long runs, and work-runtime from Google's Maven (version to check against VERSIONS.md)
- [x] Doze notes: ARCHITECTURE-ANDROID.md, "Lifecycle and background" (what runs while playing and paused, network changes, downloads)
- [ ] Metered networks: an FFI call `setMetered {on}`, fed by a `ConnectivityManager.NetworkCallback` (`NET_CAPABILITY_NOT_METERED`), so the engine's fetch-ahead rule works on Android
- [ ] Device test (Doze): `adb shell dumpsys deviceidle force-idle` while playing (music and the next song continue), then `unforce`; the same while paused, then play from the lock screen
- [!] Keystore-backed sign-ins. Blocked on the engine: the sign-ins (Spotify, Last.fm) and their vault (`crates/app/src/shell/vault.rs`, Windows Credential Manager) live in the desktop-only app crate, and the FFI exposes neither. Plan: move the vault behind a trait in a shared crate; on Android, a JNI-backed vault where Kotlin encrypts with an AES-GCM key generated in the Android Keystore (non-exportable) and stores the ciphertext in `no_backup/`. Decide in the feature ranking whether either sign-in comes to the phone
- [x] Auto Backup rules: an allowlist in `data_extraction_rules.xml` (Android 12+, cloud and device transfer) and `backup_rules.xml` (≤ 11), both now referenced from the manifest: `library.db` (+ `-wal`, `-shm`) and `session.json` only. Caches, the kept-songs index, logs, preferences and any future file stay on the phone. `BackupRulesTest` keeps the two files the same (android-native 07caa96)
- [ ] Device test (backup): `adb shell bmgr backupnow dev.pyxee.app.debug`, then uninstall and reinstall; liked songs, playlists and the queue come back, and nothing else (`run-as` listing of `files/`)
- [ ] HyperOS: 30 min screen-off, swipe from recents, before/after exemption
- [!] In-app guide for HyperOS's background settings. Waits on the HyperOS tests above (this note: a guide only if they show it's needed), and on the real UI

## 6. Features and design
- [ ] Ranked feature list (with reasons, cuts, desktop-only equivalents)
- [ ] Inspiration study
- [ ] Design direction + motion tokens
- [ ] Screens: Home, Search, Library, Playlist, Queue, mini player, Now Playing (+lyrics), Settings, Update
- [ ] Screenshot script + critique loop; recordings checked frame by frame

## 7. Distribution
- [ ] Release workflow: signed APK(s), SHA256SUMS, signature, attestation
- [ ] `bump_version.py` covers the Android version; monotonic versionCode
- [ ] In-app update (opt-in), verify, hand-off to the installer
- [ ] Android developer verification: register Pyxee's signing key so sideloaded installs need no "allow apps from unverified developers" (a 24-hour wait on the user's phone); confirm the current rules first. No Play Services involved
- [ ] User docs: android.md, privacy.md, data-folder.md, README, linux.md fixes

## 8. Verification
- [ ] fmt, clippy, tests, Tauri-free check, Android builds, analyzer/lint, instrumented tests, lifecycle, frame timing
- [ ] Final report
