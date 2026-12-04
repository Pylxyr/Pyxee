# Credits

Pyxee is MIT licensed. These projects made it possible or showed how:

| Project | What Pyxee takes from it |
|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense; Windows build GPLv3+) | Optional and not included; if installed, it runs as a separate program for what YouTube's own endpoint does not answer (video, artist and playlist search, and songs it refuses). The player-client identities in `innertube.rs` follow its `INNERTUBE_CLIENTS` table. |
| [YumaPlayer](https://github.com/MuwMx/YumaPlayer) and [ArchiveTune](https://github.com/rukamori/ArchiveTune) (GPL-3.0) | Ideas, checked against their behaviour: which player clients to try and in what order, the rule for spotting a short preview stream, skipping SponsorBlock ranges in a music player. **No source code of either is used.** |
| [SponsorBlock](https://sponsor.ajay.app) (data CC BY-NC-SA 4.0) | The marked ranges that **SponsorBlock** in **Settings** -> **Playback** steps over. Pyxee only reads them. |
| [LRCLIB](https://lrclib.net) | Synced and plain lyrics. |
| [FFmpeg](https://ffmpeg.org) (LGPLv2.1) | Decoding, linked into the app. |
| [Rust](https://www.rust-lang.org/), [Tauri 2](https://tauri.app/), [Svelte](https://svelte.dev/), [Tailwind CSS](https://tailwindcss.com/) | What the app is built with. |

The full licence notices of everything bundled ship with the installer and every release. Back to the [README](../README.md).
