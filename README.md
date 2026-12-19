<div align="center">

<img src="assets/logo/png/logo-1024.png" alt="Pyxee logo" width="150" />

# Pyxee

A gapless music player for Windows and Android (Linux is experimental) that plays music found online, and the music on your PC.

[![Latest release](https://img.shields.io/github/v/release/Pylxyr/Pyxee?include_prereleases&color=e8061f&label=release)](https://github.com/Pylxyr/Pyxee/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Pylxyr/Pyxee/total?color=111111&label=downloads)](https://github.com/Pylxyr/Pyxee/releases)
[![Platforms](https://img.shields.io/badge/platforms-Windows%2010%20%7C%2011%20%7C%20Android%208%2B%20%7C%20Linux%20(experimental)-111111)](#install)
[![CI](https://img.shields.io/github/actions/workflow/status/Pylxyr/Pyxee/ci.yml?branch=main&label=CI)](https://github.com/Pylxyr/Pyxee/actions/workflows/ci.yml)
[![License: GPL-3.0-only](https://img.shields.io/github/license/Pylxyr/Pyxee?color=blue)](LICENSE)

[Download](https://github.com/Pylxyr/Pyxee/releases/latest) &nbsp;|&nbsp; [Features](#features) &nbsp;|&nbsp; [Install](#install) &nbsp;|&nbsp; [Getting started](docs/getting-started.md) &nbsp;|&nbsp; [Privacy](docs/privacy.md) &nbsp;|&nbsp; [Help](docs/troubleshooting.md) &nbsp;|&nbsp; [Credits](#credits)

</div>

## Screenshots

### Windows

<a href="docs/screenshots/real/home-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/home-1280-dark.webp" />
  <img src="docs/screenshots/real/home-1280-light.webp" alt="Pyxee's Home page: the sidebar with playlists, a banner carousel led by the last song, Your mixes made from your own listening, and the player along the bottom" width="1280" />
</picture></a>

<a href="docs/screenshots/real/now-playing-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/now-playing-1280-dark.webp" />
  <img src="docs/screenshots/real/now-playing-1280-light.webp" alt="Pyxee's Now Playing: the cover and the controls, with Up next, Lyrics and About beside them" width="1280" />
</picture></a>

<p>
<a href="docs/screenshots/real/explore-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/explore-1280-dark.webp" />
  <img src="docs/screenshots/real/explore-1280-light.webp" alt="Explore: mood and genre chips, radio stations from the artists you play, and picks based on a song you liked" width="32%" />
</picture></a>
<a href="docs/screenshots/real/lyrics-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/lyrics-1280-dark.webp" />
  <img src="docs/screenshots/real/lyrics-1280-light.webp" alt="Now Playing with the Lyrics tab open" width="32%" />
</picture></a>
<a href="docs/screenshots/real/settings-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/settings-1280-dark.webp" />
  <img src="docs/screenshots/real/settings-1280-light.webp" alt="Settings, Appearance: five dark and five light themes, with colours from the album art" width="32%" />
</picture></a>
</p>

### Android

<p>
<a href="docs/screenshots/android/home.webp"><img src="docs/screenshots/android/home.webp" alt="Pyxee on Android, Home: the last song played fills the top with Play and Radio, then more like that artist, with the player above the navigation bar" width="24%" /></a>
<a href="docs/screenshots/android/search.webp"><img src="docs/screenshots/android/search.webp" alt="Search: the search field above coloured cards for the moods and genres of YouTube Music" width="24%" /></a>
<a href="docs/screenshots/android/now-playing-glass.webp"><img src="docs/screenshots/android/now-playing-glass.webp" alt="Now Playing in the Liquid Glass look: the cover fills the top, a line of the lyrics, the moving seek line and glass controls" width="24%" /></a>
<a href="docs/screenshots/android/lyrics.webp"><img src="docs/screenshots/android/lyrics.webp" alt="Now Playing with the lyrics in place of the cover, the line being sung lit up" width="24%" /></a>
</p>
<p>
<a href="docs/screenshots/android/now-playing-bloom.webp"><img src="docs/screenshots/android/now-playing-bloom.webp" alt="Now Playing in the Bloom look: the cover in a soft rounded shape and tonal colours" width="24%" /></a>
<a href="docs/screenshots/android/now-playing-vinyl.webp"><img src="docs/screenshots/android/now-playing-vinyl.webp" alt="Now Playing in the Vinyl look: a turning record with the progress around its edge" width="24%" /></a>
<a href="docs/screenshots/android/now-playing-ink.webp"><img src="docs/screenshots/android/now-playing-ink.webp" alt="Now Playing in the Ink look: black, hairline borders and one colour" width="24%" /></a>
<a href="docs/screenshots/android/settings.webp"><img src="docs/screenshots/android/settings.webp" alt="Settings: the four looks shown as small previews, colour, true black and light effects" width="24%" /></a>
</p>

<sub>Taken from the current builds of both apps. Album art and artist images shown belong to their respective owners and appear only to show the app; the Android Now Playing screenshots play songs by NoCopyrightSounds. More screenshots in [docs/screenshots/real](docs/screenshots/real) and [docs/screenshots/android](docs/screenshots/android).</sub>

> [!NOTE]
> Pyxee is a hobby project, not affiliated with YouTube or Google. It streams music from YouTube directly; [yt-dlp](https://github.com/yt-dlp/yt-dlp) is an optional fallback you can install from **Settings** -> **Updates**.

## Features

- **Find and play:** search songs, albums, artists and playlists; artist pages, Explore, charts and radios.
- **Your own music (Windows):** MP3, FLAC, Ogg, Opus, M4A, AAC, WAV, AIFF and MKA from your folders, side by side with music online.
- **Sound:** gapless playback, crossfade and automix, volume levelling, a 10-band equalizer, tempo and pitch.
- **Lyrics:** synced line by line, or word by word when the lyrics have word timing.
- **Library:** likes, playlists, albums and history, kept on your own computer; import a playlist from a YouTube or Deezer link, from Spotify, or from a file.
- **Look:** themes, light and dark, colours taken from the cover, and an optional video behind Now Playing; on Android, four looks to choose from (Liquid Glass, Bloom, Vinyl and Ink).
- **Extras:** SponsorBlock, sleep timer, tray controls and mini player, Discord and Last.fm.
- **On Android:** the same engine (search, gapless playback, crossfade and automix, volume levelling, the equalizer, tempo and pitch, synced lyrics, likes and playlists) with an interface of its own. Not in the Android app: music stored on the phone, Last.fm, SponsorBlock, the sleep timer, Spotify import and update checks. See [docs/android.md](docs/android.md).

Discord, Last.fm, SponsorBlock, Spotify and the music video are off until you turn them on. See [what leaves your computer](docs/privacy.md).

## Install

### Windows

Windows 10 (22H2) or 11. Download `Pyxee_0.9.9_x64-setup.exe` from the [latest release](https://github.com/Pylxyr/Pyxee/releases/latest) and run it, or use the portable zip from the same page (it keeps everything in a `data` folder beside it). Pyxee updates itself from **Settings** -> **Updates**.

> [!TIP]
> The installer is not code-signed yet, so SmartScreen may warn you. Choose **More info**, then **Run anyway**.

### Android

Android 8.0 or later. Download `Pyxee-<version>-universal.apk` from the [latest release](https://github.com/Pylxyr/Pyxee/releases/latest) (or the smaller `arm64-v8a` one for most phones, `armeabi-v7a` for older 32-bit ones) and open it on the phone. Not in the Play Store. See [docs/android.md](docs/android.md).

### Linux (experimental)

> [!WARNING]
> Linux support is experimental. CI builds and tests Pyxee on Linux, but it gets far less day-to-day use than the Windows
> and Android apps, and parts of it (the tray, media keys, how it fits your desktop) may not work as well everywhere.
> Please report what you find.

Pyxee is built from source on your machine. On Arch Linux and CachyOS:

```
sudo pacman -S --needed base-devel git
git clone https://github.com/Pylxyr/Pyxee.git ~/Pyxee
cd ~/Pyxee/packaging/arch
makepkg -sic
```

The first build may take long. For Debian, Ubuntu, Fedora and others, and for updating, see **[Pyxee on Linux](docs/linux.md)**.

## Documentation

- [Getting started](docs/getting-started.md): searching, the queue, **Settings** and updates.
- [What leaves your computer](docs/privacy.md): every service Pyxee talks to, and when.
- [If something goes wrong](docs/troubleshooting.md): the common problems and their fixes. Still stuck? [Open an issue](https://github.com/Pylxyr/Pyxee/issues).
- [Where Pyxee keeps its files](docs/data-folder.md) and the [security policy](SECURITY.md).

## Credits

Pyxee is built with [Rust](https://www.rust-lang.org/), [Tauri](https://tauri.app/) and [Svelte](https://svelte.dev/), and stands on:

- [FFmpeg](https://ffmpeg.org) for decoding, [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) for tempo and pitch, and [ebur128](https://github.com/sdroege/ebur128) for loudness.
- [LRCLIB](https://lrclib.net) for lyrics and [SponsorBlock](https://sponsor.ajay.app) for the skipped segments.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp), optional and not included.
- On Android: [AndroidX Media3](https://github.com/androidx/media) for the media session and lock-screen controls, [AndroidX](https://developer.android.com/jetpack/androidx), and [rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier) for the phone's certificate store.
- [Figtree](https://github.com/erikdkennedy/figtree) (SIL OFL 1.1) for headings, song titles and lyrics.
- Ideas from [YumaPlayer](https://github.com/MuwMx/YumaPlayer) and [ArchiveTune](https://github.com/rukamori/ArchiveTune) (no code from either).

Everything else, with licences and the papers behind the audio and colour work: **[full credits](docs/credits.md)**.

## License

GPL-3.0-only (see [licensing](docs/licensing.md) and [`LICENSE`](LICENSE)). FFmpeg is used under the LGPLv2.1; yt-dlp is not included and runs under its own licence if you install it. Full notices ship with every release. Security problems: [SECURITY.md](SECURITY.md).
