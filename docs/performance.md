# Performance: what keeps the window busy, and how to measure it

A music player should be quiet while a song plays. In Pyxee the page draws a frame only when something visibly
changes: no animation runs without end, the position is reported once
a second, and the page under Now Playing is not drawn while Now Playing covers it. These are guarded by
`ui/src/lib/css-budget.test.ts` (never-ending animations: the one CSS rule that is checked; anything that ends by itself, such as a
one-shot animation, a transition, a shadow or a blur, is free), `ui/src/lib/player-reactivity.svelte.test.ts`
(a position report re-runs only what shows the position) and the engine tests (one position report per second).

## Color blends are fades, not transitions of colors

When the colors taken from a cover change (Home's top card, Explore's "Tune in" cards, Now Playing's page), the new colors are a
second opaque layer (`components/Wash.svelte`) that fades in over the first with `opacity`, and the first is removed when it
is covered. That runs on the compositor. A transition of the colors themselves (a custom property) would restyle and redraw the
whole area on the main thread for every frame it lasts, so it is avoided where a card can fade instead (nothing checks this any more; it
is a guideline).

## Measuring on your PC

**Task Manager, Details tab.** Right-click a column header, *Select columns*, and add **CPU**, **GPU**, **GPU engine**,
**Power usage** and **Command line**. Pyxee's web content runs in several `msedgewebview2.exe` processes started by
`pyxee-app.exe`; the command line tells them apart: `--type=renderer` is the page (JavaScript, style, layout, paint),
`--type=gpu-process` is drawing and compositing, the one without `--type` is the browser process. Watch a process for a
minute while a song plays with the window visible. The *Processes* tab, under *Pyxee*, shows them grouped.

**Pyxee's own count (`PYXEE_PERF=1`, developer builds only: a release has no performance log).** Start a developer build with `PYXEE_PERF=1` in the environment. Every ten seconds the log (Settings > Diagnostics shows its folder) gets a line like

    perf: 10s state=0 position=10 other=0 dom-changes=30 animations=0 long-tasks=0 long-frames=0 hidden=false

`position` is the number of position reports the window received (about one a second while playing),
`dom-changes` how many times the page was changed, `animations` how many animations are running right now (it should
be 0 while a song plays), and `long-tasks`/`long-frames` how many tasks or frames took over 50 ms. A window that is
asleep (minimised, in the tray) should show `hidden=true` and `position=0`. The log counts what makes the page busy,
not frames: counting frames needs a `requestAnimationFrame` loop, which would make the page draw sixty a second by
itself.

**DevTools.** Close Pyxee, then in a terminal:

    set WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222
    pyxee-app.exe

Open `edge://inspect` in Edge, *Configure...*, add `localhost:9222`, and click *inspect* under Pyxee's page. In the
console, `document.getAnimations().filter(a => a.playState === 'running')` lists what runs (it should be empty while
a song plays). In *Performance*, record ten seconds of playback: the frames lane should show one frame a second, not
sixty. *More tools > Rendering* has *Paint flashing* (the areas that are drawn flash green; only the clock and the
seek bar should flash, once a second) and *Frame Rendering Stats*.

## The measurement harness (Linux, relative numbers)

`scripts/perf/measure.py` drives the built UI (`VITE_PYXEE_DEV_TOOLS=1 npm run build` in `ui/`; a plain production build has no mock backend to drive) in WebKitGTK under Xvfb and reports the CPU of
the web process per view while a demo song plays. It is software-rendered, so use it to compare a change with the one
before, not as what WebView2 will use on a GPU. See the script's header for what it needs.

## The frame check (Edge or Chrome, any OS)

`node scripts/shots/capture.mjs --frames` builds the UI with the demo backend into `target/shots-ui`, opens it in Edge or
Chrome without a window, plays demo songs of a real length (`?len=210`) and, for ten seconds on each view, reports the
running animations (and how many never end), style recalculations and layouts a second (each is a frame the page had to
work out on the main thread), long animation frames (over 50 ms) and DOM changes a second. It needs Node 22 or newer and
nothing else installed. Like the harness above it renders in software: compare runs, and confirm on a real window.

Run on 2026-12-07 (Windows 11, Edge, 1280 x 800, dark), commit after `eb4a137`:

| view | animations (endless) | styles/s | layouts/s | long frames | DOM changes/s |
|---|---|---|---|---|---|
| Home | 1 (0) | 1.0 | 1.0 | 0 | 2.0 |
| Explore | 1 (0) | 1.0 | 1.0 | 0 | 2.0 |
| Library | 1 (0) | 1.0 | 1.0 | 0 | 2.0 |
| Queue | 1 (0) | 1.0 | 1.0 | 0 | 5.0 |
| Now Playing | 2 (0) | 1.0 | 1.0 | 0 | 9.0 |
| Lyrics | 2 (0) | 4.6 | 1.0 | 0 | 11.4 |
| Home, after Next | 1 (0) | 1.0 | 1.0 | 0 | 2.0 |
| Now Playing, after Next | 2 (0) | 7.8 (60.3 before the fix below) | 1.0 | 0 | 11.1 |

The one animation on each page is the seek bar's fill (two with Now Playing open: the deck's and its own). Every view
does about one style pass a second while a song plays, the position report; Lyrics a few more, as words and lines change.

**Fixed: Now Playing after a song change.** When the song changed while Now Playing was open, its seek fill's animation
ran on the main thread instead of the compositor, one style pass a frame (60 a second) for the rest of the song. Measured
in the installed app (WebView2, Edge 158, through `--remote-debugging-port` and `Performance.getMetrics`): Now Playing
open, 1 style pass a second; after Next, 60. The cause is in Chromium, not in the bar: once any view transition has
finished (`document.startViewTransition(() => {})` is enough, and opening Now Playing or changing the song starts one),
every Web Animation started afterwards stays on the main thread, a transform or an opacity, a test `div` appended to
`body` included, until the page is reloaded. Animations started before the transition keep running on the compositor,
which is why the deck often looked fine. `will-change`, `translateZ(0)`, `contain`, `isolation`, a `view-transition-name`
on a wrapper, a resize and hiding and showing the frame did not bring it back.

A main-thread animation with `steps()` easing only wakes when its step changes (measured: `steps(200)` over 200 s, 1
style pass a second). So `glide` now steps once per device pixel still to fill instead of `linear`: the same picture,
since the screen cannot show less than a pixel, and at most one style pass per pixel when Chromium keeps it on the main
thread (a 420 px bar and a 4 minute song: under 2 a second). `--frames` above: 60.3 to 7.8 after Next with Now Playing
open (both bars stepping on the main thread there, a pixel at a time, plus the position report). Not measured: the build
with this change inside WebView2; the WebView2 numbers are from the installed 0.9.0 with a test animation of the same
shape.

## Seek bar movement (`PYXEE_SEEK_MODE`)

The filled part of the seek bar can move four ways. In the app it is **Settings > Look > Progress bar** (smooth glide, steps or
once a second; saved in the UI's storage as `pyxee.seek`, and `glide` unless chosen otherwise). `PYXEE_SEEK_MODE` (developer builds
only; read at start) picks the mode until a choice has been saved, and is the only way to get `pixel`. The time labels and the
slider's value always change once a second.

| Mode | What it does |
|---|---|
| `step` | The fill moves with the once-a-second position report. |
| `pixel` | One timer is set for the moment the fill has gone one more device pixel (from the last report plus the time since, like the lyric lines' timer). Nothing is armed while paused, hidden, or when reports have stopped. |
| `glide` (default) | One Web Animations `scaleX` animation for the rest of the song, one `steps()` step per device pixel (linear while the width is unknown); restarted on a seek, a new song, a drift over 300 ms or after a pause. |
| `steps` | The same animation with `steps()`: 4 a second, never more than the pixels left to fill. |

In the standalone demo use `?seek=pixel` (and `?len=210` for a 3.5 minute song; the built-in ones are 27-40 s, so their
bars move ten times faster than a real song's). To compare on Windows, start Pyxee once per mode with `PYXEE_PERF=1`,
play the same song for a few minutes with the window in front, and read the `perf:` line plus Task Manager > Details:
the CPU and GPU columns of the `msedgewebview2.exe` processes whose command line contains `dev.pyxee.app`.
