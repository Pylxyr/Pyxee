# Decisions

## 2026-12-15 · Checkout

The original checkout is on android-native and its Git metadata is read-only here. A separate checkout at the verified public main 901dfa3 keeps the branch stack independent of the owner's work. CI restores and saves each static build separately so later job failures cannot discard it.

## 2026-12-15 · Listening first

Use the existing record artwork and a short history instead of adding an endless network feed. Preserve the four looks, private wallpapers and platform keyboard behaviour. A stationary wash costs no extra idle frames. Use measured browser numbers only for the mock UI.

## 2026-12-15 · Distribution

Owner approval covers Pyxee. Keep third-party licences and historical releases intact. Scope cargo-deny exceptions to the twelve workspace packages. Preserve the LGPL-only decoder configuration and ship the pinned source alongside future binaries for relinking. The repository already ships its build scripts. Verify the archive, notices and actual relink before release. No CLA.

## 2026-12-15 · Android

The release workflow selects ARM64 and ARMv7. Keep the local x86_64 emulator option and min SDK 26. Use existing Compose gestures, system motion and lazy lists with labelled alternatives. Keep per-song actions on the latest play. No third-party ports or added shaders. No attached device, emulator or existing screenshot tests. Verify visual fit and frame times on hardware before release.

## 2026-12-15 - Request budget

Count each direct player attempt, including retries and optional volume lookups. Sharing a successful resolution and looking up volume only on a miss protects the budget without delaying an already resolved song. Use a two-minute expiry margin, a 256 KiB opening range and 2 MiB subsequent ranges. A 12-second gap limits batch bursts. Server limits can still apply, especially on a shared IP. The Appendix arrived with blank context lines missing. Restoring those lines gave the three specified Git blob IDs before the subsequent work.

## 2026-12-15 - Public player fallback

Keep the two Vision profiles first, then TV within the existing three-attempt cap. Rest failing profiles for 2, 4, 8, 16 then 30 minutes and reset after success or two quiet hours. The weekly comparison reads primary shared client versions, IDs and JS requirements with Python AST. Historical VR versions remain deliberate probes. Check policy changes manually. No live player in CI.

The Windows source tree grew from 77 to 85 distinct cargo tree lines (prefix none, sorted unique). An in-process JS runtime avoids requiring a second desktop installation. Android needs target-specific bindgen because rquickjs-sys 0.15.0 ships no Android bindings. Its ARM64 source tree has 121 lines including build tools. Use the NDK libclang and sysroot. Verify Linux and ARMv7 on CI. Player compatibility remains unverified against a live service.

## 2026-12-15 - Optional helper

Keep rustypipe-botguard external and opt in for one desktop session. The published program uses Deno and JSDOM. The unpacked Windows x64 program is 42,729,472 bytes and Linux x64 is 46,849,416 bytes, compared with 150,987 bytes for both EJS scripts. The upstream v0.1.2 release offers desktop archives only. Pin hashes calculated from the upstream archives and the single executable in each, restrict extraction to that member via system tar, and keep installation separate from consent. These pins detect changes since review, without independently establishing authorship. No mobile download or automatic activation. No tokens on a bot check, access restriction or rate limit. Verify actual end-to-end playback with consent outside CI.

## 2026-12-15 - Final review

Keep Diagnostics visible without logging. Respect numeric and HTTP-date retry hints on direct player and media requests. A single additional dependency, httpdate, brings the Windows source tree to 86 distinct lines. Existing transfers can finish. A server hint is capped at one day.

## Open before release

Review phone screenshots and frame times, native desktop CPU and Linux behaviour. Validate ARMv7, the packaged notices and a decoder relink. Check compatibility with public playback and the optional helper outside CI. No live service test or automatic release was performed. The release draft assumes the next patch number, 0.9.8, without changing manifests.
