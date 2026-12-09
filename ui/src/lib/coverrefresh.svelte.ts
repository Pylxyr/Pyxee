import { messageOf } from './backend';
import type { ImportProgressDto } from './bindings/ImportProgressDto';
import { coverRefreshMessage } from './covers';
import { library } from './library.svelte';
import { snackbar } from './snackbar.svelte';

/**
 * Refresh covers (Library: Liked songs, History, and Albums' "Look them up"): one run at a time for the whole window, so
 * leaving Library and coming back shows the same run and its progress instead of letting a second one start.
 */
class CoverRefresh {
  running = $state(false);
  /** Songs checked of all; null until the first count arrives. */
  progress = $state<ImportProgressDto | null>(null);

  async run() {
    const b = library.backend;
    if (this.running || !b) return;
    this.running = true;
    this.progress = null;
    const off = await b.onCoverProgress((p) => {
      if (this.running) this.progress = p;
    });
    try {
      snackbar.push(coverRefreshMessage(await b.libraryRefreshCovers()));
    } catch (e) {
      snackbar.push(messageOf(e));
    } finally {
      off();
      this.running = false;
      this.progress = null;
    }
  }
}

export const coverRefresh = new CoverRefresh();
