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
- [ ] Device identified (model, Android/HyperOS, ABI, SoC, screen, refresh rate)
- [x] Skills used: listed below

### Installed on this PC (user-level)
| Tool | Version | Where |
|---|---|---|
| Android CLI (`android`) | 1.1.17123800 | `%LOCALAPPDATA%\AndroidCLI` (Google's installer) |
| Android SDK: platform 37.0, build-tools 37.0.0, platform-tools, emulator, NDK 30.0.16248370, system images 36.1 (16 KB pages) and 37.0 | latest stable | `%LOCALAPPDATA%\Android\Sdk` (`ANDROID_HOME`, user variable) |
| JDK (Eclipse Temurin) | 25.0.5.1+2 | `%LOCALAPPDATA%\Programs\jdk-25.0.5.1+2` (`JAVA_HOME`, user variable; zip checked against Adoptium's SHA-256) |
| Gradle | 9.9.3 | wrapper, `%USERPROFILE%\.gradle` (checksum pinned in `gradle-wrapper.properties`) |
| Rust targets | aarch64-linux-android, x86_64-linux-android | rustup (user) |
| Flutter | 3.50.0 stable | `C:\devlutter` (was already there) |
| User PATH additions | JDK `bin`, SDK `platform-tools` | user environment only |

### Skills used
android-cli (SDK, project template, devices), agp-9-upgrade (AGP 9 DSL: `androidComponents.sdkComponents`, built-in Kotlin), pyxee-checks; to come: edge-to-edge, navigation-3, navigation-event, adaptive, jetpack-compose-performance, android-profiler, testing-setup, android-jni-security, android-intent-security, android-permissions-security, r8-analyzer, and the Flutter/Dart skills for the bake-off prototype.

## 2. Explore and Tauri decoupling
- [x] Engine, sources, library, shell, app orchestration read; review findings confirmed or corrected
- [x] Tauri mobile removed (gen/android, capabilities/android.json, mobile entry point, cfg(mobile), Android workflow steps, the Svelte phone layout)
- [x] Tauri-free shared crate holding the orchestration: `crates/runtime` (engine, runner, session, library service, caches, logging, DTOs, and `api`, the one implementation of every engine-facing command); the desktop's Tauri commands are thin wrappers; bindings unchanged
- [x] CI: `cargo tree` of shared + FFI crates lists no `tauri*` (`scripts/check_tauri_free.py`)

## 3. Toolkit bake-off
- [ ] Compose prototype (vertical slice) over the real engine
- [ ] Flutter prototype (same slice) over the real engine
- [ ] Measurements (frames, start, size, memory, battery proxy, build time, FFI, tests, integration effort, TalkBack)
- [ ] Decision written; losing prototype discarded

## 4. Architecture
- [x] FFI layer: `crates/ffi` → `libpyxee.so`; C ABI (for `dart:ffi`) and JNI (`dev.pyxee.engine.Native`) over one core: start / call by name (JSON) / next event / free. Bounded event queue that keeps the newest snapshot per kind. End-to-end test against the real runtime (simulated output)
- [x] Kotlin DTOs generated from the Rust (`cargo xtask kotlin-dtos`, drift test); cross-language contract fixture from the real engine, decoded strictly in Kotlin tests
- [x] FFmpeg for the NDK built on Windows (arm64, x86_64) via `cargo xtask ffmpeg --target`; `libpyxee.so` 16 KB-aligned (LOAD align 0x4000), libc++ linked statically (no `libc++_shared.so`)
- [ ] Engine shape for a phone (service ownership, Doze, optimistic updates), audio backend decision (cpal/AAudio vs Oboe), architecture write-up
- [ ] Lifecycle survival tests (adb) + `dumpsys media_session` / `dumpsys audio`

## 5. Platform work
- [ ] FGS type, MediaSession, notification, lock screen, buttons, focus, noisy, resumption, POST_NOTIFICATIONS
- [ ] Edge-to-edge, predictive back
- [ ] MediaStore / SAF library
- [ ] WorkManager downloads; Doze and network changes
- [ ] Keystore-backed sign-ins; Auto Backup rules
- [ ] HyperOS: 30 min screen-off, swipe from recents, before/after exemption; in-app guide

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
- [ ] User docs: android.md, privacy.md, data-folder.md, README, linux.md fixes

## 8. Verification
- [ ] fmt, clippy, tests, Tauri-free check, Android builds, analyzer/lint, instrumented tests, lifecycle, frame timing
- [ ] Final report
