# Android

Pyxee runs on Android 8.0 (API 26) and later, on ARM phones: `arm64-v8a` (nearly every phone of the last ten years) and
`armeabi-v7a` (older 32-bit ones). It is the same app as on the desktop: the Rust engine, the library and the Svelte
interface, in a Tauri 2 Android shell with a small Kotlin plugin for what only Android does.

## Install

Each release has three APKs. `Pyxee-<version>-universal.apk` runs on every phone; the `arm64-v8a` and `armeabi-v7a` ones
are smaller and run on that processor only. Open the file on the phone, or from a computer:

```
adb install -r Pyxee-<version>-universal.apk
```

A newer APK installs over an older one and keeps the library, as long as both are signed with the release key (see
Signing). Pyxee is not in the Play Store.

## What is different on a phone

- **Playing in the background.** A media-playback foreground service (`PlaybackService.kt`) with a Media3 media session
  (`EnginePlayer.kt`) mirrors the engine: the notification, the lock screen, headset buttons and watches control it.
  Pyxee's engine still decodes and plays; Media3 plays nothing itself. Audio focus: a call pauses, a navigation prompt
  lowers the volume (in the engine), unplugging headphones pauses and plugging them (or connecting earbuds) back in
  plays on. A partial wake lock is held only while playing.
- **Songs on the phone.** Library -> On this device -> **Allow access to music** (`READ_MEDIA_AUDIO`, or storage before
  Android 13) lists the phone's music from its media store; **Add from files** opens the system's picker for anything
  else. Both are `content://` addresses (`crates/sources/src/content.rs`), opened through the content resolver.
- **Mobile data.** Fetching ahead (the next song before it starts, automix and loudness measuring of upcoming songs, the
  video behind Now Playing) waits for an unmetered connection unless **Settings** -> **Phone** -> **Fetch ahead on
  mobile data** is on. See [privacy.md](privacy.md).
- **The layout.** The narrow layout, made for fingers: 48 dp targets, the system bars' insets, no hover-only controls,
  the player sheet pulled up from the bar at the bottom (the page behind it steps back while it moves), the song in that
  bar swiped aside for the next or previous one, pages pushed and popped, short vibrations when a gesture takes effect,
  and Android's predictive Back: it closes a sheet, then Now Playing, then goes from something opened (a playlist, an
  artist, results) to the page before, and from Explore, Library or Queue to Home; from Home the app goes to the
  background and the music plays on.
- **Not on a phone:** the tray, autostart, the single-instance lock, Discord, the Windows notification-area buttons,
  the output-device picker, the self-updater and yt-dlp. Their settings are hidden.
