<div align="center">

<img src="assets/logo/png/logo-1024.png" alt="Pyxee logo" width="150" />

# Pyxee

A gapless music player for Windows and Android (Linux is experimental) that plays music found online and the music on your PC or phone.

[![Latest release](https://img.shields.io/github/v/release/Pylxyr/Pyxee?include_prereleases&color=e8061f&label=release)](https://github.com/Pylxyr/Pyxee/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Pylxyr/Pyxee/total?color=111111&label=downloads)](https://github.com/Pylxyr/Pyxee/releases)
[![Platforms](https://img.shields.io/badge/platforms-Windows%2010%20%7C%2011%20%7C%20Android%208%2B%20%7C%20Linux%20(experimental)-111111)](#install)
[![CI](https://img.shields.io/github/actions/workflow/status/Pylxyr/Pyxee/ci.yml?branch=main&label=CI)](https://github.com/Pylxyr/Pyxee/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/github/license/Pylxyr/Pyxee?color=blue)](LICENSE)

[Download](https://github.com/Pylxyr/Pyxee/releases/latest) &nbsp;|&nbsp; [Features](#features) &nbsp;|&nbsp; [Install](#install) &nbsp;|&nbsp; [Getting started](docs/getting-started.md) &nbsp;|&nbsp; [Privacy](docs/privacy.md) &nbsp;|&nbsp; [Help](docs/troubleshooting.md) &nbsp;|&nbsp; [Credits](#credits)

</div>

<br />

<a href="docs/screenshots/real/home-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/home-1280-dark.webp" />
  <img src="docs/screenshots/real/home-1280-light.webp" alt="Pyxee's Home page: the sidebar with playlists, a banner carousel led by the last song, Your mixes made from your own listening, and the player along the bottom" width="1280" />
</picture></a>

<a href="docs/screenshots/real/now-playing-1280-light.webp"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/real/now-playing-1280-dark.webp" />
  <img src="docs/screenshots/real/now-playing-1280-light.webp" alt="Pyxee's Now Playing: the cover and the controls, with Up next, Lyrics and Related beside them" width="1280" />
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

<sub>Album art and artist images shown belong to their respective owners and appear only to show the app. More screenshots in [docs/screenshots](docs/screenshots).</sub>

> [!NOTE]
> Pyxee is a hobby project, not affiliated with YouTube or Google. It streams music from YouTube directly; [yt-dlp](https://github.com/yt-dlp/yt-dlp) is an optional fallback you can install from **Settings** -> **Updates**.

## Features

- **Find and play:** search songs, albums, artists and playlists; artist pages, Explore, charts and radios.
- **Your own music:** MP3, FLAC, Ogg, Opus, M4A, AAC and WAV from your folders, side by side with music online.
- **Sound:** gapless playback, crossfade and automix, volume levelling, a 10-band equalizer, tempo and pitch.
- **Lyrics:** synced line by line, or word by word when the lyrics have word timing.
- **Library:** likes, playlists and history, kept on your own computer; import a playlist from a YouTube or Deezer link, from Spotify, or from a file.
- **Look:** themes, light and dark, colours taken from the cover, and an optional video behind Now Playing.
- **Extras:** SponsorBlock, sleep timer, tray controls and mini player, Discord and Last.fm.

Discord, Last.fm, SponsorBlock, Spotify and the music video are off until you turn them on. See [what leaves your computer](docs/privacy.md).

## Install

### Windows

Windows 10 (22H2) or 11. Download `Pyxee_0.9.4_x64-setup.exe` from the [latest release](https://github.com/Pylxyr/Pyxee/releases/latest) and run it, or use the portable zip from the same page (it keeps everything in a `data` folder beside it). Pyxee updates itself from **Settings** -> **Updates**.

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

The first build takes about half an hour. For Debian, Ubuntu, Fedora and others, and for updating, see **[Pyxee on Linux](docs/linux.md)**.

## Documentation

- [Getting started](docs/getting-started.md): searching, the queue, **Settings** and updates.
- [What leaves your computer](docs/privacy.md): every service Pyxee talks to, and when.
- [If something goes wrong](docs/troubleshooting.md): the common problems and their fixes. Still stuck? [Open an issue](https://github.com/Pylxyr/Pyxee/issues).
- [Where Pyxee keeps its files](docs/data-folder.md) and the [security policy](SECURITY.md).
- For developers: [building and developing](docs/development.md), [releasing](docs/releasing.md), and how it works inside: [core](docs/core.md), [engine and sources](docs/engine.md), [library](docs/library.md), [interface](docs/ui.md), [Windows shell](docs/shell.md), [performance](docs/performance.md).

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

MIT (see [`LICENSE`](LICENSE)). FFmpeg is used under the LGPLv2.1; yt-dlp is not included and runs under its own licence if you install it. Full notices ship with every release. Security problems: [SECURITY.md](SECURITY.md).
