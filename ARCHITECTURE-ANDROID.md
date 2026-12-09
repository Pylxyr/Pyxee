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

`PlaybackService : MediaSessionService` runs a `MediaSession` whose player is `SessionPlayer`, a `ForwardingPlayer`
over `PyxeePlayer : SimpleBasePlayer`. The service creates the session in `onCreate`, at once, because a media
button or a resumption request may be waiting for it. It fetches the engine off the main thread (`Engine.get` opens
files), so `PyxeePlayer` takes the engine as a `Deferred`: it stays empty until the engine is there, and its commands
wait for it.

The UI doesn't go through the session, but `MainActivity` keeps a `MediaController` connected between `onStart` and
`onStop`. That connection is what creates the service when playback starts from the app, so Media3 can move it to
the foreground. When the activity stops, the controller is released; playback that is going on keeps the service
started.

### State

`PyxeePlayer.getState()` is built from `SessionView`, a pure mapping of the `Engine`'s latest snapshot (tested on the
JVM). `invalidateState()` runs whenever `engine.state` changes. It's collected on the main thread, which
`SimpleBasePlayer` requires. A freshly made player asks the engine for its state once, so it doesn't wait for the
next change.

- **Playlist:** one `MediaItem` per queue entry, with the entry id as `mediaId` plus title, artist, artwork URI and
  duration. The current index is the entry whose id is `state.current`.
- **Playback state:**

  | Engine state | Media3 state | `playWhenReady` |
  |---|---|---|
  | `Loading` or `Stalled` | `STATE_BUFFERING` | true |
  | `Playing` | `STATE_READY` | true |
  | `Paused` | `STATE_READY` | false |
  | `Idle` with an entry selected (restored, or stopped) | `STATE_READY` | false |
  | `Idle` with nothing selected (the queue ran out) | `STATE_ENDED` | false |
  | `Failed` | `STATE_IDLE`, with a `PlaybackException` that says why | false |
  | Empty queue | `STATE_IDLE` | false |

- **Position:** the content position is extrapolated from the snapshot while playing (elapsed realtime since the
  state arrived), so **the session needs no position ticks**. With only the notification showing, the engine sends
  none.

### Commands

`SessionCommands` holds the mapping as plain functions (tested on the JVM).

| Media3 command | Engine command |
|---|---|
| play / pause | `Resume` / `Pause` |
| seek within the song | `Seek {ms}` |
| seek to an item | `PlayEntry {id}` |
| next / previous (and the `MediaItem` variants) | `Next` / `Previous` |
| repeat / shuffle | `SetRepeat` / `SetShuffle` |
| stop | `Pause` |
| set media items (resumption only) | the engine's own entries only: `PlayEntry` and/or `Seek`; anything else refused |
| add, move, replace, remove items | refused: the queue is the engine's |

**Next and previous.** Media3's `seekToNext` and `seekToPrevious` (and their `MediaItem` variants) are final in
`BasePlayer`. They skip the seek, so it never reaches `handleSeek`, whenever the timeline has no next or previous
item. With shuffle, radio or autoplay, that is often the case even though the engine has a next song.
`SessionPlayer` overrides them on the `ForwardingPlayer` and sends them to the engine, which decides what next and
previous mean: shuffle, Up next, radio, and previous restarting a song after its first seconds.

The handlers return futures that complete once the engine has published a newer state, or after 2 s if nothing
changed. Media3 shows its placeholder until then.

**Who may do what** (`onConnectAsync`, the non-deprecated form in Media3 1.11): Media3's defaults apply. Trusted
controllers, meaning the system and apps allowed to control media, get every command; others get read access only.
Either way, `COMMAND_SET_MEDIA_ITEM` and `COMMAND_CHANGE_MEDIA_ITEMS` are taken away. The player has them only so the
session can apply playback resumption, which it does on the player directly, not through a controller.

### System surfaces

- **Notification and foreground service.** Media3's `DefaultMediaNotificationProvider` handles both. The service type
  is `mediaPlayback` (`FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_MEDIA_PLAYBACK`). Since Android 13, media-session
  notifications don't need `POST_NOTIFICATIONS` to show. The permission is still asked for in context, for the other
  notices: once, the first time music plays from the app, while the app is on screen. Confirm both on the phone.
- **Audio focus.** The engine plays through AAudio, which doesn't take focus, so `PlaybackFocus` takes it with the
  platform's `AudioFocusRequest` (minSdk 26 has it; usage MEDIA, content MUSIC, delayed gain accepted). It asks when
  the player's `playWhenReady` turns true, however playback was started. `FocusPolicy` (tested on the JVM) decides:

  | Event | Response |
  |---|---|
  | Request refused | Pause |
  | Request delayed (during a call) | Pause, and play when it is granted |
  | Permanent loss | Pause, and give the request up |
  | Transient loss | Pause, and resume when focus returns, unless the user paused or played meanwhile |
  | Transient loss, may duck | Nothing: since Android 8 (API 26) the system ducks by itself, because the request doesn't ask to pause instead (`setWillPauseWhenDucked(false)`) |
  | The user pauses | Give focus back. A pause the policy sent itself keeps the request, so it hears the gain |

- **Becoming noisy.** An `ACTION_AUDIO_BECOMING_NOISY` receiver is registered while playback is wanted (not
  exported; it's a system broadcast). It pauses when headphones are unplugged or Bluetooth drops, and cancels any
  pending resume.
- **Routes.** The output follows the route by itself. On the POCO F7 Pro, AAudio's legacy path rerouted between
  Bluetooth A2DP and the speaker within one stream (checked 2026-12-09). Where a stream does disconnect, the engine
  reopens it on the new route (`fault(DeviceNotAvailable, android) = Reopen`).
- **Resumption.** Media3's `MediaButtonReceiver` is declared, so a headset or Bluetooth button can start the service
  after the process has gone. When play is asked for with nothing loaded, `onPlaybackResumption` waits for the engine
  (which restores `session.json` while it starts) and returns its queue, the selected entry and the position. The
  session then sets those items on the player; `handleSetMediaItems` takes only the engine's own entry ids.
  - Not covered yet: the System UI's resume card after a reboot. Android asks a `MediaBrowserService` for its "recent"
    root, which Media3 answers only from a `MediaLibraryService`. Moving to `MediaLibraryService` (Auto needs it too)
    would cover it.
- **Task removed.** Swiping the app away from recents while paused stops the service. While playback is going on, it
  keeps playing. This is Media3's default, written out, with one difference: a song that is loading counts as
  playing. Media3 checks `isPlaying`, which is false while buffering, so a swipe during a song change would otherwise
  stop the music. HyperOS's behaviour gets its own test.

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
- **Doze and App Standby.** What Pyxee relies on, and what it avoids:
  - **While playing,** `PlaybackService` runs in the foreground (`mediaPlayback`), which keeps the process out of the
    background limits. The engine's own threads do the network work: opening the next song and fetching it ahead.
    There are no alarms, jobs or wake locks of Pyxee's own; AAudio keeps the audio path awake while a stream runs.
    To verify on the phone: `adb shell dumpsys deviceidle force-idle` while playing must not stop the music, nor the
    next song from loading. If it does, the foreground service's network access is what to look at, not a wake lock.
  - **While paused,** there's nothing to keep alive. The event reader waits in Rust (it wakes once a minute, and
    deferring that costs nothing), and fetch-ahead has nothing to do. The service leaves the foreground, so Doze and
    the standby buckets apply as to any app. That is intended.
  - **Network changes** (Wi-Fi ↔ mobile, a dropped connection) surface as failed requests. The engine's revival
    retries offline and rate-limited failures by itself.
  - **Gap: metered networks.** The engine holds back fetch-ahead on a metered connection
    (`fetch_ahead.set_metered`), but on Android nothing tells it: the FFI has no call for it yet. Needed: a call
    (`setMetered {on}`) fed by a `ConnectivityManager.NetworkCallback` on the default network's
    `NET_CAPABILITY_NOT_METERED`, registered for the life of the process.
  - **Downloads** (songs kept for offline, if that feature is kept) will be WorkManager jobs with network constraints
    (unmetered unless allowed, battery not low). Those run in Doze's maintenance windows and survive process death,
    which the engine's own threads do not.
- **HyperOS.** Tests to run: 30 minutes with the screen off, swiping from recents, and before and after battery
  "No restrictions". There's an in-app guide for the HyperOS settings, if the tests show they're needed.

## Testing

| Level | What |
|---|---|
| JVM unit | Engine flows, the DTO contract, the session mapping (`SessionView`, `SessionCommands`), the focus rules (`FocusPolicy`) |
| Instrumented | Media3 session behaviour: `MediaController` against the service |
| adb lifecycle | Play, background, screen off; swipe from recents; Bluetooth off and on; headset button; process kill then resume. Checked with `dumpsys media_session` and `dumpsys audio` (for our package only) |
| Macrobenchmark | Startup, scroll and Now Playing frame timing; Baseline Profile generation |
