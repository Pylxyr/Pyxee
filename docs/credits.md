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
| [realfft](https://github.com/HEnquist/realfft) (MIT), by Henrik Enquist, on [RustFFT](https://github.com/ejmahler/RustFFT) (MIT or Apache-2.0, used under MIT) | The FFT of the onset reading that automix's tempo and beats come from, as a library. |
| D. P. W. Ellis, ["Beat Tracking by Dynamic Programming"](https://doi.org/10.1080/09298210701653344), JNMR 36(1), 2007 | The tempo preference and the dynamic-programming beat tracker of automix (`analysis.rs`). |
| S. Böck, F. Krebs, M. Schedl, ["Evaluating the Online Capabilities of Onset Detection Methods"](https://ismir2012.ismir.net/event/papers/049_ISMIR_2012.pdf), ISMIR 2012 | The onset strength: log-filtered spectral flux. |
| O. Lartillot, T. Eerola, P. Toiviainen, J. Fornari, ["Multi-feature modeling of pulse clarity"](https://ismir2008.ismir.net/papers/ISMIR2008_181.pdf), ISMIR 2008 | How sure the beat reading is: the autocorrelation at the beat period. |
| S. Linkwitz, ["Active Crossover Networks for Noncoincident Drivers"](https://www.aes.org/e-lib/browse.cfm?elib=2649), JAES 24(1), 1976, and R. Bristow-Johnson's [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/) | The 4th-order crossover at 180 Hz that automix's bass swap uses, from cookbook Butterworth sections. |
| G. Luff, ["Designing a straightforward limiter"](https://signalsmith-audio.co.uk/writing/2022/limiter/), Signalsmith Audio, 2022 | The lookahead limiter of automix: a minimum hold followed by a moving average of the same length. |
| [EBU R 128](https://tech.ebu.ch/publications/r128), [ITU-R BS.1770](https://www.itu.int/rec/R-REC-BS.1770) | How loudness and true peak are defined; the broadcast target (-23 LUFS) and peak ceiling (-1 dBTP). |
| S. Lipshitz, R. Wannamaker, J. Vanderkooy, ["Quantization and Dither: A Theoretical Survey"](https://www.aes.org/e-lib/browse.cfm?elib=7047), JAES 40, 1992 | Why and how integer output is dithered (triangular, one step). |
| [Oklab](https://bottosson.github.io/posts/oklab/) by Björn Ottosson (public domain, also offered under MIT) | The perceptual colour space cover colours are found and rebuilt in; `lib/tonal.ts` uses its published conversion matrices. |
| [HCT, "The science of color and design"](https://material.io/blog/science-of-color-design) (Material Design, Google) | The idea behind the tonal palettes: take tone to be CIE L*, so the contrast of two colours is fixed by their tones whatever the hue. Pyxee pairs that with OKLCH hue and chroma; no Material code is used. |
| [Google Sans Flex](https://github.com/google/fonts) by Google (SIL OFL 1.1, from the Google Fonts catalogue), packaged by [Fontsource](https://fontsource.org) | The heading typeface, bundled with the app. |
| [FFmpeg](https://ffmpeg.org) (LGPLv2.1) | Decoding, linked into the app. |
| [Rust](https://www.rust-lang.org/), [Tauri 2](https://tauri.app/), [Svelte](https://svelte.dev/), [Tailwind CSS](https://tailwindcss.com/) | What the app is built with. |

The full licence notices of everything bundled ship with the installer and every release. Back to the [README](../README.md).
