import { feel } from './haptics';
import { perfCounters } from './perf';
import { messageOf, type Backend } from './backend';
import type { LibrarySnapshotDto } from './bindings/LibrarySnapshotDto';
import type { PlaylistSummaryDto } from './bindings/PlaylistSummaryDto';
import type { TrackDto } from './bindings/TrackDto';
import { snackbar } from './snackbar.svelte';
import { songs } from './format';

const EMPTY: LibrarySnapshotDto = { revision: 0, likedKeys: [], playlists: [], historyCount: 0, savedReleases: [], error: null };

/** What the UI needs to know about the library at a glance. Detail views fetch their own data. */
export class LibraryStore {
  snapshot = $state<LibrarySnapshotDto>(EMPTY);
  ready = $state(false);
  #backend: Backend | null = null;
  #unlisten: (() => void) | null = null;
  /** The window may have been asleep (hidden in the tray) while pushes went by: ask again when it wakes. */
  #wake = () => {
    if (!document.hidden) void this.resync();
  };

  likedSet = $derived(new Set(this.snapshot.likedKeys));
  playlists = $derived<PlaylistSummaryDto[]>(this.snapshot.playlists);
  revision = $derived(this.snapshot.revision);
  /** Albums and playlists of YouTube Music saved to the library, the most recently saved first. */
  savedReleases = $derived(this.snapshot.savedReleases ?? []);
  #savedIds = $derived(new Set(this.savedReleases.map((r) => r.id)));
  isSaved(id: string): boolean {
    return this.#savedIds.has(id);
  }

  async init(backend: Backend) {
    this.#unlisten?.();
    this.#backend = backend;
    this.#unlisten = await backend.onLibrary((s) => this.#apply(s));
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.#wake);
      document.addEventListener('visibilitychange', this.#wake);
    }
    this.snapshot = EMPTY;
    this.#apply(await backend.getLibrary());
    this.ready = true;
  }

  /**
   * Keeps the newest snapshot. A push and an answer to `getLibrary` can arrive in either order (the window waking up
   * asks again while a change is being pushed), and an older one arriving last must not replace a newer one.
   */
  #apply(s: LibrarySnapshotDto) {
    perfCounters.other++;
    if (s.revision >= this.snapshot.revision) this.snapshot = s;
  }

  /** Takes the library summary again (what is shown stays if it cannot be read). */
  async resync() {
    try {
      const s = await this.#backend?.getLibrary();
      if (s) this.#apply(s);
    } catch {
      /* keep what is shown; the next push replaces it */
    }
  }

  /** For detail views that load their own data (liked songs, a playlist, history). */
  get backend(): Backend | null {
    return this.#backend;
  }

  isLiked(key: string): boolean {
    return this.likedSet.has(key);
  }

  /** Likes or unlikes a song; failures are shown, never swallowed. */
  async toggleLike(track: TrackDto) {
    const liked = !this.isLiked(track.key);
    if (liked) feel('confirm');
    try {
      await this.#backend?.setLiked(track, liked);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  /** Adds songs to a playlist and says what happened (and what may be there twice, in two versions). */
  async addToPlaylist(playlist: { id: number; name: string }, tracks: TrackDto[]) {
    try {
      const r = await this.#backend!.playlistAdd(playlist.id, tracks);
      const done =
        r.added === 0
          ? `Already in ${playlist.name}`
          : r.skipped > 0
            ? `Added ${r.added} to ${playlist.name} (${r.skipped} already there)`
            : r.added > 1
              ? `Added ${songs(r.added)} to ${playlist.name}`
              : `Added to ${playlist.name}`;
      // Another version of a song already there (its video, an upload) is added, but said, so it is not heard twice unawares.
      const [first, ...more] = r.versions;
      const versions = first === undefined ? '' : more.length === 0 ? `. "${first}" may already be there in another version` : `. ${r.versions.length} songs may already be there in another version`;
      snackbar.push(done + versions);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }
}

export const library = new LibraryStore();
