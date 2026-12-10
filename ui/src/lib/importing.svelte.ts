import type { ProgressDto } from './bindings/ProgressDto';
import { library } from './library.svelte';

/**
 * The import that runs (a playlist file or song list, a link, a Spotify playlist): one at a time for the whole window,
 * as the backend's progress events are. Library, its import sheets and its bar all read this one, so they agree, and
 * leaving the page does not lose it.
 */
class Importing {
  running = $state(false);
  /** Songs found of all; null until the first count arrives (reading the list, or a list that needs no matching). */
  progress = $state<ProgressDto | null>(null);

  /** Runs one import with its progress followed; refused (null) while another one runs. */
  async run<T>(job: () => Promise<T>): Promise<T | null> {
    const b = library.backend;
    if (this.running || !b) return null;
    this.running = true;
    this.progress = null;
    let off = () => {};
    try {
      off = await b.onImportProgress((p) => {
        if (this.running) this.progress = p;
      });
      return await job();
    } finally {
      off();
      this.running = false;
      this.progress = null;
    }
  }
}

export const importing = new Importing();
