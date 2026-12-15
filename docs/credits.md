# Credits

Pyxee is licensed under GPL-3.0-only. These projects made it possible or showed how. The README lists the major ones; this is the longer
list, though not every crate and package. The licence notices ship with the installer and every release
(`crates/app/licenses/THIRD_PARTY.txt`).

## Built with

| Project | What Pyxee takes from it |
|---|---|
| [Rust](https://www.rust-lang.org/), [Tauri 2](https://tauri.app/), [Svelte](https://svelte.dev/), [TypeScript](https://www.typescriptlang.org/), [Tailwind CSS](https://tailwindcss.com/) (MIT / Apache-2.0) | What the app is built with. |

## Code in the app

| Project | What Pyxee takes from it |
|---|---|
| [FFmpeg](https://ffmpeg.org) (LGPLv2.1) | Decoding, linked into the app. |
| [cpal](https://github.com/RustAudio/cpal) (Apache-2.0) | Sound output. |
| [rubato](https://github.com/HEnquist/rubato) (MIT or Apache-2.0, used under MIT) | Sample-rate conversion. |
| [lofty](https://github.com/Serial-ATA/lofty-rs) (MIT or Apache-2.0, used under MIT) | Reading the tags of your own music files. |
| [souvlaki](https://github.com/Sinono3/souvlaki) (MIT), a copy of which is in `vendor/` | The desktop's media keys and media controls. |
| [ebur128](https://github.com/sdroege/ebur128) (MIT), a Rust port of [libebur128](https://github.com/jiixyj/libebur128) (MIT) | Integrated loudness and true-peak measurement, as a library. |
| [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) (MIT), by Geraint Luff, through the [ssstretch](https://github.com/bmisiak/ssstretch) crate (MIT, Brian Misiak) and [cxx](https://github.com/dtolnay/cxx) (MIT or Apache-2.0, used under MIT) | Changing the tempo and the pitch of a song independently (**Settings** -> **Playback**), as a library compiled into the app. |
| [realfft](https://github.com/HEnquist/realfft) (MIT), by Henrik Enquist, on [RustFFT](https://github.com/ejmahler/RustFFT) (MIT or Apache-2.0, used under MIT) | The FFT of the onset reading that automix's tempo and beats come from, as a library. |
| [base64](https://github.com/marshallpierce/rust-base64) (MIT or Apache-2.0, used under MIT) and [getrandom](https://github.com/rust-random/getrandom) (MIT or Apache-2.0, used under MIT) | Reading the country out of a chart key, and the random verifier and state of the Spotify sign-in, as libraries. |
| [Oklab](https://bottosson.github.io/posts/oklab/) by Björn Ottosson (public domain, also offered under MIT) | The perceptual colour space cover colours are found and rebuilt in; `lib/tonal.ts` uses its published conversion matrices. |

## The Android app

| Project | What Pyxee takes from it |
|---|---|
| [AndroidX Media3](https://github.com/androidx/media) (Apache-2.0) | The media session that the lock screen, the notification, headsets and watches control; Pyxee's engine stays the player (`EnginePlayer.kt`). |
| [Jetpack Compose](https://developer.android.com/compose) with Material 3 (Apache-2.0) | The whole interface of the Android app. |
| [AndroidX](https://developer.android.com/jetpack/androidx) activity, lifecycle, Navigation 3, navigation events and profile installer (Apache-2.0) | The activity, moving between screens, predictive Back and faster startup. |
| [Coil](https://github.com/coil-kt/coil) (Apache-2.0), with [OkHttp](https://github.com/square/okhttp) and [Okio](https://github.com/square/okio) (Apache-2.0) | Loading and caching cover art. |
| [kotlinx.coroutines](https://github.com/Kotlin/kotlinx.coroutines) and [kotlinx.serialization](https://github.com/Kotlin/kotlinx.serialization) (Apache-2.0) | Background work and reading the engine's data. |
| [Kotlin](https://kotlinlang.org) (Apache-2.0) | The language of the Android app (`android/`). |
| [rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier) (MIT or Apache-2.0, used under MIT) | Checking HTTPS certificates against Android's own trust store. |
| [jni](https://github.com/jni-rs/jni-rs) and [ndk-context](https://github.com/rust-mobile/ndk-context) (MIT or Apache-2.0, used under MIT) | Rust's calls into Android: opening the documents the system's picker and media store hand over (`content://`). |
| [LLVM libc++](https://libcxx.llvm.org) (Apache-2.0 with LLVM exception), from the Android NDK | The C++ runtime of the tempo and pitch code, shipped in the APK. |

## Fonts

| Project | What Pyxee takes from it |
|---|---|
| [Figtree](https://github.com/erikdkennedy/figtree) by Erik Kennedy and the Figtree Project Authors (SIL OFL 1.1), packaged by [Fontsource](https://fontsource.org) | The typeface of headings, song titles and lyrics, bundled with the app. |

## Services and data

| Project | What Pyxee takes from it |
|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense; Windows build GPLv3+) | Optional and not included; if installed, it runs as a separate program as a fallback for what YouTube's own endpoint does not answer (a failed search, or songs it refuses). The player-client identities in `innertube.rs` follow its `INNERTUBE_CLIENTS` table. |
| [LRCLIB](https://lrclib.net) (server MIT) | Synced and plain lyrics. |
| [SponsorBlock](https://sponsor.ajay.app) (data CC BY-NC-SA 4.0) | The marked ranges that **SponsorBlock** in **Settings** -> **Playback** steps over. Pyxee only reads them. |
| [Deezer API](https://developers.deezer.com/api) | The name and the song names of a public playlist whose link you paste in **From a link** (`/playlist/{id}`, `/playlist/{id}/tracks`), read without an account or key. |
| [Spotify Web API](https://developer.spotify.com/documentation/web-api) | The names and songs of your own playlists and Liked Songs, read with your own Spotify app (`/me/playlists`, `/playlists/{id}/items`, `/me/tracks`), following the [February 2026 changes](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide) and the [redirect URI rules](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri) (a loopback `http://127.0.0.1` with any port). Nothing is played from Spotify. |

## Ideas and references (no code)

| Project | What Pyxee takes from it |
|---|---|
| [YumaPlayer](https://github.com/MuwMx/YumaPlayer) and [ArchiveTune](https://github.com/rukamori/ArchiveTune) (GPL-3.0) | Ideas, checked against their behaviour: which player clients to try and in what order, the rule for spotting a short preview stream, skipping SponsorBlock ranges in a music player. On the phone, from YumaPlayer's published design notes: the page stepping back (smaller, rounded, dimmed) behind the player sheet while it is dragged, frosted floating bars, and presses that give a little. **No source code of either is used.** |
| [ytmusicapi](https://github.com/sigma67/ytmusicapi) (MIT), by sigma67 | Where to look: the `params` of YouTube Music's Albums search tab and the `formData.selectedValues` country of the charts request. Pyxee's requests and parsers are its own and are tested against saved live answers (`crates/sources/src/testdata/charts-us.json`, `search-albums-radiohead.json`, `station-radiohead.json`). **No source code is used.** |
| [HCT, "The science of color and design"](https://material.io/blog/science-of-color-design) (Material Design, Google) | The idea behind the tonal palettes: take tone to be CIE L*, so the contrast of two colours is fixed by their tones whatever the hue. Pyxee pairs that with OKLCH hue and chroma; no Material code is used. |

## Methods: papers and specifications

| Source | What Pyxee takes from it |
|---|---|
| D. P. W. Ellis, ["Beat Tracking by Dynamic Programming"](https://doi.org/10.1080/09298210701653344), JNMR 36(1), 2007 | The tempo preference and the dynamic-programming beat tracker of automix (`analysis.rs`). |
| S. Böck, F. Krebs, M. Schedl, ["Evaluating the Online Capabilities of Onset Detection Methods"](https://ismir2012.ismir.net/event/papers/049_ISMIR_2012.pdf), ISMIR 2012 | The onset strength: log-filtered spectral flux. |
| O. Lartillot, T. Eerola, P. Toiviainen, J. Fornari, ["Multi-feature modeling of pulse clarity"](https://ismir2008.ismir.net/papers/ISMIR2008_181.pdf), ISMIR 2008 | How sure the beat reading is: the autocorrelation at the beat period. |
| S. Linkwitz, ["Active Crossover Networks for Noncoincident Drivers"](https://www.aes.org/e-lib/browse.cfm?elib=2649), JAES 24(1), 1976, and R. Bristow-Johnson's [Audio EQ Cookbook](https://www.w3.org/TR/audio-eq-cookbook/) | The 4th-order crossover at 180 Hz that automix's bass swap uses, from cookbook Butterworth sections. |
| G. Luff, ["Designing a straightforward limiter"](https://signalsmith-audio.co.uk/writing/2022/limiter/), Signalsmith Audio, 2022 | The lookahead limiter of automix: a minimum hold followed by a moving average of the same length. |
| [EBU R 128](https://tech.ebu.ch/publications/r128), [ITU-R BS.1770](https://www.itu.int/rec/R-REC-BS.1770) | How loudness and true peak are defined; the broadcast target (-23 LUFS) and peak ceiling (-1 dBTP). |
| S. Lipshitz, R. Wannamaker, J. Vanderkooy, ["Quantization and Dither: A Theoretical Survey"](https://www.aes.org/e-lib/browse.cfm?elib=7047), JAES 40, 1992 | Why and how integer output is dithered (triangular, one step). |
| [RFC 7636](https://www.rfc-editor.org/rfc/rfc7636), "Proof Key for Code Exchange" | The sign-in to Spotify without a client secret ([Spotify's PKCE guide](https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow)); its appendix B example is a test. |

## Screenshots

The screenshots in `docs/screenshots/real` were taken from a real Pyxee playing real music. The album art and artist
images in them belong to their respective owners and are shown only to illustrate the app; they are not covered by
Pyxee's GPL-3.0-only licence. The other screenshots use the demo backend's generated covers.

Back to the [README](../README.md).

## Player compatibility

- [yt-dlp-ejs 0.9.0](https://github.com/yt-dlp/ejs) supplies the two bundled solver scripts. Unlicense with MIT and ISC components. Preserve the headers and licence under `crates/sources/ejs`. The [yt-dlp EJS protocol](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/youtube/jsc/_builtin/ejs.py) and [client profiles](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/youtube/_base.py) are Unlicense references. Use `python scripts/update_ejs.py --check` to check pinned bytes offline.
- [rquickjs 0.15.0](https://github.com/DelSkayn/rquickjs) and [QuickJS-NG](https://github.com/quickjs-ng/quickjs) provide the embedded JS runtime under MIT. No Google player source is bundled.

- [rustypipe-botguard](https://codeberg.org/ThetaDev/rustypipe-botguard) v0.1.2, MIT, external optional desktop program using CLI API 1. No code from the helper is linked into Pyxee.
