# Android UI toolkit bake-off: Jetpack Compose vs Flutter

Decided 2026-12-09: **Jetpack Compose.** The Flutter prototype has been discarded. This file is the record: what was
built, how it was measured, the numbers, and why.

## What was built

Both prototypes ran the same vertical slice over the same engine library, the real `libpyxee.so` built from
`crates/ffi`:

- **Home:** Explore shelves from YouTube Music in horizontal rows.
- **Search:** a text field and a result list. Tapping a result plays it.
- **Player:** a mini player that drags open into Now Playing, with a blurred cover backdrop, a seek bar fed by the
  engine's position events, and previous/toggle/next.
- **Grid:** 600 covers in a fixed 4-column grid. This is the scroll stress test.

How each prototype reached the engine:

| | Compose | Flutter |
|---|---|---|
| Binding | JNI (`dev.pyxee.engine.Native`) | `dart:ffi` over the C ABI (`pyxee_call`, `pyxee_next_event`) |
| Engine start | `Engine.get(context)` | `Engine.prepare(context)`, called from the Kotlin activity |
| Data | DTOs generated from the Rust (`cargo xtask kotlin-dtos`) and contract-tested | untyped `Map`s decoded from JSON |
| Events | one reader thread into `StateFlow`s | one reader isolate into `ValueNotifier`s |
| Calls | suspending functions on `Dispatchers.IO` | `Isolate.run` per call |

Both prototypes had the same visual treatment, deliberately unstyled. They were test rigs, not the app's design.

## Versions

| Toolkit | Versions |
|---|---|
| Compose | AGP 9.5.3, Gradle 9.9.3, Kotlin 2.5.0, Compose BOM 2026.12.00 |
| Flutter | Flutter 3.50.2 stable (Dart 3.14), AGP 9.3.1 (its template) |

Both apps compiled against SDK 37.2 and targeted 37, with minSdk 26.

## Method

Every measurement used a release build: R8 and no debugger for Compose, AOT for Flutter.

Before each run, the app's data was cleared, so every run started from the same empty library and queue. The
scripts and queries are in `bakeoff/`:

| Script | Measures |
|---|---|
| `phone.sh` | cold start, memory, scroll trace |
| `idle.sh` | CPU while playing |
| `scroll.sh` | the emulator version |
| `neutral.sql` | toolkit-neutral frame pacing |
| `frames.sql` | frame timeline |
| `gaps.sql`, `gapwork.sql` | where late buffers fall, and the frame work inside them |

### Measurements

- **Cold start:** `am start -W` TotalTime, 10 launches each.
- **Memory:** `dumpsys meminfo <package>` TOTAL PSS, read 10 s after launch on Home and again after the scroll test on
  Grid.
- **Smoothness:** a Perfetto trace of 16 fast flings over the grid (8 down, 8 up). The app was opened directly on Grid
  with a launch flag (`-e tab grid`), not by tapping. The phone's UI tree was never dumped, because that includes the
  status bar's notification text.
- **Playback CPU:** the app's own `/proc/<pid>/stat` utime+stime over 60 s, playing with Now Playing open, then over
  60 s in the background. This stood in for battery: `batterystats` would have listed every other app on the user's
  phone.

### Measuring smoothness fairly

The frame timeline (`actual_frame_timeline_slice`) sees Compose's frames but not Flutter's. Flutter renders into its
own SurfaceView, so the timeline has no frames for it at all.

The comparison therefore uses a **toolkit-neutral measure**: SurfaceFlinger's `setBuffer … hasBuffer=true` slice,
emitted for every buffer an app's layer hands to the compositor. Gaps between consecutive buffers are compared with
the vsync period, which is the median gap. Gaps over 100 ms count as the screen being still, not as dropped frames.
CPU per frame is the app's scheduled time over that window, divided by its buffers.

A buffer gap is not always jank, though. A UI that has nothing new to draw submits nothing. Compose shows this right
after each touch-down: the finger stops the fling, and nothing moves until it passes the touch slop. `gapwork.sql`
separates the two cases: a gap during which the app ran short frames that drew nothing is idle, and a gap containing
a long frame is a late one.

## Results

### POCO F7 Pro: the deciding numbers

The phone runs HyperOS 4 (OS4.0) on Android 17 (API 37). It has a Snapdragon SM8650 (arm64), 4 KB pages, and a
1440×3200 display at 120 Hz, so the vsync budget is 8.33 ms.

| | Compose | Flutter |
|---|---|---|
| Cold start, median (range) | **140 ms** (129–168) | 226 ms (206–272) |
| Memory on Home, PSS | **135 MB** | 230 MB |
| Memory on Grid after scrolling, PSS | **179 MB** | 224 MB |
| APK size, arm64 | **12.3 MB** | 27.5 MB |
| Frames delivered during the flings | 1273 | 1340 |
| Late frames | **1** (one 16.5 ms frame) | 2 at most (17.7 and 16.7 ms gaps; Flutter has no trace data to show whether they were idle) |
| Raw buffer gaps over 1.5 vsync | 20 (19 idle, see below) | 2 |
| CPU per frame | 4.51 ms | 4.47 ms |
| Frame timeline: p50 / p90 / p99 / max | 4.5 / 5.6 / 9.8 / 26.9 ms (Compose only) | not visible |
| CPU while playing, Now Playing open | **1.50 s/min** | 1.66 s/min |
| CPU while playing, in background | 1.49 s/min | **1.14 s/min** (see below) |

Both APKs contain the same 10.7 MB `libpyxee.so`. Flutter adds `libflutter.so` (11.3 MB) and the app's AOT code
(4.9 MB). Compose adds 2.4 MB of dex after R8.

**Compose's 20 raw buffer gaps.** 19 of them come right after a touch. In each, Compose ran 2–3 frame callbacks of
about 2 ms that drew nothing, so the user saw no stall. The 20th held one real 16.5 ms frame, the same one the frame
timeline reports as "App Deadline Missed".

**Background CPU.** The difference is in the prototype, not the toolkit. Per thread over 60 s in background, Compose
showed:

| Thread | CPU | What it is |
|---|---|---|
| `DefaultDispatch` | 770 ms | The engine's decoder. An unnamed Rust thread inherits the name of the Kotlin thread that started the engine. |
| `AudioTrack` | 350 ms | The audio callback. |
| Main thread | 190 ms | Recomposing on every position event while hidden. |
| Kotlin and Rust event threads | 170 ms | Reading and parsing those events. |

The prototype UI stays subscribed to position events while it can't be seen. Both fixes are architectural, and are
now on the checklist:
- the UI collects with the lifecycle (`collectAsStateWithLifecycle`);
- the engine sends position events only while something is listening.

### Emulator (Windows host, WHPX, 60 Hz virtual display): supporting only

| | Compose | Compose, AOT (`speed`) | Flutter |
|---|---|---|---|
| Cold start, median | 213 ms | n/a | 382 ms |
| Memory on Home, PSS (3 runs) | 109–120 MB | 113–117 MB | 160–164 MB |
| Missed vsyncs per scroll run | 15 / 19 / 10 | 12 / 15 / 15 | 15 / 20 / 40 |
| Worst stall | 34–65 ms | 34–52 ms | 82–100 ms |
| CPU per frame | ~12.1 ms | ~10.0 ms | ~8.8 ms |
| APK size, x86_64 | 14.7 MB | | 31.1 MB |

Almost all of Compose's frame-timeline "jank" on the emulator was *Prediction Error*. That's the emulator's vsync
prediction, not the app. The emulator renders through the host GPU behind a translation layer, so its frame numbers
only point in a direction. The phone decides.

The AOT column stands in for the Baseline Profile the real app will ship. Without one, Compose starts out partly
interpreted while Flutter ships fully AOT, which flatters Flutter early on.

### Build and integration

| | Compose | Flutter |
|---|---|---|
| Clean release build, including the arm64 Rust release build | 103–115 s | 40–57 s, reusing the engine AAR Gradle had already built (so not comparable) |
| Incremental build, UI change only | 9–34 s | 18–40 s |
| Engine binding | Generated typed DTOs, a strict cross-language contract test, typed suspending calls | Hand-written `dart:ffi` bindings over JSON `Map`s; Dart DTOs and their contract would be a second generator to maintain |
| Media3 MediaSessionService, notification, audio focus, becoming-noisy, resumption | Direct Kotlin | Kotlin either way, reached through platform channels or a plugin, with the engine shared across two runtimes |
| Edge-to-edge, predictive back, Material 3 Expressive, adaptive layouts | First-party Jetpack APIs | Framework approximations |
| Accessibility | Platform semantics directly | Bridged semantics tree |
| Tests | JVM unit tests, Compose UI tests, Macrobenchmark and Baseline Profiles, screenshot tests | Widget and integration tests; no Baseline Profile equivalent |

Not measured separately:

- **FFI call cost.** Both paths reach the same Rust `call`. The JNI hop and a `dart:ffi` call are both microseconds,
  against engine calls that are network- or disk-bound. Flutter's per-call `Isolate.run` adds more than that, which
  a long-lived worker isolate would remove.
- **TalkBack.** Not walked through for either prototype. Compose's semantics will be checked screen by screen in the
  real app (ANDROID_PORT.md, section 8).

## Decision

**Jetpack Compose.** On the device that matters:

- **Smoothness:** a tie. Both are essentially perfect at 120 Hz, at the same CPU per frame.
- **Start:** Compose is 38% faster.
- **Memory:** Compose uses 41% less on Home.
- **Size:** Compose's APK is 55% smaller.
- **Playback CPU:** slightly lower for Compose with the UI showing.

Everything the app must do as an Android music player is native Kotlin. In Compose it's one language and one runtime
next to the engine. Flutter's single advantage here, a shorter clean build, came from reusing the AAR and wouldn't
survive real platform work.

What happened to the code afterwards:

- **Discarded:** the Flutter prototype (`android-flutter/`, never committed to `main`) and its test app, which was
  uninstalled from the phone.
- **Kept, not yet in `main`:** `Engine.prepare`, which it needed and which `Engine.get` now uses.
- **Replaced later:** the Compose prototype under `android/app/.../proto/`, by the real app's screens.

## Findings that carry over to the real app

- **Name every engine thread** (`pyxee-decode`, `pyxee-audio`, …). Unnamed Rust threads take their spawner's name
  (`DefaultDispatch`), which hides the engine in traces.
- **Position events on demand.** The engine sends them only while a UI or the media session is listening, and the UI
  collects with the lifecycle.
- **Baseline Profile and startup profile.** Generate them with Macrobenchmark; the AOT run above shows what they're
  worth.
- **Measure with the neutral metric too.** The frame timeline can't see SurfaceView content such as video. The
  setBuffer pacing query works for every layer.
- **Phone access.** USB adb to this phone failed on two adb versions (connected, then "offline", writes terminated),
  but wireless debugging works. The user ran the pairing command themselves.
- **Installs need confirming on the phone.** HyperOS shows a confirmation for every adb install, so scripted installs
  have to allow for it (`INSTALL_FAILED_USER_RESTRICTED` on timeout).
