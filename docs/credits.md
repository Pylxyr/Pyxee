# Credits

Pyxee is MIT licensed. These projects made it possible or showed how:

| Project | What Pyxee takes from it |
|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense; Windows build GPLv3+) | Optional and not included; if installed, it runs as a separate program for what YouTube's own endpoint does not answer (video, artist and playlist search, and songs it refuses). The player-client identities in `innertube.rs` follow its `INNERTUBE_CLIENTS` table. |
| [YumaPlayer](https://github.com/MuwMx/YumaPlayer) and [ArchiveTune](https://github.com/rukamori/ArchiveTune) (GPL-3.0) | Ideas, checked against their behaviour: which player clients to try and in what order, the rule for spotting a short preview stream, skipping SponsorBlock ranges in a music player. **No source code of either is used.** |
| [SponsorBlock](https://sponsor.ajay.app) (data CC BY-NC-SA 4.0) | The marked ranges that **SponsorBlock** in **Settings** -> **Playback** steps over. Pyxee only reads them. |
| [LRCLIB](https://lrclib.net) | Synced and plain lyrics. |
| [ebur128](https://github.com/sdroege/ebur128) (MIT), a Rust port of [libebur128](https://github.com/jiixyj/libebur128) (MIT) | Integrated loudness and true-peak measurement, as a library. |
| [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) (MIT), by Geraint Luff, through the [ssstretch](https://github.com/bmisiak/ssstretch) crate (MIT, Brian Misiak) and [cxx](https://github.com/dtolnay/cxx) (MIT or Apache-2.0, used under MIT) | Changing the tempo and the pitch of a song independently (**Settings** -> **Playback**), as a library compiled into the app. |
| [EBU R 128](https://tech.ebu.ch/publications/r128), [ITU-R BS.1770](https://www.itu.int/rec/R-REC-BS.1770) | How loudness and true peak are defined; the broadcast target (-23 LUFS) and peak ceiling (-1 dBTP). |
| S. Lipshitz, R. Wannamaker, J. Vanderkooy, ["Quantization and Dither: A Theoretical Survey"](https://www.aes.org/e-lib/browse.cfm?elib=7047), JAES 40, 1992 | Why and how integer output is dithered (triangular, one step). |
| [Oklab](https://bottosson.github.io/posts/oklab/) by Björn Ottosson (public domain, also offered under MIT) | The perceptual colour space cover colours are found and rebuilt in; `lib/tonal.ts` uses its published conversion matrices. |
| [HCT, "The science of color and design"](https://material.io/blog/science-of-color-design) (Material Design, Google) | The idea behind the tonal palettes: take tone to be CIE L*, so the contrast of two colours is fixed by their tones whatever the hue. Pyxee pairs that with OKLCH hue and chroma; no Material code is used. |
| [Google Sans Flex](https://github.com/google/fonts) by Google (SIL OFL 1.1, from the Google Fonts catalogue), packaged by [Fontsource](https://fontsource.org) | The heading typeface, bundled with the app. |
| [FFmpeg](https://ffmpeg.org) (LGPLv2.1) | Decoding, linked into the app. |
| [Rust](https://www.rust-lang.org/), [Tauri 2](https://tauri.app/), [Svelte](https://svelte.dev/), [Tailwind CSS](https://tailwindcss.com/) | What the app is built with. |

The full licence notices of everything bundled ship with the installer and every release. Back to the [README](../README.md).
