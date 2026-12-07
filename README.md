<div align="center">

<img src="assets/logo/png/logo-1024.png" alt="Pyxee logo" width="150" />

# Pyxee

A gapless music player for Windows and Linux that plays music found online and the music on your PC.

[![Latest release](https://img.shields.io/github/v/release/Pylxyr/Pyxee?include_prereleases&color=e8061f&label=release)](https://github.com/Pylxyr/Pyxee/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Pylxyr/Pyxee/total?color=111111&label=downloads)](https://github.com/Pylxyr/Pyxee/releases)
[![Platforms](https://img.shields.io/badge/platforms-Windows%2010%20%7C%2011%20%7C%20Linux-111111)](#install)
[![CI](https://img.shields.io/github/actions/workflow/status/Pylxyr/Pyxee/ci.yml?branch=main&label=CI)](https://github.com/Pylxyr/Pyxee/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/github/license/Pylxyr/Pyxee?color=blue)](LICENSE)

[Download](https://github.com/Pylxyr/Pyxee/releases/latest) &nbsp;|&nbsp; [Features](#features) &nbsp;|&nbsp; [Credits](#credits) &nbsp;|&nbsp; [Install](#install) &nbsp;|&nbsp; [Getting started](docs/getting-started.md) &nbsp;|&nbsp; [Privacy](docs/privacy.md) &nbsp;|&nbsp; [Help](docs/troubleshooting.md) &nbsp;|&nbsp; [Documentation](#documentation)

</div>

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/home-1280-dark.webp" />
  <img src="docs/screenshots/home-1280-light.webp" alt="Pyxee's Home page: the song playing over its cover colours, Recently played below, and the player along the bottom" width="1280" />
</picture>

More at 1000, 1280, 1600 and 2560 px wide, light and dark, Home and Now Playing: [docs/screenshots](docs/screenshots).

> [!NOTE]
> Pyxee is a hobby project and is not affiliated with YouTube or Google. It finds and streams music from YouTube itself. The open-source tool [yt-dlp](https://github.com/yt-dlp/yt-dlp) is optional and not included: install it from Settings > Updates and turn on **Use yt-dlp** (off by default, so a yt-dlp that is already on your PC is not used by surprise) to add a fallback for when YouTube does not answer directly.

## Features

| Feature | Description |
|---|---|
| **Search** | Find songs, videos, artists and playlists, and add them to your queue. |
| **Artist pages** | **Go to artist** (in a song's menu) opens the artist's YouTube Music page: top songs, albums, singles, videos, playlists, similar artists and a biography. Play, Shuffle and Mix (a radio) start with their top songs; an album or single opens a page of its songs. |
| **Gapless playback** | Queue songs up and let them play, one into the next. |
| **Crossfade** | Optional: one song fades out as the next fades in (**Settings** -> **Playback**, 2 to 12 seconds). Off by default. |
| **Even out the volume** | Brings songs to a common loudness (**Settings** -> **Playback**, four targets). Pyxee measures each song (EBU R128) and until then uses the loudness YouTube states or the file's ReplayGain tag. A quiet song is turned up only as far as its peaks allow. On by default. |
| **Equalizer** | Ten bands from 31 Hz to 16 kHz, a preamp and a few presets (**Settings** -> **Playback**). Off by default. |
| **Tempo and pitch** | Play a song from half to double speed without changing its pitch, and shift its pitch by up to an octave either way without changing its speed (**Settings** -> **Playback**). The time shown, the lyrics and the scrobbles stay with the song. Normal speed and pitch by default. |
| **SponsorBlock** | Steps over the parts of a YouTube video that are not the song (talking, sponsor reads, subscribe reminders), as marked by the [SponsorBlock](https://sponsor.ajay.app) community. Pick the categories in **Settings** -> **Playback**. Off by default. |
| **Your own music** | Play the music on your PC: **Library** -> **On this device**, add your music folders. Pyxee reads the tags of MP3, FLAC, Ogg, Opus, M4A, AAC and WAV files. |
| **Home** | Brings back what you were just playing and what you play most. |
| **Library** | Keeps your likes, playlists and listening history on your own computer. |
| **Lyrics** | Shows lyrics for the song that is playing, line by line (word by word when the lyrics carry word timing). For a song on this PC, a lyrics file with the same name beside it (`Song.lrc` for `Song.flac`) is used first. |
| **Hide what's next** | Veils the songs still to come in the queue under a field of dots, so a radio or a shuffle stays a surprise; point at one to peek, click to reveal it (**Queue** -> **Hide what's next**). Off by default. |
| **Video behind Now Playing** | A video file of yours, looping, or the playing song's music video from YouTube (up to 4K, in step with the song), muted behind Now Playing, and only while it is open, the window is visible and a song plays (**Settings** -> **Layout**). Off by default. |
| **Sleep timer** | Stops playback by itself when you fall asleep. |
| **Tray controls** | Playback controls from the system tray. |
| **Themes** | Ink (the default), Frost, OLED black and more. **Match system** follows your light or dark mode, **Customize...** edits a theme's colours, and **Export** and **Import a theme** let you share them. Find them under **Settings** (the gear icon, top right) -> **Appearance**. |
| **Discord** and **Last.fm** | Show or scrobble what you are listening to. Both are off until you turn them on in **Settings**. |

## Install

### Windows

Windows 10 (22H2) and Windows 11.

1. Open the [Releases page](https://github.com/Pylxyr/Pyxee/releases/latest) and download `Pyxee_x.y.z_x64-setup.exe` from the newest release.
2. Run it. The installer sets up everything Pyxee needs, and downloads the WebView2 runtime if your PC does not have it.

Prefer no installer? Each release also has a portable zip. Unzip it anywhere and run `Pyxee.exe`; everything it saves stays in a `data` folder next to it.

> [!TIP]
> Windows SmartScreen may warn you the first time because the installer is not code-signed yet. Choose **More info**, then **Run anyway**.

Pyxee updates itself from **Settings** -> **Updates**.

### Linux

Pyxee is built from source on your own machine, which tunes it for your CPU. There is no prebuilt Linux download.

**Arch Linux and CachyOS:** open a terminal (`Ctrl+Alt+T`) and copy these lines in. The first build takes roughly half an hour and cleans up after itself; then start Pyxee from your application menu, or run `pyxee-app`.

```
sudo pacman -S --needed base-devel git
git clone https://github.com/Pylxyr/Pyxee.git ~/Pyxee
cd ~/Pyxee/packaging/arch
makepkg -sic
```

**Debian, Ubuntu, Fedora and other distributions** build from source with Rust and Node.js. Pyxee does not replace itself on Linux; the update steps are in the guide.

The full guide covers installing, updating and troubleshooting, step by step for beginners and with options for advanced users: **[Pyxee on Linux](docs/linux.md)**.

## Using Pyxee

- **[Getting started](docs/getting-started.md):** searching, the queue, what is in **Settings**, and how updates work.
- **[What leaves your computer](docs/privacy.md):** what Pyxee sends to YouTube, lrclib.net, GitHub, SponsorBlock, Last.fm and Discord, and when. Pyxee never signs in to YouTube, and Discord, Last.fm and SponsorBlock are off until you turn them on.
- **[If something goes wrong](docs/troubleshooting.md):** "too many requests" or "sign in to confirm you're not a bot", a song that misbehaves, and the "JavaScript runtime" warning. Most "it stopped finding songs" problems are fixed by **Settings** -> **Updates**.
- Still stuck? [Open an issue](https://github.com/Pylxyr/Pyxee/issues).

## Documentation

**Using Pyxee**

- [Getting started](docs/getting-started.md): first steps, **Settings** and updates.
- [What leaves your computer](docs/privacy.md): the network and privacy details.
- [If something goes wrong](docs/troubleshooting.md): fixes for the common problems.
- [Pyxee on Linux](docs/linux.md): installing, updating and troubleshooting on Linux, and what is different from Windows.
- [Where Pyxee keeps its files](docs/data-folder.md): the data folder, the log and the yt-dlp you installed.
- [Security policy](SECURITY.md): how to report a security problem, and which versions get fixes.
- [Credits](docs/credits.md): the projects Pyxee builds on and learns from.

**Building and changing Pyxee**

- [Building and developing Pyxee](docs/development.md): prerequisites, running, testing, the optional settings and the layout of the code.
- [Releasing](docs/releasing.md): how a release is cut, built and signed.
- [Icon and logo](docs/icon.md): the mark and its colours.

**How Pyxee works inside**

- [Core](docs/core.md): the queue, state machine and heard tracker.
- [Engine, sources and search](docs/engine.md): the audio engine, music sources, search and queue.
- [Library](docs/library.md): likes, playlists and listening history.
- [User interface](docs/ui.md): the structure of the window.
- [Windows shell integration](docs/shell.md): tray, notifications, Discord Rich Presence and Last.fm.
- [Performance](docs/performance.md) and [measuring idle resource use](docs/measuring.md).

## Credits

What Pyxee builds on and learned from. The longer account is in [docs/credits.md](docs/credits.md).

| Project | Licence | What Pyxee takes |
|---|---|---|
| [YumaPlayer](https://github.com/MuwMx/YumaPlayer) | GPL-3.0 | Ideas and behaviour: the features aimed for, how to reach YouTube's player. No code. |
| [ArchiveTune](https://github.com/rukamori/ArchiveTune) | GPL-3.0 | Ideas and behaviour: player clients, spotting short previews, skipping SponsorBlock ranges. No code. |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Unlicense | Data: its player-client table. Optionally run as a separate program; not included. |
| [SponsorBlock](https://sponsor.ajay.app) | data CC BY-NC-SA 4.0 | Data: the marked ranges, read only. |
| [LRCLIB](https://lrclib.net) | MIT (server) | Data: lyrics. |
| [ytmusicapi](https://github.com/sigma67/ytmusicapi) | MIT | Data: the search-tab parameters (albums) and the shape of the charts request, checked against live answers. No code. |
| [Spotify Web API](https://developer.spotify.com/documentation/web-api) | Spotify Developer Terms | Data: the names and songs of your own playlists, read with your own Spotify app (opt-in). No Spotify audio. |
| [RFC 7636 (PKCE)](https://www.rfc-editor.org/rfc/rfc7636) | specification | Method: the sign-in to Spotify without a secret. |
| [base64](https://github.com/marshallpierce/rust-base64), [getrandom](https://github.com/rust-random/getrandom) | MIT / Apache-2.0 | Code: chart keys and the Spotify sign-in. |
| [FFmpeg](https://ffmpeg.org) | LGPL-2.1+ | Code: decoding, linked into the app. |
| [ebur128](https://github.com/sdroege/ebur128), a port of [libebur128](https://github.com/jiixyj/libebur128) | MIT | Code: loudness and true-peak measurement. |
| [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch), through the [ssstretch](https://github.com/bmisiak/ssstretch) crate and [cxx](https://github.com/dtolnay/cxx) | MIT | Code: changing tempo and pitch independently, linked into the app. |
| [realfft](https://github.com/HEnquist/realfft), on [RustFFT](https://github.com/ejmahler/RustFFT) | MIT (RustFFT: MIT / Apache-2.0) | Code: the FFT behind automix's tempo and beat reading. |
| [Ellis, 2007](https://doi.org/10.1080/09298210701653344); [Böck, Krebs and Schedl, 2012](https://ismir2012.ismir.net/event/papers/049_ISMIR_2012.pdf); [Lartillot et al., 2008](https://ismir2008.ismir.net/papers/ISMIR2008_181.pdf) | papers | Method: automix's beat tracking, onset strength and beat confidence. |
| [Linkwitz, 1976](https://www.aes.org/e-lib/browse.cfm?elib=2649); [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/); [Luff, 2022](https://signalsmith-audio.co.uk/writing/2022/limiter/) | paper / articles | Method: automix's crossover for the bass swap and its lookahead limiter. |
| [EBU R 128](https://tech.ebu.ch/publications/r128) and [ITU-R BS.1770](https://www.itu.int/rec/R-REC-BS.1770) | specifications | Method: how loudness is measured, the -23 LUFS and -1 dBTP levels. |
| [Lipshitz, Wannamaker and Vanderkooy, 1992](https://www.aes.org/e-lib/browse.cfm?elib=7047) | paper | Method: dither for integer output. |
| [Oklab](https://bottosson.github.io/posts/oklab/), Björn Ottosson | public domain / MIT | Code: the colour space the cover colours are worked out in (its conversion matrices). |
| [Material Design's HCT](https://material.io/blog/science-of-color-design), Google | article | Idea: colours placed by tone (CIE L*) so contrast is known for any hue. No code. |
| [Google Sans Flex](https://github.com/google/fonts), Google | OFL-1.1 | Font: headings, bundled with the app. |
| [Rust](https://www.rust-lang.org/), [Tauri 2](https://tauri.app/), [Svelte](https://svelte.dev/), [TypeScript](https://www.typescriptlang.org/), [Tailwind CSS](https://tailwindcss.com/) | MIT / Apache-2.0 | Code: what the app is built with. |

## License and contact

Pyxee is MIT licensed (see [`LICENSE`](LICENSE)). It uses FFmpeg libraries under the LGPLv2.1 and does not include yt-dlp (if you install it, it runs as a separate program under its own licence). The full notices ship with the installer and every release.

Questions and bugs: [open an issue](https://github.com/Pylxyr/Pyxee/issues). Security problems: see [SECURITY.md](SECURITY.md).
