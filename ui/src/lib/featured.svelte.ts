import type { Backend } from './backend';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { TrackDto } from './bindings/TrackDto';
import { orderGenres, GENRES_SHOWN } from './genres';
import { dayKey, genreOf, listening, pageArtists, pagePlaylists, pickFeatured, scoreGenres, type Featured, type GenrePage } from './featured';
import { persist } from './persist';

/** Where today's genre pages are kept, on this PC only (see featured.ts). */
const KEY = 'pyxee.featured';
/** How many featured playlists Home shows: the banner's and the "Made for you" row's. */
export const FEATURED_COUNT = 10;

interface Saved {
  day: string;
  pages: GenrePage[];
}

function read(storage: Storage | null): Saved | null {
  try {
    const v = JSON.parse(storage?.getItem(KEY) ?? 'null') as Saved | null;
    return v && typeof v.day === 'string' && Array.isArray(v.pages) ? v : null;
  } catch {
    return null;
  }
}

/**
 * Today's featured playlists for Home. Once a day (when Home is shown) YouTube Music's genre list and the pages of the
 * first genres are read, as Explore reads them; what you listen to is matched against them here, from the history on
 * this PC, and is never sent anywhere.
 */
export class FeaturedStore {
  pages = $state.raw<GenrePage[]>([]);
  history = $state.raw<HistoryItemDto[]>([]);
  /** The songs you like, for Home's mixes (on this PC too). */
  liked = $state.raw<TrackDto[]>([]);
  status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
  #day = '';
  #busy = false;
  #storage: Storage | null = typeof localStorage === 'undefined' ? null : localStorage;

  constructor() {
    const saved = read(this.#storage);
    if (saved) {
      this.pages = saved.pages;
      this.#day = saved.day;
      this.status = 'ready';
    }
  }

  /** Reads the history and the liked songs again: both are on this PC, so this works offline too. */
  readListening(backend: Backend) {
    void backend
      .historyGet(300)
      .then((h) => (this.history = h))
      .catch(() => {});
    void backend
      .likedGet()
      .then((l) => (this.liked = l))
      .catch(() => {});
  }

  /** Reads the genre pages if today's are not here yet, and the history again (it is on this PC). */
  async refresh(backend: Backend, now = new Date()) {
    this.readListening(backend);
    const day = dayKey(now);
    if (this.#busy || (this.#day === day && this.pages.length > 0)) return;
    this.#busy = true;
    if (this.pages.length === 0) this.status = 'loading';
    try {
      const genres = orderGenres(await backend.genresGet()).slice(0, GENRES_SHOWN);
      const pages: GenrePage[] = [];
      // One genre after another, not all at once: these are a dozen ordinary page reads, spread out.
      for (const g of genres) {
        try {
          const shelves = await backend.genreGet(g.params);
          pages.push({ title: g.title, params: g.params, artists: pageArtists(shelves), playlists: pagePlaylists(shelves).slice(0, 24) });
        } catch {
          // A genre that cannot be read today is left out.
        }
      }
      if (pages.length > 0) {
        this.pages = pages;
        this.#day = day;
        this.#storage?.setItem(KEY, JSON.stringify({ day, pages } satisfies Saved));
        persist.touch();
      }
      this.status = this.pages.length > 0 ? 'ready' : 'error';
    } catch {
      this.status = this.pages.length > 0 ? 'ready' : 'error';
    } finally {
      this.#busy = false;
    }
  }

  /** Today's picks, with the genre of the song playing now (by its artist) first. */
  picks(artist: string | null, now = new Date()): Featured[] {
    const heard = listening(this.history, now.getTime());
    const scores = scoreGenres(this.pages, heard);
    return pickFeatured(this.pages, scores, genreOf(this.pages, artist, heard), dayKey(now), FEATURED_COUNT);
  }
}

export const featured = new FeaturedStore();
