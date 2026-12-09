# Native Android app: checklist

Status: `[x]` done, `[ ]` open, `[!]` blocked (reason given). Updated as the work goes.

## 0. Docs split
- [x] Inventory and classify every doc (user / licence / maintainer)
- [x] `dev` branch (orphan) with the maintainer docs, pushed to origin, worktree at `../Pyxee-dev`
- [ ] Maintainer docs removed from `main`, every reference fixed
- [ ] CI check: dead relative links, moved paths reappearing
- [ ] Script tests, `bump_version.py --check`, UI tests after the move

## 1. Environment
- [ ] OS and shells checked; tools installed (listed below)
- [ ] Emulator acceleration checked
- [ ] Device identified (model, Android/HyperOS, ABI, SoC, screen, refresh rate)
- [ ] Skills used: listed below

### Installed on this PC (user-level)
| Tool | Version | Where |
|---|---|---|

## 2. Explore and Tauri decoupling
- [ ] Engine, sources, library, shell, app orchestration read; review findings confirmed or corrected
- [ ] Tauri mobile removed (gen/android, capabilities/android.json, mobile entry point, cfg(mobile), Android workflow steps)
- [ ] Tauri-free shared crate(s) holding the orchestration; desktop unchanged
- [ ] CI: `cargo tree` of shared + FFI crates lists no `tauri*`

## 3. Toolkit bake-off
- [ ] Compose prototype (vertical slice) over the real engine
- [ ] Flutter prototype (same slice) over the real engine
- [ ] Measurements (frames, start, size, memory, battery proxy, build time, FFI, tests, integration effort, TalkBack)
- [ ] Decision written; losing prototype discarded

## 4. Architecture
- [ ] FFI layer, engine shape for a phone, service ownership, audio backend, FFmpeg for the NDK (16 KB pages)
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
