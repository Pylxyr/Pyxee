# Desktop listening, 15 December 2026

## Evidence

- Spotify keeps queue and saving close to playback. Keep Pyxee’s persistent deck. [Source](https://support.spotify.com/bt/article/now-playing/)
- YouTube Music’s split player illustrates the cost of moving lyrics between surfaces. Keep text and queue tabs in one place. [Source](https://www.youtube.com/watch?v=X2fnDRGaqG0)
- Apple Music documents Windows shortcuts. Preserve slash search, Escape and keyboard transport. [Source](https://support.apple.com/guide/music-windows/keyboard-shortcuts-mus1019/windows)
- TIDAL separates queue management from starting playback. Keep Play next distinct from appending. [Source](https://support.tidal.com/hc/en-us/articles/360004182777-Play-Queue)
- Plexamp users had trouble finding discovery after it moved into search. Leave mixes on Home. [Source](https://forums.plex.tv/t/sonic-adventure-not-available-in-plex-amp/927156)
- Cider’s resume preferences suggest making the last song explicit. [Source](https://github.com/ciderapp/translations/blob/main/locales/en-US.yml)
- Feishin combines server browsing and theming. Use semantic colours across looks. [Source](https://www.feishin.com/)
- Amberol prioritises direct playback. Keep the first action Play. [Source](https://apps.gnome.org/Amberol/)
- Spotube has supported synced lyrics with fallback. Distinguish unavailable, plain and timed text. [Source](https://github.com/team-spotube/spotube/discussions/75)
- Harmonoid handles several lyric sources. Keep controls present across those states. [Source](https://github.com/harmonoid/harmonoid)
- A Spotify listener describes losing simultaneous queue and lyric access. Preserve the optional lane and a route back. [Source](https://www.reddit.com/r/truespotify/comments/1sbk0iy/why_do_they_force_ui_changes_on_us_with_no_optout/)
- An album-artist performance report points to the importance of measuring individual lists. These reports are anecdotes. [Source](https://github.com/music-assistant/support/issues/7436)
- Windows NavigationView adapts the rail to space. [Source](https://learn.microsoft.com/windows/apps/design/controls/navigationview)
- GNOME sidebars support stable destinations and a collapsed state. [Source](https://developer.gnome.org/hig/patterns/nav/sidebars.html)
- WCAG 2.2 AA targets include 4.5:1 body text, visible unobscured focus and 24 CSS px targets subject to exceptions. No claim of full conformance. [Source](https://www.w3.org/TR/wcag/)
- Bound the number of live rows with viewport windows and overscan. [Source](https://web.dev/articles/virtualize-long-lists-react-window?authuser=53)
- CSS containment can defer paint but still constructs nodes. Avoid containment on live menus. [Source](https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/content-visibility)
- Animate transform and opacity for entrances. [Source](https://web.dev/articles/animations-guide)
- WebView2 needs separate process measurements. A browser task sample excludes native decoding. [Source](https://learn.microsoft.com/microsoft-edge/webview2/concepts/performance)
- WebKit feature availability depends on the installed engine. Avoid making content-visibility a requirement. [Source](https://webkit.org/blog/15443/news-from-wwdc24-webkit-in-safari-18-beta/)

## Baseline and choice

The mock browser at 1440×900 leaves two of six recent slots unused and defers covers during entrance. At 1024×720 the record and four tiles leave almost no mix content above the fold. At 640×760 the floating island crosses the next row. The muted artist, time and secondary actions compete for attention. The cover wash is already a 96 px canvas, and personal wallpapers are local. Preserve them.

After typing and Enter, playing a result costs one click. Adding that song to an existing playlist costs three (more, add, destination). Queue takes one. Switching output takes two from a visible deck picker. Target two for saving the top song, preserve the other paths.

A full cover wall makes repeated listening harder to scan. An endless discovery feed would require extra requests. Choose a record and a short listening history side by side above 960 px of content, stacked below that. Keep the 900 px rail and optional 1440 px lane. At phone widths reserve scroll clearance for the island. Use a 4/8/12/16/24/32 px rhythm, 13 px secondary text, 15 px tracks, 20 px sections and a fluid feature title. Keep Figtree, semantic foreground, muted ink, and an accent for current position and primary actions. Use the existing reduced-motion switch. Add no ambient loop.

## States and cost

Home has a first-play prompt, skeleton and local history fallback. Library tabs retain their empty guidance, skeletons and read errors. A filtered miss has a local reset. Search keeps results while switching filters, uses a skeleton on first load and distinguishes no match from retryable failure. Queue is local with an empty prompt and per-song status. Lyrics distinguish loading, missing, instrumental and unsynced text. Settings search reports no matching category.

Keep selection keyed to all rows while mounting a small slice for long track lists. Check scrolling, focus and original indices. Measure the mock perf report separately from native CPU and device frame times. Avoid per-frame layout and idle work.

## Browser review

| Window | Before | After |
| --- | --- | --- |
| 1440 × 900 | ![Home before](before1440.png) | ![Home after](after1440.png) |
| 1024 × 720 | ![Home before](before1024.png) | ![Home after](after1024.png) |
| 640 × 760 | ![Home before](before640.png) | ![Home after](after640.png) |

[Synced lyrics](lyrics.png) retain seekable lines. The current line has a position marker and aria-current.

Chromium headless on Windows, Vite mock at 1440 × 900, ?home&perf&len=210. Playing the feature, TaskDuration over 10.5 seconds used 0.30% of one core on the renderer main thread. The first perf.ts interval including startup reported 558 nodes, 153 mutations, one running animation, one long task and three long frames. No ambient animation was added. Native decoder, GPU, WebKitGTK and minimised CPU remain unmeasured.

Injected 5,000 unique mock likes in memory. Scrolling 34 CSS pixels per animation frame for 150 frames gave median 16.7 ms and p95 18.4 ms. At most 32 song rows mounted. Jumping to the bottom and clicking Song 5000 played Song 5000. The mixed navigation and scroll interval had 1,539 mutations, six long frames and no long tasks. Disabling recycled entrances reduced sampled running animations from 147 to 23 in these runs. This is a developer smoke measurement, not a sustained native frame guarantee.

## Android, 15 December 2026

- Material 3 suggests using shape and motion for hierarchy. Keep the existing theme and touch feedback. [Source](https://developer.android.com/develop/ui/compose/designsystems/material3)
- Preserve predictive back on the player sheet. [Source](https://developer.android.com/develop/ui/compose/system/predictive-back?hl=en)
- Inset the scrolling content and keep controls clear of navigation bars. [Source](https://developer.android.com/develop/ui/compose/system/insets)
- Size by available width even in multi-window mode. [Source](https://developer.android.com/blog/posts/jetpack-compose-november-2026-release?hl=en)
- Poweramp users ask for a visible queue entry. Provide a labelled way back to the current item. [Source](https://www.reddit.com/r/PowerAmp/comments/1r1mz7r/how_can_i_add_queue_button_on_player_screen/)
- Namida brings several playback modes together. Keep actions near the track. [Source](https://docs.namida.app/whats-new/)
- Musicolet makes queues first-class. Show position and remaining count. [Source](https://play.google.com/store/apps/details?gl=us&hl=en&id=in.krosbits.musicolet)
- Metrolist checks playback flows. Preserve media-session state while navigating. [Source](https://github.com/MetrolistGroup/Metrolist/blob/main/docs/checks.md)
- An ArchiveTune gesture request illustrates why swipes need a visible alternative. [Source](https://github.com/rukamori/ArchiveTune/issues/710)
- YumaPlayer release notes provided context for player iteration. No code or resolver was ported. [Source](https://github.com/MuwMx/YumaPlayer/releases)

Source audit found Home lacked loading, first-use and failure content beyond the greeting. Quick picks always spanned almost the whole window. A large album carousel before history would bury familiar music. Choose one replay action with cover, title and artist, then recent songs before discovery. Keep the existing player drag, predictive back and inset clearance. At 600 dp fit two quick-pick columns and at 960 dp fit three. The queue should expose position without making the listener scroll back manually. Strengthen lyric contrast and announce selection. Avoid new effects or shaders. ADB reported no device and the available SDK has no emulator. The project has unit tests but no screenshot suite. Device visuals and frame times remain unverified.

Before the December 2026 rework, the Android Home capture showed little room for the next quick-pick column; [Home](../screenshots/android/home.webp) now shows the cover stage that replaced it. The [lyrics](../screenshots/android/lyrics.webp) with dim neighbouring lines, and [Settings](../screenshots/android/settings.webp) with controls near the player bar: these two are still pre-change references. Verify the new screen on a phone before replacing them.
