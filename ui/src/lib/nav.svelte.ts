import { tick } from 'svelte';
import type { SmartListIdDto } from './bindings/SmartListIdDto';
import type { TrackDto } from './bindings/TrackDto';
import { withViewTransition } from './motion';
import { takeCoverOrigin } from './coverorigin';

export type Route = 'home' | 'explore' | 'library' | 'playlist' | 'smart' | 'year' | 'artist' | 'release' | 'album' | 'queue' | 'search';
export type LibraryTab = 'liked' | 'playlists' | 'albums' | 'artists' | 'history' | 'device' | 'downloads';

/** An in-page prompt for a name (new playlist, rename, save queue). Never a native dialog. */
export interface NamePrompt {
  title: string;
  initial: string;
  confirm: string;
  /** Rejects with a sentence to show under the field; resolving closes the prompt. */
  run: (name: string) => Promise<void>;
}
export type NowPlayingTab = 'upnext' | 'lyrics' | 'related';
/** The categories of the Settings panel, in the order the side list shows them. */
export type SettingsTab = 'appearance' | 'layout' | 'playback' | 'system' | 'connections' | 'library' | 'updates' | 'diagnostics';

/** An extra line a list puts at the end of the song menu ("Remove from queue" in the queue). */
export interface MenuExtra {
  label: string;
  icon?: string;
  danger?: boolean;
  run: () => void;
}
/** Where a song menu is drawn: at the pointer (`start`) or under the button that opened it, lined up with its right edge (`end`). */
export interface MenuPoint {
  x: number;
  y: number;
  align: 'start' | 'end';
}

/** Pages in the order they sit in: a page after the current one slides in from the right, before it from the left. */
const ORDER: Route[] = ['home', 'explore', 'library', 'playlist', 'smart', 'year', 'artist', 'release', 'album', 'queue', 'search'];

/** The pages the bottom bar (or the sidebar) goes to: moving between them is a change of place, not a step deeper. */
export const PLACES: readonly Route[] = ['home', 'explore', 'library', 'queue'];

/**
 * How a page change moves (the phone's transitions in app.css, `data-page-move`): between two places it fades through;
 * opening something (a playlist, an artist, results) pushes the new page over the old; Back and Forward through the
 * history pop and push again.
 */
export function pageMove(from: Route, to: Route, how: 'open' | 'back' | 'forward'): 'place' | 'push' | 'pop' {
  if (PLACES.includes(from) && PLACES.includes(to)) return 'place';
  return how === 'back' ? 'pop' : 'push';
}

/** Where the person was: the page and what it was showing, so Back and Forward can return to it. */
interface Visit {
  route: Route;
  libraryTab: LibraryTab;
  playlistId: number | null;
  smartList: SmartListIdDto | null;
  year: number | null;
  artist: { name: string; id: string | null } | null;
  release: { id: string; title: string; subtitle: string; thumbnail: string | null; artist: string } | null;
  albumKey: string | null;
}
/** How many pages Back remembers. */
const HISTORY_MAX = 50;

class NavStore {
  route = $state<Route>('home');
  query = $state('');
  nowPlayingOpen = $state(false);
  /** Now Playing has finished opening and hides the page under it: that page is then not drawn at all and cannot be
   *  reached (see `.shell[data-covered]`). Off again before Now Playing starts to close, so the page is drawn when it shows. */
  npCovering = $state(false);
  tab = $state<NowPlayingTab>('upnext');
  /** Track whose row menu is open (in-page sheet, never a native menu). */
  menuTrack = $state<TrackDto | null>(null);
  /** The row that a right-click opened the menu from: the sheet gives focus back to it when it closes. */
  menuOpener = $state.raw<HTMLElement | null>(null);
  /** Set with `menuTrack` when the menu is a pop-up at that point (a wide window with a mouse); null: the menu is a sheet. */
  menuAt = $state.raw<MenuPoint | null>(null);
  /** Lines the list that opened the menu adds to it. */
  menuExtras = $state.raw<MenuExtra[]>([]);
  /** The menu is of a queue entry: its extras replace Play now / Play next / Add to queue. */
  menuQueue = $state(false);
  /** The category Settings opens on. */
  settingsTab = $state<SettingsTab>('appearance');
  /** The queue lane: hidden by the person (wide windows) and, in windows too narrow for a lane, opened as a drawer. */
  laneHidden = $state(false);
  queueDrawer = $state(false);
  themeSheetOpen = $state(false);
  /** The About sheet (the sidebar's About). */
  aboutOpen = $state(false);
  sleepSheetOpen = $state(false);
  /** The theme editor (opened from the Settings sheet). */
  themeEditorOpen = $state(false);
  /** The playlist whose menu is open (Library's tiles, the sidebar), and where: a pop-up at `at`, or a sheet when null. */
  playlistMenu = $state.raw<{ id: number; name: string; thumbnail: string | null; trackCount: number; at: MenuPoint | null; opener: HTMLElement | null } | null>(null);
  /** The songs the playlist picker adds (Add to playlist: one song from its menu, or a selection). */
  pickTracks = $state<TrackDto[] | null>(null);
  /** One song for the playlist picker (its menu's Add to playlist). */
  get pickTrack(): TrackDto | null {
    return this.pickTracks?.length === 1 ? this.pickTracks[0]! : null;
  }
  set pickTrack(t: TrackDto | null) {
    this.pickTracks = t ? [t] : null;
  }
  namePrompt = $state<NamePrompt | null>(null);
  libraryTab = $state<LibraryTab>('liked');
  playlistId = $state<number | null>(null);
  /** The list made from listening that the `smart` page shows. */
  smartList = $state<SmartListIdDto | null>(null);
  /** The year "Your year in music" shows. */
  year = $state<number | null>(null);
  /** The release (album, single, EP) page: what the artist page's tile knew about it; its songs are asked for by `id`. */
  release = $state.raw<{ id: string; title: string; subtitle: string; thumbnail: string | null; artist: string } | null>(null);
  /** The page of one of Library's albums (`AlbumSummaryDto.key`). */
  albumKey = $state<string | null>(null);
  /** The artist page: who it is for, by name (a song's artist is only text) and, once known, by YouTube Music's id. */
  artist = $state.raw<{ name: string; id: string | null } | null>(null);

  /** The pages before this one (Back) and those left with Back (Forward). */
  #back = $state.raw<Visit[]>([]);
  #forward = $state.raw<Visit[]>([]);
  get canBack() {
    return this.#back.length > 0;
  }
  get canForward() {
    return this.#forward.length > 0;
  }
  #visit(): Visit {
    return { route: this.route, libraryTab: this.libraryTab, playlistId: this.playlistId, smartList: this.smartList, year: this.year, artist: this.artist, release: this.release, albumKey: this.albumKey };
  }
  #restore(v: Visit) {
    this.libraryTab = v.libraryTab;
    this.playlistId = v.playlistId;
    this.smartList = v.smartList;
    this.year = v.year;
    this.artist = v.artist;
    this.release = v.release;
    this.albumKey = v.albumKey;
  }
  #remember() {
    this.#back = [...this.#back, this.#visit()].slice(-HISTORY_MAX);
    this.#forward = [];
  }
  /** Which way a page change that is not an opening goes (Back or Forward), for its transition. */
  #going: 'back' | 'forward' = 'forward';
  /** Back to the page before (the toolbar's arrow, Alt+Left, the mouse's back button, Android's Back). `inUpdate` runs as
   *  the page before is drawn, after the transition's picture of this one (the Back gesture's preview is cleared there). */
  back(inUpdate?: () => void) {
    const to = this.#back.at(-1);
    if (!to) return;
    this.#going = 'back';
    this.#back = this.#back.slice(0, -1);
    this.#forward = [...this.#forward, this.#visit()];
    this.#show(
      to.route,
      () => {
        this.#restore(to);
        inUpdate?.();
      },
      undefined,
      false,
    );
    this.#going = 'forward';
  }
  /** And forward again to the page Back left. */
  forward() {
    const to = this.#forward.at(-1);
    if (!to) return;
    this.#forward = this.#forward.slice(0, -1);
    this.#back = [...this.#back, this.#visit()].slice(-HISTORY_MAX);
    this.#show(to.route, () => this.#restore(to), undefined, false);
  }

  /** True while a view transition carries the cover into (or out of) Now Playing; its own slide then stands down. */
  morphing = $state(false);
  /** A hand (or the spring it let go into) is moving Now Playing: the sheet drag of `sheet.ts`. Opening and closing by button wait for it. */
  sheetBusy = $state(false);

  /** Shows a page, sliding it past the old one along the axis the pages are ordered on. */
  #show(route: Route, before?: () => void, shared?: { before: () => void; during: () => void; after: () => void }, remember = true) {
    if (route === this.route && !(route === 'playlist' || route === 'smart' || route === 'artist' || route === 'release' || route === 'album')) {
      before?.();
      return;
    }
    if (remember) this.#remember();
    if (route === this.route) {
      before?.();
      return;
    }
    const dir = ORDER.indexOf(route) >= ORDER.indexOf(this.route) ? 1 : -1;
    const host = () => document.querySelector<HTMLElement>('.page-host');
    const move = pageMove(this.route, route, remember ? 'open' : this.#going);
    withViewTransition(
      () => {
        before?.();
        this.route = route;
      },
      {
        dir,
        before: () => {
          host()?.style.setProperty('view-transition-name', 'page');
          document.documentElement.dataset.pageMove = move;
          shared?.before();
        },
        during: () => shared?.during(),
        after: () => {
          host()?.style.removeProperty('view-transition-name');
          delete document.documentElement.dataset.pageMove;
          shared?.after();
        },
      },
    );
  }

  /**
   * The cover that was just pressed flies to the new page's sleeve (a shared-element view transition named `sleeve`).
   * Without a recent press on a cover, or when the sleeve is not drawn yet (a playlist still loading), the page just
   * slides as usual.
   */
  #sleeveFrom(): { before: () => void; during: () => void; after: () => void } | undefined {
    const from = takeCoverOrigin();
    if (!from) return undefined;
    const to = () => document.querySelector<HTMLElement>('[data-sleeve] .sleeve-cover');
    return {
      before: () => from.style.setProperty('view-transition-name', 'sleeve'),
      during: () => {
        from.style.removeProperty('view-transition-name');
        to()?.style.setProperty('view-transition-name', 'sleeve');
      },
      after: () => to()?.style.removeProperty('view-transition-name'),
    };
  }
  /** Goes to a page. `inUpdate` runs as it is drawn (Android's Back clears its preview there). */
  go(route: Route, inUpdate?: () => void) {
    if (route !== this.route) this.#show(route, inUpdate);
  }
  /** Goes to a page; from Now Playing (which covers the pages) it closes onto that page, so nothing opens behind it. */
  goOut(route: Route) {
    if (!this.nowPlayingOpen) return this.go(route);
    this.#remember();
    this.closeNowPlaying(route);
  }
  search(query: string) {
    this.query = query.trim();
    if (this.query) this.#show('search');
  }
  openPlaylist(id: number) {
    this.#show('playlist', () => (this.playlistId = id), this.#sleeveFrom());
  }
  /** Opens an artist's page. Without an `id` the page looks the artist up by `name` first. From Now Playing (which covers the page) it closes onto the page. */
  openArtist(name: string, id: string | null = null) {
    const show = () => (this.artist = { name, id });
    if (this.nowPlayingOpen) {
      this.#remember();
      show();
      this.closeNowPlaying('artist');
    } else {
      this.#show('artist', show);
    }
  }
  /** Opens a release's page. From Now Playing (which covers the page) it closes onto the page. */
  openRelease(release: { id: string; title: string; subtitle: string; thumbnail: string | null; artist: string }) {
    if (this.nowPlayingOpen) {
      this.#remember();
      this.release = release;
      this.closeNowPlaying('release');
    } else {
      this.#show('release', () => (this.release = release), this.#sleeveFrom());
    }
  }
  /** Opens one of the lists made from listening (Library -> Playlists). */
  openSmartList(id: SmartListIdDto) {
    this.#show('smart', () => (this.smartList = id), this.#sleeveFrom());
  }
  /** Opens "Your year in music" on a year. */
  openYear(year: number) {
    this.#show('year', () => (this.year = year));
  }
  /** Opens one of Library's albums. */
  openAlbum(key: string) {
    this.#show('album', () => (this.albumKey = key), this.#sleeveFrom());
  }
  /** Opens Settings, on a category. */
  openSettings(tab?: SettingsTab) {
    if (tab) this.settingsTab = tab;
    this.themeSheetOpen = true;
  }
  closeMenu() {
    this.menuTrack = null;
    this.menuAt = null;
    this.menuExtras = [];
    this.menuQueue = false;
  }
  openThemeEditor() {
    this.themeEditorOpen = true;
  }
  closeThemeEditor() {
    this.themeEditorOpen = false;
  }
  /** The cover on the deck or dock grows into the big one: a container transform, where the browser can. */
  openNowPlaying() {
    if (this.nowPlayingOpen || this.sheetBusy) return;
    const source = () => document.querySelector<HTMLElement>('[data-np-source]');
    withViewTransition(
      () => (this.nowPlayingOpen = true),
      {
        before: () => {
          this.morphing = true;
          source()?.style.setProperty('view-transition-name', 'np-cover');
        },
        during: () => source()?.style.removeProperty('view-transition-name'),
        after: () => (this.morphing = false),
      },
    );
  }
  /**
   * A drag takes hold of Now Playing: opening it from below the screen (the page it covers is not yet hidden), or
   * pulling it down. Its own slide and the cover's view transition stand down (`morphing`), the hand places it.
   */
  beginSheet(from: 'closed' | 'open') {
    this.sheetBusy = true;
    this.morphing = true;
    this.npCovering = false;
    if (from === 'closed') this.nowPlayingOpen = true;
  }
  /** The drag is over and the sheet has come to rest, open or closed. */
  async endSheet(open: boolean) {
    const source = () => document.querySelector<HTMLElement>('[data-np-source]');
    this.nowPlayingOpen = open;
    this.npCovering = open;
    this.sheetBusy = false;
    await tick(); // Now Playing leaves the page with no slide of its own (`morphing` is still on)
    this.morphing = false;
    if (!open) {
      const opener = source()?.closest<HTMLElement>('button') ?? source();
      if (opener?.isConnected && !opener.closest('[inert]')) opener.focus({ preventScroll: true });
    }
  }
  /** And back: the big cover shrinks into the deck's. Given a page, it closes onto that page. `inUpdate` runs as the
   *  closed state is drawn (after the transition's picture of the open one): the Back gesture's preview is cleared there. */
  closeNowPlaying(then?: Route, inUpdate?: () => void) {
    if (!this.nowPlayingOpen || this.sheetBusy) return;
    this.npCovering = false;
    const source = () => document.querySelector<HTMLElement>('[data-np-source]');
    withViewTransition(
      () => {
        this.nowPlayingOpen = false;
        if (then) this.route = then;
        inUpdate?.();
        // Focus goes back to the button that opened Now Playing (the cover on the deck or dock), not to the document.
        if (!then) {
          queueMicrotask(() => {
            const opener = source()?.closest<HTMLElement>('button') ?? source();
            if (opener?.isConnected && !opener.closest('[inert]')) opener.focus({ preventScroll: true });
          });
        }
      },
      {
        before: () => (this.morphing = true),
        during: () => source()?.style.setProperty('view-transition-name', 'np-cover'),
        after: () => {
          this.morphing = false;
          source()?.style.removeProperty('view-transition-name');
        },
      },
    );
  }
}

export const nav = new NavStore();
