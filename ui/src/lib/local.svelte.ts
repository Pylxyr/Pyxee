import type { LibraryBackend } from './backend';
import type { LocalLibraryDto } from './bindings/LocalLibraryDto';

const EMPTY: LocalLibraryDto = { revision: 0, folders: [], trackCount: 0, scanning: false, unreachable: [], picked: [], musicAccess: null };

/**
 * The songs on this device at a glance: the chosen folders (on Android, the permission to the phone's music and the files
 * added from the picker) and where the scan stands. The songs are asked for by the page.
 */
export class LocalStore {
  info = $state<LocalLibraryDto>(EMPTY);
  ready = $state(false);
  #unlisten: (() => void) | null = null;

  async init(backend: LibraryBackend) {
    this.#unlisten?.();
    this.info = EMPTY;
    this.#unlisten = await backend.onLocal((s) => this.#apply(s));
    this.#apply(await backend.localGet());
    this.ready = true;
  }

  /** Keeps the newest: a push and an answer can arrive in either order, and an older one must not replace a newer one. */
  #apply(s: LocalLibraryDto) {
    if (s.revision >= this.info.revision) this.info = s;
  }
}

export const local = new LocalStore();
