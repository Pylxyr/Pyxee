import type { EntryDto } from './bindings/EntryDto';
import type { TrackDto } from './bindings/TrackDto';
import { messageOf, toSearchError } from './backend';
import { creditedArtists } from './featured';
import { titleOf } from './format';
import { library } from './library.svelte';
import { nav, type MenuExtra, type MenuPoint } from './nav.svelte';
import { feel } from './haptics';
import { popupMenus } from './menu';
import { player } from './player.svelte';
import { search } from './search.svelte';
import { snackbar } from './snackbar.svelte';

/**
 * A message from the app. One that carries a web address (the Last.fm sign-in page, when the browser could not be opened)
 * stays long enough to act on, and offers to copy the address.
 */
export function showNotice(message: string) {
  const url = /https:\/\/\S+/.exec(message)?.[0];
  if (!url) return void snackbar.push(message, { timeoutMs: 10_000 });
  const copy = () => {
    void (async () => navigator.clipboard.writeText(url))().then(
      () => snackbar.push('Link copied'),
      () => {
        showNotice(message);
        snackbar.push('Could not copy the link. Select it and copy it by hand.');
      },
    );
  };
  snackbar.push(message, { timeoutMs: 120_000, action: { label: 'Copy link', run: copy } });
}

/** One of the person's playlists, as the library lists it. */
interface SavedPlaylist {
  id: number;
  name: string;
  thumbnail: string | null;
  trackCount: number;
}

/**
 * Opens a playlist's menu (Play, Shuffle, Rename, Delete): a pop-up at the right-click or under the "More" button where
 * there is room and a mouse, the sheet elsewhere.
 */
export function openPlaylistMenu(p: SavedPlaylist, { event, button }: { event?: MouseEvent; button?: HTMLElement | null } = {}) {
  event?.preventDefault();
  if (event?.type === 'contextmenu') feel('press');
  let at: MenuPoint | null = null;
  if (popupMenus() && event) at = { x: event.clientX, y: event.clientY, align: 'start' };
  else if (popupMenus() && button) {
    const r = button.getBoundingClientRect();
    at = { x: r.right, y: r.bottom + 4, align: 'end' };
  }
  const opener = button ?? (event?.currentTarget instanceof HTMLElement ? (event.currentTarget.querySelector<HTMLElement>('button') ?? event.currentTarget) : null);
  nav.playlistMenu = { id: p.id, name: p.name, thumbnail: p.thumbnail, trackCount: p.trackCount, at, opener };
}

/** Plays a saved playlist from its first song (shuffled when asked). */
export async function playPlaylist(id: number, shuffle: boolean) {
  try {
    const tracks = (await library.backend!.playlistGet(id)).entries.map((e) => e.track);
    if (tracks.length === 0) return void snackbar.push('This playlist has no songs yet.');
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    await player.playTracks(tracks);
  } catch (e) {
    snackbar.push(messageOf(e));
  }
}

/** Asks for a playlist's new name in the in-page prompt. */
export function renamePlaylist(id: number, name: string) {
  nav.namePrompt = {
    title: 'Rename playlist',
    initial: name,
    confirm: 'Save',
    run: (to) => library.backend!.playlistRename(id, to).catch((e) => Promise.reject(messageOf(e))),
  };
}

/**
 * Deletes a playlist and offers Undo, which brings it back whole (its songs in their order). A page showing it goes back
 * to Library's playlists.
 */
export async function deletePlaylist(id: number, name: string) {
  try {
    const snap = await library.backend!.playlistDelete(id);
    if (nav.route === 'playlist' && nav.playlistId === id) {
      nav.libraryTab = 'playlists';
      nav.go('library');
    }
    snackbar.push(`Deleted "${name}"`, { action: { label: 'Undo', run: () => void library.backend!.playlistRestore(snap) } });
  } catch (e) {
    snackbar.push(messageOf(e));
  }
}

/** Removes a queue entry and offers Undo (in-page, never a native confirm). */
export function removeFromQueue(e: EntryDto) {
  player.remove(e.id);
  snackbar.push(`Removed "${titleOf(e.track)}"`, { action: { label: 'Undo', run: () => player.undo() } });
}

export function clearQueue() {
  if (player.state.queue.length === 0) return;
  player.dispatch({ type: 'clear' });
  snackbar.push('Queue cleared', { action: { label: 'Undo', run: () => player.undo() } });
}

/**
 * The lines the song menu of a queue entry adds (they stand in for Play now / Play next / Add to queue, which would put a
 * second copy of the song in the queue): play it, bring it up next, send it to the end, take it out.
 */
export function queueMenu(e: EntryDto): MenuExtra[] {
  const { queue, current } = player.state;
  const at = queue.findIndex((x) => x.id === e.id);
  const now = queue.findIndex((x) => x.id === current);
  const isCurrent = e.id === current;
  // The place right after the song that plays now (a song before it leaves a gap when it moves, so it lands one earlier).
  const next = now < 0 ? 0 : at < now ? now : now + 1;
  const out: MenuExtra[] = [{ label: isCurrent ? 'Play from the start' : 'Play now', icon: 'play', run: () => void player.playEntry(e.id) }];
  if (!isCurrent && at !== next) out.push({ label: 'Play next', icon: 'top', run: () => player.dispatch({ type: 'move', id: e.id, to: next }) });
  if (at !== queue.length - 1) out.push({ label: 'Move to the end', icon: 'down', run: () => player.dispatch({ type: 'move', id: e.id, to: queue.length - 1 }) });
  out.push({ label: 'Remove from queue', icon: 'trash', danger: true, run: () => removeFromQueue(e) });
  return out;
}

/**
 * Takes a song out of Recently played (every play of it leaves the history, so the Quick picks forget it too) and offers
 * Undo, which puts the plays back with their original times.
 */
export async function removeFromRecent(t: TrackDto) {
  const b = library.backend;
  if (!b) return;
  try {
    const items = await b.historyRemove(t.key);
    if (items.length === 0) return;
    snackbar.push(`Removed "${titleOf(t)}" from Recently played`, {
      action: { label: 'Undo', run: () => void b.historyRestore(items).catch((e) => snackbar.push(messageOf(e))) },
    });
  } catch (e) {
    snackbar.push(messageOf(e));
  }
}

/**
 * Opens the artist's page. A credit that reads as several artists ("Robin, HOYO-MiX & Chevy") shows the artists a
 * search finds for it instead (`findArtists`), each of which opens its own page; when one of them has the whole credit
 * as its name (a duo such as "Simon & Garfunkel"), that artist's page opens at once. A single name is looked up by the
 * page, which falls back to the same artist results when YouTube Music has no artist of that name. From Now Playing
 * (which covers the page) it closes Now Playing onto the page, so the choice is never made behind it.
 */
/**
 * Opens the album a song is on, on YouTube Music: from the album's own page when the song names it, else from an albums
 * search for its title and artist (`albumPlaylist`). Says so when it cannot be found.
 */
export async function goToAlbum(track: TrackDto) {
  const album = track.album;
  if (!album?.title.trim()) return;
  try {
    const id = await library.backend!.albumPlaylist(album.title, track.artist, album.id ?? null);
    if (!id) return void snackbar.push(`YouTube Music has no album called “${album.title}” by ${track.artist}.`);
    nav.openRelease({ id, title: album.title, artist: track.artist, subtitle: '', thumbnail: track.thumbnail ?? null });
  } catch (e) {
    snackbar.push(toSearchError(e).message || messageOf(e));
  }
}

export async function goToArtist(credit: string) {
  const whole = credit.trim();
  if (creditedArtists(whole).length <= 1) return nav.openArtist(whole);
  await findArtists(whole);
  // Still on those results (nothing else was asked for meanwhile): an artist named exactly so is the one meant.
  if (nav.route !== 'search' || search.query !== whole || search.filter !== 'artists') return;
  const same = search.items.find((i) => i.type === 'artist' && i.name.trim().toLowerCase() === whole.toLowerCase());
  if (same?.type === 'artist') openArtistResult(same);
}

/** Shows the artists a search finds for a name or a credit, in the search page: each one opens its page. */
export function findArtists(name: string): Promise<void> {
  nav.goOut('search');
  return search.run(name, 'artists');
}

/** The artist id a search result carries (`yt-channel:<id>`), so its page opens with no lookup by name. */
export function artistIdOf(key: string): string | null {
  return key.startsWith('yt-channel:') ? key.slice('yt-channel:'.length) || null : null;
}

/** Opens the page of an artist from the search results. */
export function openArtistResult(item: { key: string; name: string }) {
  nav.openArtist(item.name, artistIdOf(item.key));
}

/** The line a Recently played card adds to the song menu. */
export function recentMenu(t: TrackDto): MenuExtra[] {
  return [{ label: 'Remove from Recently played', icon: 'trash', danger: true, run: () => void removeFromRecent(t) }];
}

/** Asks for a name and makes an empty playlist with it, then opens it (Library's button, the sidebar's "New playlist"). */
export function newPlaylist() {
  nav.namePrompt = {
    title: 'New playlist',
    initial: '',
    confirm: 'Create',
    run: async (name) => {
      const id = await library.backend!.playlistCreate(name, []).catch((e) => Promise.reject(messageOf(e)));
      nav.openPlaylist(id);
    },
  };
}

/** What a release page knows of its album or playlist (`nav.release`). */
type ReleaseRef = { id: string; title: string; subtitle: string; thumbnail: string | null; artist: string };

/** Whether a saved release is an album (YouTube Music's album playlists are `OLAK5uy_...`) or a playlist. */
export const isAlbumRelease = (id: string): boolean => id.startsWith('OLAK5uy_');

/** Saves an album or playlist of YouTube Music to the library, or takes it out again (with Undo). */
export async function toggleSavedRelease(r: ReleaseRef) {
  const b = library.backend;
  if (!b) return;
  try {
    if (library.isSaved(r.id)) await forgetRelease(r.id, r.title);
    else {
      await b.releaseSave({ id: r.id, title: r.title, artist: r.artist, subtitle: r.subtitle, thumbnail: r.thumbnail });
      feel('confirm');
      snackbar.push(`Saved “${r.title}” to your library`);
    }
  } catch (e) {
    snackbar.push(messageOf(e));
  }
}

/** Takes a saved release out of the library; Undo puts it back as it was, in its place. */
export async function forgetRelease(id: string, title: string) {
  const b = library.backend!;
  try {
    const gone = await b.releaseForget(id);
    if (gone) snackbar.push(`Removed “${title}” from your library`, { action: { label: 'Undo', run: () => void b.releaseRestore(gone).catch((e) => snackbar.push(messageOf(e))) } });
  } catch (e) {
    snackbar.push(messageOf(e));
  }
}
