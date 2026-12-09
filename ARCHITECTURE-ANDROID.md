# Pyxee for Android: architecture

How the native Android app is put together, and why. The desktop app (Tauri + Svelte) shares the same Rust core; this
note covers what is specific to the phone. Measurements come from BAKEOFF.md and ANDROID_PORT.md.

## Layers

```
 Compose UI (activity)  ──reads──►  Engine (Kotlin, one per process) ◄──reads/commands──  PyxeePlayer (Media3)
        │ commands                      │ JNI: start / call(name, JSON) / nextEvent          │
        └──────────────►────────────────┘                                                     ▼
                                   libpyxee.so (crates/ffi)                          MediaSession in PlaybackService
                                        │                                          (notification, lock screen, buttons,
                                   pyxee-runtime (engine, library, session,          Bluetooth, resumption, Auto later)
                                   caches, sources) ── cpal ── AAudio
```

The app runs as **one process**. The Rust engine is started once, by whichever component comes first:

| Who starts it | When |
|---|---|
| The activity | When the app is opened |
| `PlaybackService` | When a Bluetooth button or the system's playback resumption reaches a dead process |

Two clients use the engine. Neither one goes through the other:

- **The UI** reads the `Engine` flows directly. These carry the full state: queue, upcoming songs, revival, quality
  and the song's shape. Going through a `MediaController` would mean a binder round trip and a much thinner model.
- **The MediaSession** gets a Media3 `Player` that translates the engine's state into Media3's model and turns
  Media3's commands into engine commands. That's how system surfaces see Pyxee.

## Engine boundary

| Concern | Decision | Why |
|---|---|---|
| FFI | JNI, with method names and JSON arguments (`Native.call`), and one blocking `nextEvent` | One stable boundary of four functions. The DTOs are generated from the Rust (`cargo xtask kotlin-dtos`) and pinned by a contract fixture that the real engine writes. Adding a command needs no new JNI. |
| Threads | Calls run on `Dispatchers.IO`. One daemon thread, `pyxee-events`, waits in Rust on a condition variable. | No polling. When idle, the reader wakes about once a minute, which Doze tolerates. |
| Events | A bounded queue keeps only the newest snapshot of each kind, plus up to 32 notices. | A backgrounded app never builds up a backlog. |
| Position | Sent only while something collects `positionMs` (`positionEvents {on}`). Off 2 s after the last collector goes. | A playing app in the background: 1.49 → 0.85 s CPU/min. |
| Engine threads | Named within Linux's 15 bytes (`pyxee-engine`, `-load`, `-decode`, …) | Traces and `top -H` show the engine for what it is. |
| Log | Off unless asked for. Debug builds pass `logLevel: info`, which writes `files/logs/pyxee.log` and logcat (tag `pyxee`). | The privacy promise: a release build writes no log. |

## Playback service (Media3)

`PlaybackService : MediaSessionService` runs a `MediaSession` whose player is `PyxeePlayer : SimpleBasePlayer`.

### State

`PyxeePlayer.getState()` is built from the `Engine`'s latest snapshot, and `invalidateState()` runs whenever
`engine.state` changes. It's collected on the main thread, which `SimpleBasePlayer` requires.

- **Playlist:** one `MediaItem` per queue entry, with the entry id as `mediaId` plus title, artist, artwork URI and
  duration. The current index is the entry whose id is `state.current`.
- **Playback state:**

  | Engine state | Media3 state |
  |---|---|
  | `Loading` | `STATE_BUFFERING` |
  | `Playing` or `Paused` | `STATE_READY` |
  | `Idle` with a queue | `STATE_ENDED` |
  | `Idle` with nothing queued | `STATE_IDLE` |

  `playWhenReady` is true while loading or playing.
- **Position:** `PositionSupplier.getExtrapolating(positionMs, speed)` works from the snapshot. While playing,
  Media3 extrapolates the position from the snapshot on its own, so **the session needs no position ticks**. With
  only the notification showing, the engine sends none.

### Commands

| Media3 command | Engine command |
|---|---|
| play / pause | `Resume` / `Pause` |
| seek within the song | `Seek {ms}` |
| seek to an item | `PlayEntry {id}` |
| next / previous | `Next` / `Previous` |
| repeat / shuffle | `SetRepeat` / `SetShuffle` |
| stop | `Pause` |

The handlers return futures that complete when the engine has the command. The new state then arrives through the
event stream.

### System surfaces

- **Notification and foreground service.** Media3's `DefaultMediaNotificationProvider` handles both. The service type
  is `mediaPlayback` (`FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK`). Since Android 13, media-session
  notifications don't need `POST_NOTIFICATIONS` to show; the permission is still asked for in context, for the other
  notices. Confirm both on the phone.
- **Audio focus.** The engine plays through AAudio, which doesn't take focus, so the player takes it with
  `AudioFocusRequestCompat` (usage MEDIA, content MUSIC) when playback starts. On focus loss:

  | Loss | Response |
  |---|---|
  | Permanent | Pause |
  | Transient | Pause, and resume when focus returns, if the user didn't pause meanwhile |
  | Transient with ducking | Nothing: since Android 12 the system ducks media itself. Before that, lower the engine volume. |

- **Becoming noisy.** A receiver registered while playing pauses when headphones are unplugged or Bluetooth drops.
- **Routes.** The output follows the route by itself. On the POCO F7 Pro, AAudio's legacy path rerouted between
  Bluetooth A2DP and the speaker within one stream (checked 2026-12-09). Where a stream does disconnect, the engine
  reopens it on the new route (`fault(DeviceNotAvailable, android) = Reopen`).
- **Resumption.** `MediaSession.Callback.onPlaybackResumption` returns the engine's restored queue and position
  (`session.json`), so the system's media controls can resume after the process has gone.
- **Task removed.** Swiping the app away from recents while paused stops the service. While playing, it keeps
  playing; that is Media3's default, and HyperOS's behaviour gets its own test.

## Audio backend: cpal on AAudio (kept)

**Decision:** keep cpal 0.18 on AAudio, and don't adopt Oboe.

- **minSdk 26 has AAudio.** That removes Oboe's main reason to exist, its OpenSL ES fallback for older Android.
- **Latency doesn't matter for a music player.** What matters is reliability across routes, which is verified on the
  phone, plus the reopen path above.
- **Same output code on every platform.** Pyxee keeps the one cpal path it uses on desktop, with no C++ dependency
  and no second binding crate to maintain.
- **Known risk.** Early Android 8.0 (API 26) AAudio had bugs that Oboe works around by using OpenSL ES on 8.0. To
  check: play, pause, seek and a route change on an API 26 emulator image. If that fails, set a floor for AAudio
  there, rather than switching backends everywhere.

Not yet set: AAudio content type MUSIC. cpal doesn't expose it, and the platform reports `CONTENT_TYPE_UNKNOWN`. Its
only visible effect is on some OEM sound profiles. Look at a cpal patch upstream before working around it.

## Lifecycle and background

- **Process death.** The engine restores its queue and position from `session.json` at start. The UI and the session
  read the restored state.
- **Doze and App Standby.** While playing, the foreground service keeps network and CPU available. While paused
  there's no work: the reader waits, and fetch-ahead stops. Downloads will go through WorkManager with constraints.
- **HyperOS.** Tests to run: 30 minutes with the screen off, swiping from recents, and before and after battery
  "No restrictions". There's an in-app guide for the HyperOS settings, if the tests show they're needed.

## Testing

| Level | What |
|---|---|
| JVM unit | Engine flows, `PyxeePlayer` state mapping, the DTO contract |
| Instrumented | Media3 session behaviour: `MediaController` against the service |
| adb lifecycle | Play, background, screen off; swipe from recents; Bluetooth off and on; headset button; process kill then resume. Checked with `dumpsys media_session` and `dumpsys audio` (for our package only) |
| Macrobenchmark | Startup, scroll and Now Playing frame timing; Baseline Profile generation |
