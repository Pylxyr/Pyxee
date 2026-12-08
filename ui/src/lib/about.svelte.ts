import type { Backend } from './backend';
import { isLocalKey } from './keys';

/** What the panel says about an artist: their page's id (to open it) and its About text, either of which may be missing. */
export interface ArtistAbout {
  name: string;
  id: string | null;
  about: string | null;
}

/** Wait this long after the song changes before asking, so skipping through songs asks for none of them. */
const SETTLE_MS = 700;

/**
 * The About text of the artist of the song that plays, for the Now playing panel. Each artist is asked for at most once
 * while the app runs (a failure too: it is not retried); a song from this PC asks for nothing.
 */
class AboutStore {
  current = $state.raw<ArtistAbout | null>(null);
  #cache = new Map<string, Promise<ArtistAbout>>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #want = '';

  /** Follow this song's artist (null: nothing plays, or the panel is hidden). */
  follow(backend: Backend | null, track: { key: string; artist: string } | null) {
    clearTimeout(this.#timer);
    const name = track && !isLocalKey(track.key) ? track.artist.trim() : '';
    this.#want = name;
    if (!backend || !name) {
      this.current = null;
      return;
    }
    if (this.current?.name !== name) this.current = null;
    const known = this.#cache.get(name);
    if (known) return void known.then((a) => this.#want === name && (this.current = a));
    this.#timer = setTimeout(() => {
      const p = (async (): Promise<ArtistAbout> => {
        try {
          const id = await backend.artistFind(name);
          if (id === null) return { name, id: null, about: null };
          const page = await backend.artistGet(id);
          return { name, id, about: page.about?.trim() || null };
        } catch {
          return { name, id: null, about: null };
        }
      })();
      this.#cache.set(name, p);
      void p.then((a) => this.#want === name && (this.current = a));
    }, SETTLE_MS);
  }
}

export const about = new AboutStore();
