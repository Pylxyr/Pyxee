# Android

Pyxee for Android is a native app (Jetpack Compose) on the same Rust engine as the Windows app: the same search and
streams, gapless playback, crossfade, automix, volume levelling, equalizer and synced lyrics. It runs on Android 8.0
(API 26) and later, on ARM phones: `arm64-v8a` (nearly every phone of the last ten years) and `armeabi-v7a` (older
32-bit ones).

## Install

Each release has three APKs. `Pyxee-<version>-universal.apk` runs on every phone; the `arm64-v8a` and `armeabi-v7a` ones
are smaller and run on that processor only. Open the file on the phone, or from a computer:

```
adb install -r Pyxee-<version>-universal.apk
```

Pyxee is not in the Play Store.

## Updating and signing

The app does not check for updates. Download the newer APK from the
[releases](https://github.com/Pylxyr/Pyxee/releases/latest) and install it over the old one: it keeps your library, as
long as both are signed with the same key. Release APKs are signed with the project's release key. An APK you build
yourself is signed with another key (or Android's debug key), so Android refuses to install it over a release: uninstall
first, which removes the app's data.

## Listening

Jump back in on Home lists the songs you played last; tap one to play from there, long-press it to manage it. Before you have played six songs, Home also shows YouTube Music's charts and its moods and genres; Search shows the moods and genres before you type. Only playlists YouTube Music made are shown there. Tap the search field on Home to start typing. Quick picks use one to three columns as the window grows. With six or more playlists, type part of a name in Library to filter on the phone. Tap the queue heading to return to the current song. Tap a timed lyric to seek.

## What is different on a phone

- **Looks.** Four looks to choose from in **Settings** (Liquid Glass, Bloom, Vinyl and Ink), with the colours taken from
  the cover, a true-black option, and light effects you can turn off. The lyrics can replace the cover on Now Playing.
- **Playing in the background.** A media-playback foreground service with a Media3 media session mirrors the engine: the
  notification, the lock screen, headset and Bluetooth buttons and watches control it. Pyxee's engine still decodes and
  plays; Media3 plays nothing itself. Swiping the app away from the recent apps keeps the music going if it is playing.
  A call or another app asking for audio pauses Pyxee and it plays on when they are done; a navigation prompt lowers its
  volume; unplugging headphones or losing a Bluetooth output pauses. From Android 13 the app asks for permission to show
  its notification, which the playback controls live in.
- **Mobile data.** The next song is fetched ahead of time only on an unmetered connection, unless **Settings** ->
  **Data** -> **Fetch ahead on mobile data** is on. See [privacy.md](privacy.md).
- **Backups.** Android's backup keeps your library and where you were in the queue (`library.db` and `session.json`)
  and nothing else.
- **Not in the Android app:** playing the music stored on the phone, Last.fm, SponsorBlock, the sleep timer, Spotify
  import, update checks, and the desktop's tray, Discord and yt-dlp. The Windows app has most of these.

## Playback limits

**Settings** > **Data** shows the last hour of player requests, refusals and retries for the current session. A countdown appears when background downloads pause. Kept songs remain available. The optional desktop helper and yt-dlp are absent on Android.
