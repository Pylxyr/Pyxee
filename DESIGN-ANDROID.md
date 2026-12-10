# Pyxee for Android: design direction

The phone app shares the engine with the desktop, not its look. The desktop is a fixed coral-on-violet room built for a
pointer and a wide window. The phone is held in one hand, in passing, often with the screen off. Its look follows from
that, and from one idea.

## The idea: the song colours the room

Each cover gives the app its colours. When a song starts, Pyxee takes the cover's most telling colour (a vivid one
that covers enough of the image, not the largest grey), and builds the whole scheme from it in OKLCH: a deep background
at that hue, raised surfaces a step lighter, an accent bright enough to read on both, and text tinted towards it. The
change glides over about 700 ms, so moving from a ZUTOMAYO cover to a YOASOBI one feels like the light changing in a
room. With nothing playing, the room is graphite with a warm light.

- Dark only, for now. Covers read best on dark, and a light scheme derived from a cover is a second design, not a
  setting. (Kept on the list: a light room, from the same seed.)
- Contrast is computed, not hoped for: text and accent are pushed in lightness until they reach 4.5:1 (text) and 3:1
  (large controls) against the background they sit on.

## Layout: one thumb

- **The dock.** The mini player and the three destinations (Home, Search, Library) are one floating capsule above the
  gesture bar. It is the thing the thumb rests near; everything else scrolls under it. It drags up into Now Playing.
- **Big titles at the top, actions at the bottom.** Screen titles are large and set in the condensed display face;
  they are for reading, not tapping.
- **Edge to edge.** Content scrolls under the status bar (with a soft scrim from the room's colour) and under the dock;
  lists end with room for the dock and the gesture bar (insets from `safeDrawing`, never hard-coded).

## Type

- Display: the system's condensed sans, bold and black, tight tracking, for screen titles, the song title in Now
  Playing and big numbers. On a phone without it, the default sans at the same weights.
- Text: the system sans (MiSans on HyperOS, Roboto elsewhere): the phone's own voice for everything read in passing.
- No bundled fonts: nothing to download, no licence to carry, and the system's CJK coverage for titles like 低血ボルト.

## Shape

- Surfaces: 28 dp corners; covers 16 dp (small) to 28 dp (Now Playing).
- Controls are pills or circles. The play button is a shape that changes: round when paused, a rounded square when
  playing, by spring, so the state is felt as well as seen.
- Icons are Pyxee's own, drawn as 2 dp rounded strokes on a 24 dp grid, so they match the stroke of the seek line.

## Motion

Springs, not durations, for anything that moves in space; short tweens only for fades.

| Token | Use | Spec |
|---|---|---|
| `spatial` | sheets, the dock, cards entering | spring, damping 0.82, stiffness 380 |
| `spatialFast` | buttons, the play shape, chips | spring, damping 0.7, stiffness 900 |
| `effects` | colour, alpha | spring, no bounce, stiffness 200 (the room's glide) |
| `fade` | text swaps | 180 ms, emphasized decelerate |

When the system's animator scale is 0 (Remove animations), every spec snaps.

## Now Playing

- The cover, large, with its own glow: the same cover blurred far behind it (Android 12+), fading into the room.
- The title in the display face, the artist under it; tapping the artist opens their page.
- A seek line that ripples while playing and lies flat when paused (one sine on a stroked path, phase driven by a frame
  clock only while visible and playing; no work otherwise).
- Controls under the thumb: previous, the play shape, next; shuffle and repeat at the ends; like and queue above them.
- Predictive back collapses it into the dock, following the finger: scale and corner radius from the gesture's progress.

## Screens

- **Home**: Quick picks as pages of four rows (swipe sideways), Recently played as big cards, then YouTube Music's
  Explore shelves.
- **Search**: the field at the top, suggestions as you type, filters as chips, results grouped (songs, then albums,
  artists, playlists).
- **Library**: Liked songs, playlists, saved albums and playlists, history, as a mix of large tiles and rows.
- **Artist, Album, Playlist**: a header that takes the room's colour from its own cover while open.
- **Queue**: a sheet over Now Playing; drag to reorder, swipe to remove.

## Different from the desktop on purpose

| Desktop | Phone |
|---|---|
| Fixed theme (coral on violet), user looks | Colour from the playing cover |
| Figtree display, Segoe text | System condensed display, system text |
| Side navigation, top bar | One floating dock at the thumb |
| Hover, context menus | Long press, swipes, sheets |
| Visualizer studio | The rippling seek line |

## Revision 2: through the glass (Dec 2026)

The first pass read as generic: a near-black room with one bright accent, metadata joined by middle dots, ALL-CAPS
eyebrows ("NOW PLAYING", "UP NEXT", "ARTIST"), every surface the same rounded card, and no single memorable thing.
References: LastWave's banner (full-bleed artwork Now Playing, grouped pill controls, tinted list cards), Yuma's README
(glass, island dock), Apple's Liquid Glass (lensing at the rim, specular edge, adaptive tint). Process from the
frontend-design skill: plan tokens, check the plan against the brief, spend boldness in one place, critique screenshots.

**Brief.** Pyxee's listeners play illustrated, vivid covers (ZUTOMAYO, YOASOBI, Eve, HOYO-MiX): the art is the
product's best asset. Direction: *the cover is the window; everything else is glass in front of it.*

**Tokens**
- Colour: the room stays derived from the cover, but the background is the cover's hue made deep (OKLCH L 0.19,
  chroma up to 0.06), not a tinted black. Accent: the cover's most telling hue at high chroma. Glass: the room's
  surface at about half strength over a blurred, refracted backdrop.
- Type: Bricolage Grotesque (variable: weight, width, optical size; OFL, bundled) for display: song titles, screen
  titles, artist names, set tight and large. The system sans for everything else (and for CJK fallback).
- Shape: hierarchy decides the radius: full-bleed art 0, glass slabs 28, covers in lists 12, chips full pill.

**Now Playing (the one bold element)**
```
+------------------------+
| cover, full bleed,     |  <- flies up from the dock thumbnail (one hero transition)
| under the status bar   |
| (v)              (...) |  <- glass buttons over the art
|########################|  <- art melts into the room
| Title, display 34      |  left aligned
| Artist (accent)    (h) |
| ~~~~~~~o-------------- |  wavy seek
| 1:02             -2:19 |
| ( glass slab:          |
|   shuffle prev [PAUSE] next repeat )
| Up next: cover, title  |
+------------------------+
```

**Rules**
- Glass only for chrome floating over imagery (dock, Now Playing controls, buttons over art), never content cards.
- No middle-dot metadata strings, no ALL-CAPS labels, no eyebrow above headings.
- Motion: one orchestrated moment (the cover's flight between dock and Now Playing); everything else answers touch.
