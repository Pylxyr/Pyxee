import { SvelteMap } from 'svelte/reactivity';
import type { Backend } from './backend';
import { isLocalKey } from './keys';

/** What the panel says about an artist: their page's id (to open it) and its About text, either of which may be missing. */
export interface ArtistAbout {
  name: string;
  id: string | null;
  about: string | null;
}

/** Wait this long after the song changes before asking, so skipping through songs asks for none of them. */
export const SETTLE_MS = 700;

/** The artist an About is asked for: none for a song from this device. */
export function aboutName(track: { key: string; artist: string } | null): string {
  return track && !isLocalKey(track.key) ? track.artist.trim() : '';
}

/**
 * The About text of artists, for the About tabs (the side panel's and Now Playing's). Each artist is asked for at most
 * once while the app runs (a failure too: it is not retried); a song from this device asks for nothing. Any number of
 * tabs may ask at once: each says what it shows with `want`, and stops asking when it goes away.
 */
class AboutStore {
  #known = new SvelteMap<string, ArtistAbout>();
  #asked = new Set<string>();

  /** What is known about the artist `name`; null while it is being looked up (or was never asked for). */
  of(name: string): ArtistAbout | null {
    return this.#known.get(name) ?? null;
  }

  /**
   * Asks for the artist of `track` once it has stayed a moment. Returns what stops the wait (the tab closed or the song
   * changed before it was asked).
   */
  want(backend: Backend | null, track: { key: string; artist: string } | null): () => void {
    const name = aboutName(track);
    if (!backend || !name || this.#asked.has(name)) return () => {};
    const timer = setTimeout(() => {
      if (this.#asked.has(name)) return;
      this.#asked.add(name);
      void (async (): Promise<ArtistAbout> => {
        try {
          const id = await backend.artistFind(name);
          if (id === null) return { name, id: null, about: null };
          const page = await backend.artistGet(id);
          return { name, id, about: page.about?.trim() || null };
        } catch {
          return { name, id: null, about: null };
        }
      })().then((a) => this.#known.set(name, a));
    }, SETTLE_MS);
    return () => clearTimeout(timer);
  }

  /** Forgets everything (tests). */
  reset() {
    this.#known.clear();
    this.#asked.clear();
  }
}

export const about = new AboutStore();
