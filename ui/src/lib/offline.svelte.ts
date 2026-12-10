import { messageOf, type Backend } from './backend';
import type { OfflineDto } from './bindings/OfflineDto';
import type { OfflineListDto } from './bindings/OfflineListDto';
import { library } from './library.svelte';
import { snackbar } from './snackbar.svelte';
import { songs } from './format';

/** The id of Liked songs among the lists kept offline. */
export const LIKED_LIST = 'liked';
/** The id of a playlist among the lists kept offline. */
export const playlistList = (id: number) => `playlist:${id}`;

/** The size offline songs are turned on with when a list is kept while they are off: room for about 250 songs. */
export const KEEP_TURNS_ON_MB = 1024;

/**
 * The lists kept offline (Liked songs, playlists) and how far downloading their songs has got: one copy for the window,
 * following what the app reports as it downloads.
 */
class OfflineLists {
  status = $state<OfflineDto | null>(null);
  #backend: Backend | null = null;
  #off: (() => void) | null = null;

  /** Follows the backend the library uses; safe to call from every view that shows a list's offline state. */
  async follow() {
    const b = library.backend;
    if (!b || b === this.#backend) return;
    this.#off?.();
    this.#backend = b;
    this.status = null;
    const off = await b.onOffline((s) => {
      if (this.#backend === b) this.status = s;
    });
    if (this.#backend !== b) return off();
    this.#off = off;
    try {
      const s = await b.offlineGet();
      if (this.#backend === b) this.status = s;
    } catch {
      // Shown as not kept; the next report fills it in.
    }
  }

  list(id: string): OfflineListDto | null {
    return this.status?.lists.find((l) => l.list === id) ?? null;
  }

  kept(id: string): boolean {
    return this.list(id) !== null;
  }

  /** Starts or stops keeping `id` (`name` is what it is called in the messages). */
  async toggle(id: string, name: string) {
    const b = this.#backend ?? library.backend;
    if (!b) return;
    const keep = !this.kept(id);
    try {
      let turnedOn = false;
      if (keep && (await b.audioCacheGet()).limitMb === 0) {
        await b.audioCacheSetLimit(KEEP_TURNS_ON_MB);
        turnedOn = true;
      }
      this.status = await b.offlineKeep(id, keep);
      if (!keep) {
        snackbar.push(`${name} is no longer kept offline. Its songs stay until they make room for others.`, {
          action: { label: 'Undo', run: () => void this.toggle(id, name) },
        });
      } else if (turnedOn) {
        snackbar.push(`Keeping ${name} offline. Offline songs are turned on, up to 1 GB: change it in Library > Offline.`);
      } else {
        snackbar.push(`Keeping ${name} offline. Its songs download in the background.`);
      }
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  /** Forgets the backend (tests start each with a fresh one). */
  reset() {
    this.#off?.();
    this.#off = null;
    this.#backend = null;
    this.status = null;
  }
}

export const offlineLists = new OfflineLists();

/** What a kept list says about itself: how much of it is here, and why the rest is not yet. */
export function offlineLine(status: OfflineDto | null, id: string): string | null {
  const l = status?.lists.find((x) => x.list === id);
  if (!status || !l) return null;
  if (status.state === 'cacheOff') return 'Kept offline, but offline songs are off: turn them on in Library > Offline.';
  if (l.songs === 0) return 'Kept offline. Nothing here needs downloading.';
  if (l.kept >= l.songs) return l.songs === 1 ? 'Kept offline: its song is on this device.' : `Kept offline: all ${l.songs} songs are on this device.`;
  const have = `${l.kept} of ${songs(l.songs)} kept offline.`;
  switch (status.state) {
    case 'downloading':
      return have;
    case 'metered':
      return `${have} The rest wait for Wi-Fi, or allow downloading on mobile data in Settings > Phone.`;
    case 'full':
      return `${have} There is no room for the rest: raise the limit in Library > Offline.`;
    default:
      return status.failed > 0 ? `${have} Some songs could not be downloaded; they are tried again later.` : have;
  }
}

/** Whether a kept list is downloading now (its progress bar shows). */
export function offlineDownloading(status: OfflineDto | null, id: string): boolean {
  const l = status?.lists.find((x) => x.list === id);
  return !!l && status!.state === 'downloading' && l.kept < l.songs;
}
