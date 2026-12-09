# Milestone 3: UI shell

## Structure
`ui/src/lib` holds logic (stores, mock backend, theme, colour, shortcuts); `components/` and `pages/` are Svelte.
The UI never invents player state: `PlayerStore.state` is replaced only by what the backend pushes
(`player-state` event). Commands go out through typed `dispatch`. The shapes (`CommandDto`, `PlayerStateDto`, ...)
are generated from Rust by ts-rs, so a mismatch fails type-checking rather than at runtime.

`Backend` has two implementations: Tauri (`invoke`/`listen`) and `MockBackend` (browser dev and tests).

## What is real and what is simulated
Real: the `pyxee-core` queue and state machine, the typed Tauri commands/events, session save/restore
(`session.json` in the app data folder), the UI, theming, Mica.
Simulated: audio. `crates/app/src/sim.rs` plays the engine's role (load delay, audible, position, gapless
handover, prefetch, radio) so the real state machine drives the UI. Demo tracks only; since milestone 4 it runs only with PYXEE_SIM=1.


## Layout
The **sidebar** on the left, the **page** in the middle, the **panel** on the right and the **player bar** along the bottom.
- **Wide (>= 900 px)**: the sidebar is 268 px: the logo and name (no status under it: the player bar shows what plays,
  and the offline entry says when the PC has no connection), the four places as rows (icon and name), **Playlists** with a + to make one (Liked songs with its count, Recently played and On
  this device, each opening Library on that tab; then your playlists with their covers and **Create playlist**) and, at the foot,
  **Offline songs** (how many songs are kept and how much room they take, with a meter of the limit; it opens Library > Offline),
  **Settings** and **About** (the version, the licence and what Pyxee keeps to itself: `AboutSheet.svelte`).
  The toggle beside the name folds it to 76 px of icons and covers (kept in `prefs.sideCollapsed`). The **top bar** runs over the page
  and the panel: **Back** and **Forward** (also Alt+Left, Alt+Right and the mouse's side buttons; `nav.back()`/`nav.forward()` keep
  up to 50 pages with what each showed), the search box (`/` or Ctrl+K focuses it). From 1440 px the panel (22 vw, 320 to 480 px) has three
  tabs (`Stage.svelte`, arrow keys move between them): **Queue** (the song that plays first, numbered 1 and marked, then what comes
  next, each with its cover and length; **Open queue** opens the Queue page), **Lyrics** (the lyrics, following the song) and **About**
  (a few lines about the artist when YouTube Music has them, `lib/about.svelte.ts`: asked once per artist, only while that tab is
  open, never for a file on this PC); before 1440 px the queue button opens the same panel as a drawer. The player bar has
  three parts: on the left the cover, the song over its artist, the heart, + (add it to a playlist), Lyrics and the queue; in the middle the transport (shuffle,
  previous, a big round play, next, repeat) over the seek line between its two times; on the right the output device (a pill with its
  name that opens a menu of the devices drawn in the theme, the chosen one checked; arrows, Home/End and Escape work in it;
  `DevicePicker.svelte`, the same choice as Settings > Playback), volume, full screen, the mini player (in the app) and Expand. The device's name goes
  under 1400 px and the device under 1200 px, Lyrics under 1100 px, the whole right group under 980 px. Before anything plays the bar
  says so and keeps its height.
- **Drop-downs** (Settings' themes, interface size, crossfade, loudness target, output device and offline limit; Explore's charts
  country) are `Select.svelte`, not a native `<select>`, whose list Windows draws in its own grey: a field that opens a list in the
  theme (the chosen option checked, a second line where one helps). It is the select-only combobox of the ARIA patterns: the button
  keeps the focus and points at the option the keys are on (`aria-activedescendant`); arrows, Home/End, Page Up/Down, typing a name,
  Enter, Space and Escape work as on a `<select>`, and Escape closes only the list, never the sheet behind it. The list opens below the
  field, or above it when there is more room there, follows a scroll of the page and closes on a press elsewhere. It is placed with
  `position: fixed` corrected by a probe, because a page that came in with a transform is what "fixed" is measured from.
- **Narrow**: page, with the navigation island floating over it, then the dock (a one-line player with the seek line along
  its top edge). The search box and Settings are at the top of the page.
- **Home**: the featured banner (what plays, a mix of your songs, today's playlists), **Your mixes**, **Recently played** and **On repeat** (see *Identity* below).
Page margins grow at 1600 and 1920 px, and Now Playing has no width cap (a bigger cover and a wider queue column at 1280 and 1536 px).
Click the cover (deck or dock) to open Now Playing (Up next / Lyrics / Related). The Lyrics tab follows the song line by line; a line whose lyrics carry word timing (enhanced LRC, `<mm:ss.xx>` before each word) lights up word by word (`lyrics.words`, one timer for the next word or line, whichever is first). LRCLIB only gives line timing, so word timing comes from a lyrics file beside a song on this PC (`Song.lrc` next to `Song.flac`, UTF-8, at most 512 KiB, read before the network is asked). Under its seek bar a small chip names the codec and bitrate of the stream that is playing (`Opus · 139 kbps`); the app reports it once the stream has opened (`stream-quality`, from what the source resolved), and no chip is shown until then. The same four destinations (`lib/destinations.ts`)
feed the sidebar (`Navigation.svelte`) and the navigation island (`Island.svelte`).

**Navigation island** (narrow windows; `Island.svelte`, geometry in `lib/island.ts`). A floating pill with the four places
and a grip. It can be dragged from anywhere on it (a press that moves under 6 px stays a click) to one of five spots: bottom
left, middle or right as a row, or the left or right side as a column. On release the speed of the hand is carried 160 ms
forward and the nearest spot wins, so a throw goes where it points; it gets there by a damped spring (stiffness 420,
damping 30) that starts with that speed, played as one Web Animations transform with a `linear()` easing (no per-frame
script). Its corners follow the page: a pill away from the corners, and each corner tightens smoothly, within 96 px of a
page corner, towards the radius concentric with it (`cornerRadii`). Size and corner changes are one-shot CSS transitions.
The grip's arrow keys move it between spots and a live region says where it went; the spot is kept (`pyxee.islandAnchor`).
Scrolling a page down 48 px hides it off the edge it lies along, scrolling up 24 px (or reaching the top or the end, a new
page, or focusing it) brings it back. The page keeps room for it along that edge so the last rows scroll clear. Reduced
motion: no spring and no transitions, it moves at once.

**The window frame is the system's.** The main window has the normal title bar and borders of the desktop (and a shadow); the page draws
nothing above its shell. Mica still shows through, because the window is created transparent. The mini player and the flyout are
frameless (they have their own drag regions). There is no setting for the frame.

**F11** switches full screen (`setFullscreen` in `lib/windowControls.ts`); in full screen the window has no frame, and the page follows
the window's state through its resize events.

## The 1.0 skin

The look moved from restrained Windows 11 Fluent to something livelier (a block at the end of `app.css`; it overrides the layered rules
above it and is the place to change the look):

- Rounder (`--r-sm/md/lg` 9, 14, 22 px) and pill-shaped buttons, chips, tabs and search.
- A second colour, `--accent-2`, a step around the colour wheel from the accent (so it follows every theme and the cover's colour); the
  washes and the Now Playing page use it. `--gradient-accent` is the plain accent (buttons and play buttons are one flat colour).
- A soft pool of the cover's colour behind the shell (the canvas); in wide windows the sidebar, the Now playing panel and the player bar float on
  it as separate rounded pieces with room between them, and the page has no box.
- Rows have no hairlines; the playing one is washed with the accent. Cover tiles and Tune in cards lift and tip under the pointer.
- Everything is drawn once (gradients, shadows) or reacts to the pointer and stops; nothing runs on its own. The only CSS rule that is
  tested is that nothing animates without end (`css-budget.test.ts`).

## Theming and Mica
CSS variables on `<html>`: `data-theme` (dark/light, follows the system unless overridden) and `data-backdrop`.
On Windows 11 the app asks for Mica (`window-vibrancy`); if that succeeds the backend reports `mica` and the page
background becomes transparent with translucent panels. On Windows 10 (or if Mica fails) it stays solid.
### Colour from the cover

On by default ("Color from album art"; a choice saved earlier is kept). The whole theme is made from the cover of the song that is
playing (`paletteFromArt` and `paletteFromRoles` in `lib/color.ts`): background, panels, lines, text and accents take its hues, and
the chosen theme still decides dark or light. With no cover the chosen theme shows.

Colours are placed by **tone** (`lib/tonal.ts`): a hue and chroma in OKLCH at a lightness that equals CIE L*. L* depends on
luminance only, so the WCAG contrast between two tones is known before the colour is: every surface and text colour has a fixed
tone (`SURFACE_TONES`, `ACCENT_TONES`), and body text, secondary text and accents read on every cover. `tonal.test.ts` checks this
over every 12 degrees of hue, grey to saturated, one-colour and three-colour covers, both schemes. A colour a screen cannot show
keeps its tone and gives up chroma. Yellows turn toward amber as they darken, and orange-to-olive hues take less colour on dark
surfaces, where they otherwise read as mud. Cover art itself is never recoloured.

## Mica-safe colours (fixed after the first Windows run)
Under Mica the page background (`--bg`) is deliberately transparent, so nothing that must stay readable or opaque may use it.
Three tokens are never touched by Mica: `--on-fg` (icon/text colour on a solid foreground button, the play button),
`--solid` (base of full-screen overlays such as Now Playing) and `--solid-2` (menus, sheets, the suggestion list).
`ui/src/lib/design-contract.test.ts` fails if a component paints text with the page background again, or if an overlay stops
using an opaque colour.

## Scrolling
The window never scrolls as a whole. Now Playing (header, art, title, seek bar, controls, tabs) is fixed and only the
Up next list scrolls; on narrow windows the art shrinks to leave room for the list. Queue, Library, Playlist and Search use
`ScrollPage`: header pinned, body scrolls. Home and Explore use it too. Layout tests assert which element scrolls.

## No native dialogs
Menus are an in-page `Sheet` (focus trap, Escape, restores focus); messages are `Snackbar`s with Undo.

## Accessibility
Real buttons, `aria-label`s on icon buttons, `aria-pressed` toggles, `role=tab`/`tabpanel`, a real `<input type=range>` for
seeking (arrow keys work, `aria-valuetext` reads "1:23 of 3:42"), visible focus ring, reduced motion respected everywhere
(skeletons, the playing bars, sheets and Now Playing), controls at least 32 px.

## Keyboard (in-app)
Space play/pause, Left/Right seek 5 s, N next, P previous, Esc close Now Playing, `/` or Ctrl+K jump to the search box.
Ignored while typing in a text field. Arrows are left to the widgets that use them (sliders, selects, tab lists, menus);
a focused button keeps Space, except a song row the mouse just clicked, where Space is play/pause (and its key release
is swallowed, so the row is not pressed again). On the seek bar the arrows move 5 s (Shift 10 s); the thumb stays where
it was put until the player's position reaches it, and the time labels show where it is held. Global media keys come with SMTC in milestone 6.

## Identity: Sidebar, Page, Player bar
- **Navigation** is the sidebar in wide windows and the navigation island in narrow ones (see Layout); a pill behind the chosen place slides from one to the next (`.rail-indicator`: a transform only; every place is the same height). Search is on the top bar in wide windows and at the top of the
  page in narrow ones. Library sections and search filters are `Segmented` controls (plain tabs on a hairline, accent underline).
- **Lists are tables.** `TrackList` draws the column names (#, Title, Artist, Time) and `TrackRow` the rows: place number (a play mark
  on hover, moving bars on the song that is playing), small cover, title, artist, length. The artist gets its own column when the
  *list* is wide enough (a container query), whatever the window does. Row buttons (like, menu) appear on hover or focus; a
  touch screen always shows them. Queue, Up next and playlists share `EditableRow`.
- **The song that is playing is marked in every list** (accent title, bars), not only in the queue.
- **Type**: Segoe UI Variable for everything read in quantity (rows, labels, buttons), **Figtree** for headings, song titles and lyrics:
  bundled with the app (`@fontsource-variable/figtree`, a weight axis; nothing is fetched), kept to a medium weight
  (`--w-display` 650 for titles, `--w-display-soft` 600), since at its heaviest it looks cartoonish. Sizes follow 12/16, 14/20, 18/24, 20/28, 30/36, 40/52 and
  larger display sizes that scale with the window. Everything is written in sentence case; there are no all-capital labels. Times use
  tabular figures. Scripts the face does not cover fall back to the system's.
- **Stage** is the layout of a wide window: the window is a canvas (the theme's background with one soft pool of the playing cover's colour,
  `--canvas-tint`, set by `App.svelte`; Home sets `--page-tint` from its own top card while nothing plays) and the chrome floats on it as
  three raised pieces with big corners and no page box between them: the **sidebar** on the left (`Navigation layout="rail"`: the name, Home, Explore, Library and Queue as rows, your playlists, what is kept
  offline, Settings and About; a pill behind the chosen row slides with one transform), the **top bar** over the page (Back, Forward and the search
  box), the **player bar** along the bottom (see below) and, from 1440 px, the **Now playing panel** on the right. The page's content is one centred column (max 1220 px; 1560 px from a 2200 px window, 1880 px from 3000 px and 2200 px from 4000 px, so an ultrawide or a 4K screen at 100 % is not a strip in the middle) straight on the canvas. In a
  narrow window the navigation island holds the four places, Settings sits beside Search and the mini player is a floating strip at the foot.
- **Home** leads with a **banner** (`section.banner`, a carousel: arrows, dots, and a slide that comes in from the side it was
  turned to). Its first slide is the song (what plays, or the last one): the title set large, the artist, whether it plays, and the
  ways in: Resume/Pause, Save (likes the song), Liked songs (with the count), Surprise me (a radio from one of your songs at random)
  and More. With four or more songs you come back to, the next slide is **Your mix** (the covers as a mosaic, Play and Shuffle); then
  up to four of **today's featured playlists**, each with why it is there and Play now. Only playlists of a genre you play are
  featured: a genre that matches nothing of yours is left out rather than filled with a random pick. **Your mixes** is a row of
  cards made from your own listening (`lib/mixes.ts`): the artists you play most (each one a song credits first), each with up to
  three artists you play in the same sittings (plays less than 45 minutes apart), and the songs of theirs you played or like, the
  one you play most first and the rest in an order of the day. A card is four of the mix's own covers with the theme's accent rising
  from its foot under the mix's number and name ("Sān-Z Mix"), the artists and the count under it, and a round play button that
  comes up under the pointer. Featured playlists (`lib/featured.ts`,
  `featured.svelte.ts`) are picked on this PC: once a day YouTube Music's genre list and the pages of its first 12 genres are read
  (as Explore reads them) and kept in `pyxee.featured`; your history, read from this PC, weighs each artist (a play counts half as
  much every two weeks), a genre scores by the artists of yours on its page, and the playlists are dealt from the genre of the song
  playing now, then the genres you play most, in an order that changes each day. Nothing about you is sent. Then **Recently played**
  (a table: # / Title / Artist / Time, the songs you played last without the one on the banner; See all opens Library > History, Play
  recent queues them, the row menu can take a song out of the history) and **On repeat** (a numbered chart of what you play most and like, without what is already above; two columns
  when the page is 820 px wide or more). Nothing is listed twice on the page, and nothing on it scrolls sideways except the shelves
  (their bleed is `--bleed`, the page's own padding). The look chosen in Settings (blur, aurora, gradient, vinyl) paints behind the
  top card, faded out on every side. **Clicking a song on Home or in an Explore shelf starts a radio from it** (`playPick` in
  `lib/radio.ts`: the song plays and similar songs are queued behind it, the rest of the shelf is not); a file on this PC has no radio,
  so a click there plays the list from that file. The buttons that say Play all or Play recent still play the whole list. "Tune in"
  (`TuneIn.svelte`, a row of `MixCard`s, one per song you come back to; the song playing now is left out, an artist is shown once)
  starts a radio too.
- **Look**: the app takes its colour from the cover of the playing song (see *Colour from the cover*). With that off, or before a
  cover is known, the chosen theme shows. There are five dark themes (Studio, the default: violet-black with a coral accent `#ff6b5e`;
  Ink; OLED black; Deep blue; Graphite and gold) and five light ones (Daylight, the default: warm paper, vermilion `#a63d12`; Frost; Sky;
  Rose; Mint). A theme saved by an older version that is gone now moves to the nearest kept one of the same scheme (`RETIRED_THEMES`). The logo keeps its own red; the UI accent does
  not (a test keeps the defaults away from YouTube red). Covers have a small corner like a record sleeve; buttons and chips are pills.
- **The player bar** has three parts: the song (cover, title over artist, heart, +, lyrics, queue), the transport with a big round play
  button over the seek line and its two times, then the output device, volume, full screen, the mini player and expand. The Now playing panel's cover steps back while paused and springs
  forward when the song goes on.

## Design tokens
`app.css` has three tiers. (1) The seven theme colours, written by `theme.apply()` as `--t-*` (and the opaque `--solid`,
`--solid-2`, `--on-fg`). (2) Semantic tokens mixed from them: `--layer`, `--hover`, `--press`, `--selected`, `--stage-wash`,
`--focus`, plus radii (`--r-sm/md/lg` = 6/10/16), the hairline `--rule` and the cover's `--glow`, motion (`--dur-fast` 120 ms, `--dur-base` 200 ms, `--dur-slow` 360 ms, `--ease`, `--ease-out`) and layout
(`--deck-h`, `--lane-w`, `--page-pad`). (3) Component classes in `@layer components` (`.btn`, `.icon-btn`, `.segmented`,
`.trow`, `.deck`, ...) that read tier 2 only. Components use those and a few layout utilities; a new theme needs no CSS change.
Primitives: `Button`, `IconButton`, `Toggle` (a real checkbox drawn as a switch), `Segmented`, `PageHeader`, `SectionHead`,
`MenuItem`, `PlayButton`, `LikeButton`, `VolumeSlider`, `PlayingMark`. Motion answers something that happened. Pages slide past each other on a shared axis in the order of the tabs (a view transition named `page`, old page out in 160 ms, new page in on `--ease-out`), the cover on the deck or dock grows into the one in Now Playing and back (a container transform: `data-np-source` and `.stage-art` share the name `np-cover`), and where view transitions are missing the plain arrival (`.route-in`) stands in. Small things settle on springs (`--spring`, `--spring-pop`, sampled from a damped spring; `springOut` and `springPop` in `lib/motion.ts` are the same curves for script): the bar under the chosen tab, the release of a pressed button, the play and pause icon, the cover's play button, the slider thumb, Now Playing, sheets. A new song's cover dissolves into the old one's place through a view transition (`crossfadeCover`: both are the named element `cover-now`; the browser fades two snapshots on the compositor), and its glow, a layer drawn once, fades in; webviews without view transitions bring the cover up from a slightly larger size instead (opacity and transform only: no blur, no animated shadow). Only one view transition runs at a time, which is why the accent colour still glides with its registered property rather than through a transition of its own; a cover's picture fades in over the song's colour as it loads; a heart pops when it is switched; a row the person removes (or brings back with Undo) leaves and arrives with a short slide and fade (a list replaced as a whole swaps without it); the line being sung in synced lyrics comes into focus (full size and opacity) while the rest fade and shrink with distance (no blur: a blur per line would be a filtered layer each); rows and cover tiles reveal themselves as they scroll into view (see *Rows reveal on scroll* below); the accent glides to the next cover's colour (registered `--accent`) and a progress bar fills smoothly (registered `--pct`). Loading placeholders get a sheen; nothing else loops while the window is idle. Script motion goes through `lib/motion.ts`, which drops
lengths and distances to nothing when Windows asks for less motion; CSS motion does the same with `prefers-reduced-motion`.
Forced-colour modes (Windows High Contrast) get outlines where colour alone told things apart: text-field focus, the song that plays, the tab bar and slider thumbs.

## Scroll bars
One rule set in `app.css`: thin, rounded, tinted from `--fg` (so every theme and Mica work), quiet at rest, clearer when the
pointer is over a list, accent while dragged. Scroll areas that are not a form control (`ScrollPage`, the Now Playing
list, Explore) carry `data-scroll tabindex="0"` so the keyboard can scroll them. `design-contract.test.ts` guards both.

## Explore
A shelf of similar songs per seed (likes first, then recent plays, one per artist; the history itself is Home's "Recently played" and Library's History, not a third copy here), which
come from `related_get` (`MusicSource::related`, a YouTube mix). YouTube Music's own Explore page (Trending, new albums and
singles) is not shown: it was mostly this week's bulk releases. Everything loads one request after another, stops early on
offline / rate-limited / tool-missing, and is cached for the session (Refresh asks again). Mashups, AI-made songs and covers, study
loops and anything over 15 minutes are filtered out of every shelf (`isJunk` in `lib/explore.ts`; a title filter, so it
catches the plain giveaways only). Cover shelves scroll sideways and are paged by the arrows in their heading.
Logic: `lib/explore.ts` (pure), `lib/explore.svelte.ts`, `pages/Explore.svelte`; Rust: `crates/sources/src/ytmusic.rs`.

**Genres.** Above the shelves sit YouTube Music's own "Moods & genres" as chips (`GenreChips.svelte`): *For you* is the page
above, and anime, J-Pop, K-Pop (and J-Rock, city pop, Vocaloid, C-Pop) come first in front of the rest in the website's own order
(`lib/genres.ts`); the rest are behind *More genres*. Picking one swaps the page for that genre's page: YouTube Music's own
playlists (a cover plays the playlist: `PlaylistGrid.svelte`, `playlist_tracks_get`, one request for its first page of songs) and
its song shelves. Album shelves are left out of genre pages on purpose: the albums feed is whatever distributors released this week, where
bulk-made releases pile up, while the genre pages are editorial picks. Rust: `genres_get`, `genre_get`, `playlist_tracks_get` (`MusicSource::genres`, `genre`,
`playlist_tracks`; the website's `browse` endpoint with `FEmusic_moods_and_genres`, `FEmusic_moods_and_genres_category` and
`VL<playlist id>`, no yt-dlp run). Genres load once per session after the page, a genre is asked once per session (Refresh asks
again), and a failure only hides the chips or shows a notice with *Try again*.

**Charts.** The *Charts* chip (after *For you*) swaps the page for YouTube Music's charts (`charts_get`,
`MusicSource::charts`; `browse` with `FEmusic_charts` and, for a country, `formData.selectedValues`). The country select
lists the countries the page offers (`ZZ` is the world); with none chosen YouTube picks one for the connection. The country
picked is kept (`pyxee.chartsCountry`), each country is asked once per session, an older answer is dropped. The page's
playlist shelves (video charts, genre charts) are cover grids that play; *Top artists* is a ranked list (`ArtistRanks.svelte`):
a row opens the artist, the radio button plays the artist's station. Podcast shelves are left out. The country of each
option is read from its `formItemEntityKey` (base64 of a protobuf holding `explore_charts_country_menu_…<CC>`).

**Stations.** `station_get` (`MusicSource::station`; the `next` endpoint with a `playlistId` and no video) plays a YouTube
Music station: an artist's own (`RDEM…`, from the artist header's *Start radio* or a chart row's *Start mix*) or the radio of a
playlist or release (`RDAMPL<id>`). `playStation` in `lib/radio.ts` plays its songs from the top (up to 50); when a station
cannot be had it falls back to the song radio of a given song (the artist's first top song, the release's first song).
The artist page's *Mix* and the release page's *Radio* use it.

## Artist page

**Go to artist** (a song's menu, Now Playing's too) opens `Artist.svelte`. A credit that names several artists ("Robin, HOYO-MiX & Chevy",
split by `creditedArtists`) is no one artist's name: it goes straight to the search with the Artists filter for that credit (`findArtists`),
which lists each of them. When one of those artists has the whole credit as its name (a duo such as "Simon & Garfunkel", or "Wren &
Co."), that artist's page opens at once. A song carries its artist only as text, so for a single name the page first asks
`artist_find` for the channel id: it runs the songs search for that name and takes the artist of that name (compared without regard to
case) from the rows' linked artist columns. No match: the page hands over to the same Artists search for the name, never to a songs search
(whose results only share words with the name). An artist in the search results (a face with the Artists filter, a row in All) opens that
artist's page with the channel id its key carries (`yt-channel:<id>`, `artistIdOf`), with no lookup by name. With the id, `artist_get` browses the channel and `parse_artist` reads it: the header (name, the banner as the picture itself: asked for by width only, since a height or crop option makes YouTube's image service cut it to 12:5 around the middle, "monthly audience"),
the Top songs rows, and each carousel by what its cards are (music video cards: songs; album, single and EP cards: a shelf of releases that
play through their own playlist id; playlist cards: playlists; artist cards: "Fans might also like"), and the About text. The page opens
with the picture (whole, at most 480 x 280 px) and the About text beside it (four lines, Show more), the text under the picture when the row
is too narrow; a picture that does not load is taken away rather than left as an empty box. The banner address keeps only its width and
quality: a `dc` option (`-dcGXOQaq0G`) makes the image service answer 400. A shelf the page
lacks is simply not drawn. Opening a similar artist uses its id and skips the lookup. The page shows what it could not open with Try again
and "Search for the artist instead" (the same Artists search). The parser is tested on trimmed real captures (`crates/sources/src/testdata`).
An artist page is kept in memory (`PageCache` in `crates/sources/src/pagecache.rs`, 64 pages): for 30 minutes it is shown without
asking again, and for 24 hours it is shown instead of an error when YouTube cannot be reached, is limiting requests or refuses.
The charts are kept the same way (8 countries).

## Search: albums and playlists
The *Albums* filter asks YouTube Music's own albums tab (`params` `EgWKAQIYAWoMEA4QChADEAQQCRAF`, as ytmusicapi lists it; no
yt-dlp fallback, which has no album search). An album row (`MUSIC_PAGE_TYPE_ALBUM`, its `OLAK5uy_…` playlist id from the
cover's play button) and a playlist row open the release page (`Release.svelte`), which lists the songs through
`playlist_tracks_get` and offers Play, Shuffle and Radio.

## Import from a link
**Library** -> **Playlists** -> **From a link** (`LinkImportSheet.svelte`) takes the link of a public playlist, with no
account and no developer setup (`playlist_import_link` in `crates/app/src/link_import.rs`). Only services that hand out a
public playlist's songs in the open are read: a YouTube or YouTube Music `list=` link is read from YouTube Music itself
(its name from the page's header, its first 100 songs, saved as they are, nothing matched), and a Deezer playlist link
(`deezer.com/<lang>/playlist/<n>`, or a `link.deezer.com` share link, whose one redirect is followed only to a Deezer
playlist) through Deezer's public API, 100 songs a request, at most 500, then each song is found on YouTube Music like a
song list (`import_song_list`, with the same progress). Spotify, Apple Music, SoundCloud and Tidal links are recognised to
say what works instead: their playlists cannot be read without an account (or without scraping pages, which Pyxee does
not do); a Spotify link offers **From Spotify**.

## Spotify import
Only the listener's own playlists, through Spotify's official Web API and the listener's own Spotify app; no Spotify audio
and no cookie login. **Settings** -> **Connections** takes the app's client id (32 hex digits, saved in `shell.json`) and
**Connect** runs the authorization code flow with PKCE (RFC 7636, S256) in the browser, coming back to a one-shot loopback
server on `http://127.0.0.1:<free port>/callback` (Spotify allows a loopback address registered without a port; `localhost`
is not allowed). The refresh token is kept in the Windows Credential Manager (`Pyxee Spotify sign-in`; elsewhere in memory
only); the access token only in memory, renewed a minute before it ends. **Library** -> **Playlists** -> **From Spotify** lists
Liked Songs and `/me/playlists`; picking one reads `/playlists/{id}/items` (or `/me/tracks`), at most 500 songs, and imports it
like a song list: one YouTube Music songs search per song, matched by title, artist and length (`import_song_list` in
`playlist_file.rs`, with the same progress). Since February 2026 an app in development mode reads the items only of playlists the
user owns or collaborates on; the others come without a count and cannot be picked. Requests follow only `next` links under
`api.spotify.com`, wait out a `Retry-After` of up to 30 s twice, renew once on a 401, and forget a sign-in Spotify refuses.
Code: `crates/app/src/spotify.rs`, `lib/spotify.svelte.ts`, `SpotifySection.svelte`, `SpotifyImportSheet.svelte`.

## Now Playing > Related
Songs similar to the one being shown, from the same `related_get` command as Explore (`MusicSource::related`, 20 songs).
Rows are the usual track rows: click plays that song with the rest of the list queued after it, **Play all** plays from the
top, and the row's heart and menu give like, play next, add to queue and add to playlist. `lib/related.svelte.ts` asks only
while the tab is showing, waits 600 ms on a song first (skipping through songs asks for none of the skipped ones), asks at
most once per song per session, drops the answer for a song the user has left, and never retries a failure by itself. After
offline / rate-limited / tool-missing the other songs show the same message for 30 s instead of asking. A failure shows the
message with **Try again**; an empty answer says no related songs were found. Component: `components/RelatedPanel.svelte`.

## Themes
A theme is seven colours (`bg`, `surface`, `surface2`, `line`, `fg`, `muted`, `accent`) plus a dark/light base
(`ui/src/lib/themes.ts`). `theme.apply()` writes them onto `<html>` as `--t-*` variables; `app.css` maps them to the
tokens components use and keeps the built-in Ink and Frost (ids `dark` and `light`) values as fallbacks. Text on filled buttons and on the accent is
derived (`readableOn`), so a light dynamic accent never gets white text. Under Mica a grey theme background stays transparent
and a coloured one tints the backdrop (`--t-mica-tint`); panels are a veil of the text colour, so they suit any theme.
Custom themes (up to 30) live in `localStorage` with the other theme settings (every `pyxee.*` entry is also copied to `ui-prefs.json` in the data folder by `lib/persist.ts`, and put back at start if the web view lost it or kept an older copy (`pyxee.savedAt`, set by `persist.touch()`, says which is newer); a new place that writes one must call `persist.touch()`, a test checks this); every built-in is tested for contrast.
The `set_window_theme` command makes the native frame follow a fixed theme (`null` follows Windows again).

## 1.0 polish

- **Interface size** (Settings -> Appearance, real window only): Automatic, 100%, 125%, 150% or 200%, applied as the webview's
  page zoom (`lib/uiscale.ts`, capability `core:webview:allow-set-webview-zoom`). Automatic only enlarges a window that is
  at least 2400 px wide at a 100% Windows display scale (a 4K monitor left unscaled), in quarter steps up to 200%.
- **Short windows** (900 px wide or more, 760 px high or less) get a slimmer top bar and deck and a smaller page title.
- **Queue lane** (1440 px and up) stays in place with a friendly empty state while nothing plays, so the page does not shift.
- `--accent-ink` is the accent used as text (pulled toward the text colour, 4.5:1 on the selected row); `--accent` stays for fills.
- A song without a title or artist shows "Untitled" / "Unknown artist" (`titleOf`, `artistOf`); titles use `dir="auto"` for right-to-left text.
- The seek line is 6 px; while a mouse or pen is over it a small bubble shows the time you would jump to (`Seek.svelte`, only pointer moves update it). Now Playing eases its cover down to 93 % while paused and back on play (one transform transition), and search shows a Top result card above the song list. Liking a song also sends a one-off ring out of the heart (`burst` in `lib/motion.ts`).
## Look options (Settings > Look)
Every choice is a data attribute on `<html>` (`data-corners`, `data-surfaces`, `data-panels`, `data-covers`, `data-hero`, `data-tune`;
`lib/look.ts` holds the choices, `lib/look.svelte.ts` saves them in `pyxee.look` and `App.svelte` applies them). The default of each
has no attribute, so the base rules are the default look and each option is one block at the end of `app.css`.

| Option | Choices | How |
|---|---|---|
| Corners | Round, Soft, Square | `--r-sm/md/lg/xl`, `--r-art` and `--r-pill` (buttons, tabs, the bars) are redefined; everything uses the variables |
| Surfaces | Vivid, Flat | Flat sets `--gradient-accent`/`--accent-2` to the one accent and `--glow` to nothing, and drops the tilts and shadows |
| Panels | Floating, Docked | Wide windows only: the cards become one surface cut by hairlines |
| Cover shape | Rounded, Square, Circle | One rule on the cover classes (`.thumb`, `.cover-art`, `.hero-art`, `.mix-art`, ...) |
| Home top card and Now Playing | Blur, Aurora, Gradient, Vinyl, Plain | Blur is the canvas of before; the others are painted with CSS from the cover's colors (`--hero-a/b/c`). Vinyl slides a record out from behind the cover once per song (`disc-out`). Now Playing's page follows the same choice (`data-wash` on `.np-root`, softer so the text stays readable; Vinyl is its two-glow wash without the record); **Flat surfaces always give it a plain page**. Aurora, Gradient and Vinyl are one opaque layer (`components/Wash.svelte`: `.hero-wash` on the card, `.np-wash` on Now Playing); a new cover's colors fade a new layer in over the old one (opacity only), so nothing is repainted while it blends. The "Tune in" cards do the same with `.mix-bg` |
| Explore: Tune in cards | Album colors, Theme color | The cards take the cover's two colors (`--mix-a/b`), deepened until white words read (4.5:1, `cardTones`) |

A cover's colors (`lib/color.ts`, read from a 32x32 copy of the picture's centred square: YouTube's 16:9 stills have the square art in the middle and two bars of a dark colour beside it, almost half the picture, which are not the cover and once turned a grey cover brown) are found in OKLCH, where equal steps look equal. Every pixel with some chroma (the floor is lower for dark pixels) votes for its hue with the size of its chroma, so a broad area of a muted colour does not lose to a speck, and the faint warm or cool cast of a grey sleeve does not count at all. The strongest hue is the main colour, the next one at least 45 degrees away is the second, and a third hue the third; a hue needs 4 % of the picture. If the picture has too little colour altogether (the chroma of its coloured pixels, summed, under 0.008 per pixel: measured on real covers, grey sleeves with a cast are under 0.004, a black cover with a red logo is 0.011), it has no hue: its main colour is a grey and its theme is neutral (a hue taken from stray pixels turned a grey cover pink). The second colour, when no other hue exists, is the near-black beside the main one (a yellow sleeve with black type is yellow and black) or the same colour a little darker. Nothing is turned around the colour wheel: that made a yellow cover green. A yellow that is darkened is turned toward amber (`deepHue`, and `warmedHue` for tonal colours), as at a low lightness the hue of yellow reads as olive, and `--accent-2` (the gradient's second colour, a step of +58 degrees in OKLCH) steps the other way for a yellow or gold accent. Material's own seed scoring (`@material/material-color-utilities`) was tried on the same covers and not adopted: it picks the faint pink cast of a grey cover, falls back to Google blue (`#4285F4`) for a cover without colour, and its yellow theme is olive.
| Progress bar | Smooth glide, Steps, Once a second | `seekMode` (`lib/seekmode.svelte.ts`), saved as `pyxee.seek`; see `docs/performance.md` |

The cover's colors come from `coverColors` (`lib/color.ts`: a 32 x 32 sample, the strongest hue and the strongest one of another
hue, kept per cover, several cards asking for one cover share one read) through `coverColorsOf` (`lib/covercolors.svelte.ts`). They
are read only for the looks that use them. The colors blend from the stand-in (hash of the song) or the theme's to the cover's
over 700 ms; the registered `<color>` properties do that, they end by
themselves and repaint only the card while they last.

## Home at every size
The top card's cover is sized by the window's width and height (`--stage`: 160 to 340 px) and its title with it, so a window that is
not maximized still shows the card and the shelf under it. A column 460 px wide or less (a window docked beside other work) puts a
96 px cover beside the words and lists the recent songs as rows. ("Tune in", Explore's, is one row that scrolls sideways: the buttons
in its heading page it; `SectionHead` finds the shelf past the one-line hint.) `?home` on the standalone demo's address gives it a
listening history and a few likes so Home shows its full layout.

## Not verified here
Everything runs in tests (jsdom) and compiles against Tauri on Linux, but the sandbox has no Windows WebView2, so the
real window, Mica and DPI behaviour need a first run on your PC.

## WP1 notes

- **Settings** (gear: the top right) holds Appearance, and Diagnostics while logging is on (it is off by default; `LogInfoDto.enabled`). Sheets stack in the order they were opened
  (z-index 100 and up, above Now Playing at 40); the snackbar sits above them (1000).
- **Covers** go through `lib/thumb.ts`: YouTube's 4:3 stills have black bars baked in, so small covers use `mqdefault`
  (16:9, no bars), big ones `maxresdefault` then `hq720` then `mqdefault`; Google cover URLs are resized to the displayed
  size. `Thumb` centre-crops (`object-cover`) and moves to the next URL on a 404.
- **Unknown length**: the seek bar becomes a non-interactive "length unknown" bar and only the elapsed time is shown.
- **Reordering** uses pointer events on the drag handle (`lib/reorder.ts`), not HTML5 drag and drop, which a Tauri
  window on Windows can swallow. Arrow buttons stay. Up next (Now Playing) can also be dragged and has Play next.

## Motion: signature additions
The new motions share one idea: the queue is something with weight, and the accent colour is light. Each is a one-shot that
ends by itself, moves only `transform` or `opacity`, does nothing while a song plays, and stands down under
`prefers-reduced-motion`. Each has its own commit, so it can be reverted alone.

- **Video behind Now Playing** (`VideoBackdrop.svelte`, Settings > Layout, off by default). A video file of yours (MP4 or
  WebM), muted and looping under a veil of the page colour so the text keeps its contrast. It runs only while Now Playing is
  open, the window is visible and a song plays; otherwise it holds its frame (a paused video decodes nothing). The window
  plays it from a `pyxeevideo` address answered by `crates/app/src/backdrop_video.rs` in byte ranges; the address carries no
  path and only the one chosen file is ever opened (the choice is kept in `backdrop-video.txt` in the data folder).
  Or the playing song's **music video from YouTube** (opt-in, off by default; see `docs/privacy.md`): `video_streams_get`
  (`MusicSource::video_streams`, `innertube::fetch_videos`) asks the player endpoint, the same client ladder as audio, for
  the video-only streams at most the chosen height (720p to 4K) tall, tallest first, then VP9 before H.264 before AV1, with
  HDR and ciphered streams left out. The window shows the first one `canPlayType` accepts, muted and not looping, and puts
  it back where the song is when a position report finds it more than a second off (`resync`), so a seek or a SponsorBlock
  skip carries the picture along. It is asked for only while it would be seen, once per song and size; songs from your own
  folders have none.
- **Spoiler veil** (`Veil.svelte`, `lib/veil.ts`, `lib/revealed.svelte.ts`). The Queue's *Hide what's next* (off by default,
  remembered) covers every song still to come, in the Queue, the Up next lane and Now Playing's Up next, with a field of fine
  dots on a canvas: drawn once, redrawn only on a pointer move (the dots part around the pointer), and pressed away with one
  520 ms run of frames in which they drift out from the press and fade. Nothing runs while it is left alone; under reduced
  motion a press reveals at once. Titles are kept out of menus and button labels too ("Remove song 4 from queue"); a revealed
  song stays revealed for the session.
- **Queue timeline** (`lib/queuetimes.ts`). Each song still to come shows when it starts: a time of day while playing, "in
  12 min" when paused. Computed in play order, so shuffle is right; past a song of unknown length nothing is claimed.
- **Queue conveyor** (`lib/flip.ts`, `use:flipList` on the queue, Up next, the lane and a playlist). When rows are reordered
  (drag, the arrows, *Play next*), or the rows below a removed one close the gap, or the next song starts and Up next moves up
  by one, the rows that stayed glide from where they were to where they are (FLIP: one Web Animations `translateY`, `--ease-out`,
  `--dur-slow`, no stagger). A MutationObserver on the list is the only trigger, so an idle list costs nothing. Rows that arrive
  or leave keep their own enter and exit, and a list replaced as a whole has no row in common, so nothing glides. At most 40
  rows animate (the ones on screen). A second move within the glide restarts it from the new layout (a small jump). Reduced
  motion, a hidden window or a webview without `animate`: the rows just move.
- **Seek-line wake** (`SeekWake.svelte`, `.seek-wake` in `app.css`, on the deck and the dock). When another song starts, a streak
  of the accent colour runs once along the seek line (700 ms, `--ease-out`) while the new cover dissolves in: the accent as
  light. It is a 4 px clipped channel with one pre-rendered gradient moved by `transform` and faded by `opacity`; it has no fill
  after it ends, so nothing is left promoted or running (`animations=0` while a song plays). It is keyed by the song, so it also
  plays for the first song after the window opens. Reduced motion and forced colours: not drawn (it is decoration only).
- **Cover light follows the music** (`.deck-art[data-paused]`, set by the deck from `player.isPlaying`). The accent glow behind the
  deck's cover is the pre-rendered layer that already existed; now its **opacity** (the only thing that changes) is lit while a
  song plays and dimmed (0.28) while paused, loading or stalled, over `--dur-slow`. A new song's cover arrives with a dim glow
  that ignites when the sound starts. The glow's `glow-in` arrival no longer keeps a fill after it ends. One transition per
  state change, nothing while a song plays. Reduced motion: the tokens are 0 ms, so it switches instantly.
- **Shuffle swap and repeat turn** (`swapOnChange`, `turnOnChange` in `lib/motion.ts`, on the two buttons in Now Playing). The icon,
  not the button, answers a change: the shuffle arrows swap places (a 380 ms sideways shuffle) and the repeat icon turns once on
  `--spring` (backwards when repeat goes off). One Web Animations `transform` animation each, ended by itself; nothing when the
  control first appears, under reduced motion, in a hidden window or without `animate`. The easing is read from the CSS token with a
  plain fallback, so a webview that rejects `linear()` still moves.
- **Snackbar time rail** (`lib/rail.ts`, `.toast-rail`). A 2 px accent rail along the foot of a toast runs down in step with the
  toast's own timer, so the Undo window can be seen. The store (`snackbar.rails`) tells it how long the snack has left; the rail
  is one `scaleX` Web Animations animation (linear, compositor only), held while the pointer is over the toast or focus is in
  it, and carried on from where it stood over the time the timer has left. The same message shown again starts it full. It
  exists only while a toast is on screen, so the idle player has none. Reduced motion and forced colours: hidden (the toast's
  text and Undo button say everything).
- **Toss to queue** (`lib/toss.ts`, `.toss-dot`, `data-toss-dest` on the Queue tab and bar item). *Play next* and *Add to queue* in
  a song's menu throw the song at the queue: a 10 px accent dot leaves the row, arcs (a sampled quadratic curve) to the Queue tab
  and the tab bumps once when it lands (460 ms flight, 300 ms bump, `transform` and `opacity` only). The dot is created for the
  flight and removed after it; nothing is left running. Not thrown under reduced motion, in a hidden window, without `animate`,
  when the queue's door is off screen or behind an overlay (`inert`); the notice still says what happened. Not drawn in forced colours.
- **Theme crossfade** (`crossfadeTheme` in `lib/motion.ts`, used by `ThemeStore.update`). Choosing a theme, following the system or
  switching "Color from album art" crossfades the whole window through the root view transition (two snapshots faded on the
  compositor, `::view-transition-group(root)`, 300 ms) instead of cutting. While it runs `data-theme-fade` on `<html>` holds the
  accent's own 600 ms glide off, so the two do not blur. The new settings are applied inside the transition, so they land a
  moment after `update()` returns. The palette that follows the cover each song and the live preview in the theme editor never
  use it: only a person's own choice does, so it cannot cancel a song's cover dissolve (one view transition at a time). Without
  view transitions (WebKitGTK) or under reduced motion the theme simply changes.
- **Scroll edge under a pinned header** (`ScrollPage.svelte`, `.page-edge`). Once a page's body has scrolled past 8 px, a soft
  14 px edge fades in under the pinned header (opacity of a pre-rendered gradient layer, `--dur-base`), so the header reads as
  lying over the content; at the top it fades out again. It is driven by one state flip when the scroll crosses the threshold,
  **not** by a CSS scroll-driven animation (`animation-timeline`): such an animation is reported as running by
  `document.getAnimations()` for as long as the page exists, which would break `animations=0` while a song plays. It works on
  WebKitGTK too. Forced colours: not drawn (the header keeps its hairline).
- **Shell motion** (`app.css`, *The 0.10 shell*). All of it one-shot, transform and opacity only: the banner's slides come in from the side
  they were turned to (`slide-from-right`/`slide-from-left`), the panel's tabs with `face-in` (360 ms); a new playlist in the sidebar, a row arriving in the panel's Up next and the About
  text rise in once (`rise-in`); buttons on the player bar, the sidebar's rows and the hero's buttons press in (70 ms) and spring back
  (`--spring-pop`); cards lift under the pointer while their cover zooms slightly and the round play button grows in; the top bar's Settings cog (narrow windows)
  turns a sixth on hover and Create playlist's plus a quarter. Nothing repeats: the playing marks are still bars (`PlayingMark`), so a
  song that plays draws no frames of its own (`css-budget.test.ts`).
- **Failure nudge** (`.fail-in`, on the failure line of the deck, the dock and Now Playing). When a song fails, its message arrives with a
  short shake that settles (360 ms, `transform` and `opacity`, no fill) instead of just swapping the text, so a failure is felt
  as well as read. It runs when the message appears, once. Reduced motion: the message simply appears.
- **Rows reveal on scroll** (`reveal` in `lib/motion.ts`, `use:reveal` on `TrackRow`, `EditableRow`, the cover tiles of `CoverGrid`,
  `PlaylistGrid` and the Library, and the artist and playlist rows of a search; `[data-reveal]` in `app.css`). A row or tile waits
  invisible until it scrolls into view, however long the list is, then plays once: the row rises on `--spring` (16 px, from above
  when it scrolls in from the top) and its cover (`data-cover`, set by `Thumb` on the picture box and on the placeholder) pops in
  70 ms after it on `--spring-pop`, turning a little; the picture then fades in over it as it loads. Rows that come into view
  together (a page opening, a quick scroll) start one after another in reading order, 34 ms apart at most and all within 280 ms.
  Only transform and opacity, as Web Animations that end by themselves, with no fill after the end; the mark comes off as the
  animation starts, and the row is dropped from the one shared IntersectionObserver (which disconnects when no row is waiting), so a
  row that has played costs nothing and never replays. Replaces the fixed per-position stagger of a page's first rows. Reduced
  motion, a webview without IntersectionObserver or `animate`: nothing is marked and the rows are simply there; a hidden window or a
  setting switched on later: they appear without animation. A row that comes back through Undo keeps its own enter.
- **Search results arrive** (`route-in` on `.results` in `Search.svelte`). The results container arrives with the page; its rows
  reveal themselves as above. A filter change keeps the same container (results stay up, dimmed, while the next load). Nothing
  new in CSS; reduced motion already stills `.route-in`.

## The player as a sheet

The bar at the bottom (the dock in a narrow window, the deck in a wide one) and Now Playing are one sheet (`lib/sheet.ts`,
`lib/spring.ts`).

- **Pull up, pull down.** Drag the bar up and Now Playing rises under the pointer (the page behind stays visible and is covered only
  once the sheet is at rest); drag Now Playing down by its top or its cover (`data-sheet-grab`) and it follows. Moves under 8 px are
  still a click, a mostly sideways drag, a press on a slider and a secondary button are left alone, and the click a drag ends with
  is dropped. Past the top or the bottom the sheet gives way less and less (`rubber`).
- **Letting go.** The release speed is measured over the last 90 ms. A flick (900 px/s or more) goes the way it was thrown; slower, the
  place the sheet would coast to in 180 ms decides, against the middle (a third for closing). The settle is a damped spring
  (stiffness 340, damping 30: about 1.5 % overshoot) carrying that speed, simulated once in script and played as ONE Web Animations
  transform with a `linear()` easing; no per-frame script, and it ends by itself. A webview without `linear()` plays a plain ease
  out; under reduced motion the sheet is placed without travelling.
- **While it is held**, Now Playing's own slide and the cover's view transition stand down (`nav.morphing`), and `nav.sheetBusy`
  makes the buttons that open and close it wait. Pressing with touch is told apart from scrolling by `touch-action: none` on the bar,
  the top and the cover only.
- **Not verified here:** how it feels under a real finger or a high-refresh display; the gesture is exercised with a mouse
  in Chromium and with synthetic pointer events in the tests.

## The seek line as a waveform

Now Playing's seek line is the song's loudness shape (`lib/waveform.ts`, from `song-shape`; see `docs/engine.md`): 160 mirrored bars,
the unplayed part in a soft tone of the text colour and the played part in the accent. It is one static SVG used as a CSS mask
(`--wave`) over the same colours the plain line uses, in all three progress modes (the glide mode's scaled rectangle is inside the
mask), so playing adds no frames. The thumb becomes a thin playhead shown on hover and focus; the slider underneath is unchanged
(keyboard, `aria-valuetext`). A song not measured yet, a silent one, or one of unknown length keeps the plain line, and the dock and
deck keep the thin line. Forced colours use the system colours.

## Covers that travel

- **From a list to the bar.** A press on a control that holds a cover (a row's play button, a tile; `lib/coverorigin.ts`, one capture
  listener) is remembered for 2.5 s. If the bar then shows another song, that picture and the bar's new cover are the two ends of
  the named element `cover-now` and the browser carries the first into the second on a spring (a view transition). A picture that
  scrolled away or was removed is nothing to fly from.
- **Skip.** Otherwise the old cover slides out the way the queue moved (`--axis-dir`: forward or back) and the new one slides in from
  the other side. Both are compositor snapshots and one shot each.

## Output device recovery

Earbuds switched off: the stream ends and playback moves to the speakers (paused first when the stream broke, resumed after). The device the
stream was on is remembered (`ComeBack` in `audiodev.rs`) when it is no longer connected, and while no device is chosen in Settings the
output goes back to it as soon as it is connected again, even when Windows does not make it the default again. It lets go once the system
default changes after the way back (the listener picked another default) or when a device is chosen in Settings. When a device is listed
but cannot be opened yet (earbuds still connecting), the next try waits three seconds instead of rebuilding the stream twice a second.

## Window sizes

Checked with `capture.mjs --layout` (see `docs/development.md`) at 720p, 1080p, 1440p and 4K, full, snapped and as a
strip, and on ultrawides. Now Playing keeps its cover and queue together in the middle from a 2400 px window (at most
2600 px across), and from 2200 x 1300 its cover grows to 54rem / 58 % of the height. A window 720 to 1023 px wide and at
most 760 px tall (a quarter snap) puts the queue beside the cover instead of below it. A window at most 700 px tall
tightens the sidebar's rows so Playlists keeps room above Offline songs, Settings and About.
