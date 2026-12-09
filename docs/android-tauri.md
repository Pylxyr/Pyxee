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
  lowers the volume (in the engine), unplugging headphones pauses. A partial wake lock is held only while playing.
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

## Build

CI builds the APKs on every push to `android` (`.github/workflows/android.yml`, which calls `android-build.yml`; the
`pyxee-android` artifact holds the three APKs and their checksums) and for every release (`release.yml`).

To build locally (Linux or macOS; JDK 17+, the Android SDK with NDK 29.0.14206865, Node 22, the pinned Rust):

```
rustup target add aarch64-linux-android armv7-linux-androideabi
export ANDROID_HOME=~/Android/Sdk NDK_HOME=$ANDROID_HOME/ndk/29.0.14206865 ANDROID_NDK_HOME=$NDK_HOME
cargo xtask ffmpeg --target aarch64-linux-android      # and armv7-linux-androideabi: LGPL-only, no programs
npm ci --prefix ui && npm run build --prefix ui
cd crates/app && ../../ui/node_modules/.bin/tauri android build --apk --target aarch64 --target armv7
```

`cargo xtask ffmpeg --target` builds the same minimal static FFmpeg as the desktop (`scripts/build-ffmpeg.sh`, the same
configure flags) with the NDK's clang for API 26. Clippy for an Android target needs the NDK's compilers in the
environment: `eval "$(scripts/android/ndk-env.sh aarch64-linux-android)"` sets them.

The Android project is `crates/app/gen/android` (made by `tauri android init`, then changed: Kotlin sources in
`app/src/main/java/dev/pyxee/app`, Kotlin unit tests in `app/src/test`). `compileSdk` and `targetSdk` are 37, `minSdk`
26 (`ANDROID_MIN_API` in xtask must agree; a test checks it).

## Signing

A release has APKs only when the repository has the release key, because an APK signed with another key cannot
update an installed one; without it the release is the desktop one alone, with a warning. Make the key once and keep it safe (losing it means users must uninstall to update):

```
keytool -genkeypair -v -keystore pyxee-release.jks -alias pyxee -keyalg RSA -keysize 4096 -validity 36500
base64 -w0 pyxee-release.jks > pyxee-release.jks.b64
```

Then add the repository secrets `PYXEE_ANDROID_KEYSTORE_BASE64` (the `.b64` file's text),
`PYXEE_ANDROID_KEYSTORE_PASSWORD` and `PYXEE_ANDROID_KEY_PASSWORD` (the same password). The alias is `pyxee`; a key made
with another alias needs a repository *variable* `PYXEE_ANDROID_KEY_ALIAS` (not a secret: a secret's value is hidden
everywhere in the logs). Without the secrets,
pushes to `android` still build APKs, signed with a throwaway debug key: they install, but one cannot update another.

After setting or changing the secrets, run **Actions** -> **Check Android key**: in about a minute it says whether the
key can sign, and if not, what is wrong (a password that does not open it, a base64 copy that is cut short, an alias
that is not in it). The release build checks the same before it starts building.

## Checks

- Every push: the desktop CI unchanged, Clippy for both Android targets, the Kotlin unit tests (audio-focus rules).
- The `emulator` job: the Rust tests built for `x86_64-linux-android` and run on an emulator
  (`scripts/android/adb-test-runner.sh`; doc-tests do not run cross-compiled), then a debug build of the app, x86_64
  only and never published, driven through adb and the WebView's DevTools socket (`scripts/android/emulator-check.mjs`):
  two songs pushed to the phone are listed and one plays, it keeps playing with the screen off, the media buttons pause,
  play and skip it, and the notification is there. Screenshots, logcat and dumps are the `emulator` artifact.

Only a real phone can confirm: the sound itself (the emulator's audio goes nowhere you can hear), a Bluetooth headset's
buttons and audio-focus behaviour with real calls and navigation apps, a manufacturer's battery saver leaving the
service alone, haptics, the refresh rate of the gestures, and YouTube from a phone's network.
