import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { DEMO_TRACKS, MockBackend } from '$lib/mock';
import { library } from '$lib/library.svelte';
import { openTrackMenu } from '$lib/menu';
import { nav } from '$lib/nav.svelte';
import { player, EMPTY_STATE } from '$lib/player.svelte';
import { search } from '$lib/search.svelte';
import { snackbar } from '$lib/snackbar.svelte';
import { offlineLists } from '$lib/offline.svelte';
import type { ImportedPlaylistDto } from '$lib/bindings/ImportedPlaylistDto';

let mock: MockBackend;
vi.mock('$lib/backend', async (orig) => ({
  ...(await orig<typeof import('$lib/backend')>()),
  createBackend: async () => mock,
}));

import App from './App.svelte';

const [NEON, PAPER, ORBIT] = DEMO_TRACKS as [(typeof DEMO_TRACKS)[0], (typeof DEMO_TRACKS)[0], (typeof DEMO_TRACKS)[0]];

function setWide(wide: boolean) {
  window.matchMedia = ((q: string) => ({
    matches: wide && q.includes('min-width'), media: q,
    addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null,
  })) as typeof window.matchMedia;
}

beforeEach(() => {
  mock = new MockBackend();
  mock.searchLatencyMs = 0;
  player.state = EMPTY_STATE;
  player.ready = false;
  player.catalog = null;
  library.ready = false;
  library.snapshot = { revision: 0, likedKeys: [], playlists: [], historyCount: 0, savedReleases: [], error: null };
  Object.assign(nav, { route: 'home', query: '', nowPlayingOpen: false, menuTrack: null, menuAt: null, menuExtras: [], menuQueue: false, laneHidden: false, queueDrawer: false, settingsTab: 'appearance', pickTrack: null, namePrompt: null, libraryTab: 'liked', playlistId: null, themeSheetOpen: false, tab: 'upnext' });
  search.query = ''; search.status = 'idle'; search.items = []; search.error = null; search.suggestions = []; search.listLink = false; search.reloading = false;
  for (const s of [...snackbar.items]) snackbar.dismiss(s.id);
  offlineLists.reset();
  setWide(false);
});

async function openApp() {
  render(App);
  await waitFor(() => expect(player.ready && library.ready).toBe(true));
}
const row = (title: string) => screen.findByRole('button', { name: new RegExp(`^${title}`) });
async function go(name: RegExp | string) {
  await fireEvent.click(screen.getByRole('button', { name }));
}
async function nameAndConfirm(dialogName: string, text: string, confirm: string) {
  const dialog = await screen.findByRole('dialog', { name: dialogName });
  await fireEvent.input(within(dialog).getByRole('textbox', { name: 'Name' }), { target: { value: text } });
  await fireEvent.click(within(dialog).getByRole('button', { name: confirm }));
}
async function listen(track: typeof NEON, seconds: number) {
  await waitFor(() => expect(player.shown?.track.key).toBe(track.key));
  mock.tick(600);
  mock.tick(seconds * 1000);
}

describe('likes', () => {
  it('the heart in the player bar likes and unlikes the playing song, and it shows in Liked songs', async () => {
    setWide(true);
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    const bar = within(await screen.findByTestId('player-bar'));
    const heart = await bar.findByRole('button', { name: 'Like' });
    expect(heart.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(heart);
    await waitFor(() => expect(bar.getByRole('button', { name: 'Unlike' }).getAttribute('aria-pressed')).toBe('true'));
    // The sidebar's Liked songs shelf counts it at once.
    await waitFor(() => expect(within(screen.getByRole('navigation', { name: 'Main' })).getByRole('button', { name: /^Liked songs/ }).textContent).toContain('1 song'));
    expect(library.isLiked(NEON.key)).toBe(true);

    await go(/Library/);
    const liked = await screen.findByRole('list', { name: 'Liked songs' });
    expect(within(liked).getByText('Neon Harbor')).toBeTruthy();
    // The crate above the list counts the likes and how long they play for.
    expect(document.querySelector('.crate-count')?.textContent).toMatch(/^1 song( · \d+ (h|min).*)?$/);
    await fireEvent.click(within(liked).getByRole('button', { name: 'Unlike Neon Harbor' }));
    expect(await screen.findByText('No liked songs yet')).toBeTruthy();
  });

  it('Now Playing has a working heart too', async () => {
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Now Playing' }));
    const np = await screen.findByRole('region', { name: 'Now Playing' });
    await fireEvent.click(within(np).getByRole('button', { name: 'Like' }));
    await waitFor(() => expect(within(np).getByRole('button', { name: 'Unlike' })).toBeTruthy());
  });

  it('Now Playing shows the audio quality of the stream once the app has reported it', async () => {
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Now Playing' }));
    const np = await screen.findByRole('region', { name: 'Now Playing' });
    expect(within(np).queryByTestId('stream-quality')).toBeNull(); // not known yet: no chip, no guess
    mock.emitQuality(player.shown!.id, 'Opus \u00b7 139 kbps');
    await waitFor(() => expect(within(np).getByTestId('stream-quality').textContent).toBe('Opus \u00b7 139 kbps'));
  });

  it('the song menu likes and unlikes', async () => {
    await openApp();
    await player.playTracks([NEON, PAPER]);
    await go(/Queue/);
    const paper = () => [...document.querySelectorAll('li.row-edit')].find((l) => l.textContent?.includes('Paper Planes'))!;
    await fireEvent.contextMenu(await waitFor(() => paper()));
    await fireEvent.click(await within(await screen.findByRole('dialog', { name: 'Paper Planes' })).findByRole('button', { name: 'Like' }));
    await waitFor(() => expect(library.isLiked(PAPER.key)).toBe(true));
    await fireEvent.contextMenu(paper());
    await fireEvent.click(await within(await screen.findByRole('dialog', { name: 'Paper Planes' })).findByRole('button', { name: 'Unlike' }));
    await waitFor(() => expect(library.isLiked(PAPER.key)).toBe(false));
  });

  it('Play all queues every liked song', async () => {
    await mock.setLiked(NEON, true);
    await mock.setLiked(PAPER, true);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('button', { name: 'Play all' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Paper Planes', 'Neon Harbor']));
  });
});

describe('playlists', () => {
  it('Add to playlist -> New playlist asks for a name, creates it with the song, and confirms', async () => {
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Neon Harbor' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Add to playlist' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'New playlist…' }));
    const dialog = await screen.findByRole('dialog', { name: 'New playlist' });
    const create = within(dialog).getByRole('button', { name: 'Create' }) as HTMLButtonElement;
    expect(create.disabled).toBe(true);
    await nameAndConfirm('New playlist', '  Road trip ', 'Create');
    await waitFor(() => expect(library.playlists.map((p) => [p.name, p.trackCount])).toEqual([['Road trip', 1]]));
    expect(snackbar.items.at(-1)?.message).toBe('Added to Road trip');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'New playlist' })).toBeNull());
  });

  it('a failing create keeps the prompt open and says why', async () => {
    mock.playlistCreate = async () => { throw 'The library is unavailable.'; };
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    await fireEvent.click(screen.getByRole('button', { name: 'New playlist' }));
    await nameAndConfirm('New playlist', 'Mix', 'Create');
    expect((await screen.findByRole('alert')).textContent).toBe('The library is unavailable.');
    expect(screen.getByRole('dialog', { name: 'New playlist' })).toBeTruthy();
  });

  it('adds to an existing playlist and says when a song is already there', async () => {
    const id = await mock.playlistCreate('Mix', [PAPER]);
    await openApp();
    for (const expected of ['Added to Mix', 'Already in Mix']) {
      await fireEvent.click(await screen.findByRole('button', { name: 'More options for Neon Harbor' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'Add to playlist' }));
      await fireEvent.click(await screen.findByRole('button', { name: /^Mix/ }));
      await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe(expected));
    }
    expect((await mock.playlistGet(id)).entries).toHaveLength(2);
  });

  it('Sort puts a playlist in title order for good, and Undo puts it back', async () => {
    const id = await mock.playlistCreate('Mix', [PAPER, NEON]);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    await fireEvent.click(await screen.findByRole('button', { name: /^Mix/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Sort' }));
    // A narrow window gets the sheet.
    const sheet = await screen.findByRole('dialog', { name: 'Sort by' });
    await fireEvent.click(within(sheet).getByRole('button', { name: 'Title' }));
    const keys = async () => (await mock.playlistGet(id)).entries.map((e) => e.track.key);
    await waitFor(async () => expect(await keys()).toEqual([NEON.key, PAPER.key]));
    const note = snackbar.items.at(-1)!;
    expect(note.message).toBe('Sorted by title');
    note.action!.run();
    await waitFor(async () => expect(await keys()).toEqual([PAPER.key, NEON.key]));
  });

  it('adding a video of a song the playlist holds says it may be there twice', async () => {
    await mock.playlistCreate('Mix', [PAPER]);
    library.ready = false;
    await openApp();
    await library.addToPlaylist(library.playlists[0]!, [{ ...PAPER, key: 'yt:paper-video', title: `${PAPER.title} (Official Video)` }]);
    expect(snackbar.items.at(-1)?.message).toBe(`Added to Mix. "${PAPER.title} (Official Video)" may already be there in another version`);
  });

  it('lists made from listening: a liked song never played is offered, and the list can be kept as a playlist', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    const made = within(await screen.findByRole('list', { name: 'Made from your listening' }));
    // Only lists with songs in them are shown.
    expect(made.getAllByRole('button').map((b) => b.textContent?.replace(/\s+/g, ' ').trim())).toEqual(['Recently added 1 song', 'Liked, not played yet 1 song']);
    await fireEvent.click(made.getByRole('button', { name: /^Liked, not played yet/ }));
    expect(await screen.findByRole('heading', { name: 'Liked, not played yet' })).toBeTruthy();
    expect(within(await screen.findByTestId('smart-list')).getByText(PAPER.title)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Save as playlist' }));
    await nameAndConfirm('Save as playlist', 'To hear', 'Save');
    await waitFor(() => expect(library.playlists.map((p) => [p.name, p.trackCount])).toEqual([['To hear', 1]]));
    // Played once: it is no longer unplayed, and the page says so.
    mock.recordPlay(PAPER);
    library.snapshot = { ...library.snapshot, revision: library.snapshot.revision + 1 };
    expect(await screen.findByText('Every song you liked has been played.')).toBeTruthy();
  });

  it('Your year in music, from History: what was played this year, its top song and the months as a table', async () => {
    mock.recordPlay(PAPER);
    mock.recordPlay(PAPER);
    mock.recordPlay(NEON);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'History' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Your year in music' }));
    const year = new Date().getFullYear();
    expect(await screen.findByRole('heading', { name: `Your ${year} in music` })).toBeTruthy();
    const page = within(await screen.findByTestId('year-review'));
    expect(page.getByText('Plays', { selector: 'dt' }).nextElementSibling?.textContent).toBe('3');
    const top = page.getByRole('list', { name: `Your top songs of ${year}` });
    expect(within(top).getAllByText(/^\d+ plays?$/).map((x) => x.textContent)).toEqual(['2 plays', '1 play']);
    const thisMonth = new Intl.DateTimeFormat(undefined, { month: 'long' }).format(new Date());
    const row = page.getByRole('rowheader', { name: thisMonth }).closest('tr')!;
    expect(row.lastElementChild?.textContent).toBe('3');
    // No year after this one; none before the first play.
    expect((screen.getByRole('button', { name: 'The year after' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'The year before' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('an album of YouTube Music is saved from its page, shows under Albums, and can be removed with Undo', async () => {
    await openApp();
    nav.openRelease({ id: 'OLAK5uy_demo', title: 'Night Drive', subtitle: 'Album • 2024', thumbnail: null, artist: 'Demo Artist' });
    const save = await screen.findByRole('button', { name: 'Save' });
    expect(save.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(save);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Saved' }).getAttribute('aria-pressed')).toBe('true'));
    expect(snackbar.items.at(-1)?.message).toBe('Saved “Night Drive” to your library');
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Albums' }));
    const grid = within(await screen.findByRole('list', { name: 'Saved albums' }));
    expect(grid.getByText('Night Drive')).toBeTruthy();
    await fireEvent.click(grid.getByRole('button', { name: 'Remove Night Drive from your library' }));
    await waitFor(() => expect(screen.queryByRole('list', { name: 'Saved albums' })).toBeNull());
    const undo = snackbar.items.at(-1)!;
    expect(undo.message).toBe('Removed “Night Drive” from your library');
    undo.action!.run();
    expect(within(await screen.findByRole('list', { name: 'Saved albums' })).getByText('Night Drive')).toBeTruthy();
    // A playlist is kept with the playlists, not the albums.
    await mock.releaseSave({ id: 'PLmix', title: 'Road Mix', artist: '', subtitle: 'Playlist', thumbnail: null });
    await fireEvent.click(screen.getByRole('tab', { name: 'Playlists' }));
    expect(within(await screen.findByRole('list', { name: 'Saved from YouTube Music' })).getByText('Road Mix')).toBeTruthy();
  });

  it('Artists lists the artists of the saved songs, the one with the most first; it sorts, searches and opens an artist', async () => {
    await mock.setLiked(NEON, true);
    await mock.setLiked(PAPER, true);
    await mock.playlistCreate('Mix', [PAPER, { ...ORBIT, key: 'yt:alma2', artist: 'alma vey & Lowtide' }]);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Artists' }));
    const grid = await screen.findByRole('list', { name: 'Artists' });
    const names = () => within(grid).getAllByRole('button').map((b) => b.getAttribute('aria-label'));
    // A shared credit counts for each artist; case makes no other artist.
    expect(names()).toEqual(['Open Alma Vey, 2 songs', 'Open Lowtide, 2 songs']);
    expect(screen.getByRole('status').textContent).toBe('2 artists');
    await fireEvent.input(screen.getByRole('searchbox', { name: 'Search your artists' }), { target: { value: 'LOW' } });
    await waitFor(() => expect(names()).toEqual(['Open Lowtide, 2 songs']));
    await fireEvent.click(within(grid).getByRole('button', { name: /^Open Lowtide/ }));
    await waitFor(() => expect(nav.route).toBe('artist'));
    expect(nav.artist?.name).toBe('Lowtide');
  });

  it('creating from the Library opens the new, empty playlist', async () => {
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    expect(await screen.findByText('No playlists yet')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'New playlist' }));
    await nameAndConfirm('New playlist', 'Focus', 'Create');
    expect(await screen.findByRole('heading', { name: 'Focus' })).toBeTruthy();
    expect(screen.getByText('This playlist is empty')).toBeTruthy();
  });

  it("a playlist tile's More button opens its menu; Delete takes it away and Undo brings it back whole", async () => {
    const id = await mock.playlistCreate('Road trip', [NEON, PAPER]);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Road trip' }));
    // A narrow window gets the sheet.
    const sheet = await screen.findByRole('dialog', { name: 'Road trip' });
    await fireEvent.click(within(sheet).getByRole('button', { name: 'Delete playlist' }));
    await waitFor(() => expect(library.playlists).toHaveLength(0));
    expect(await screen.findByText('No playlists yet')).toBeTruthy();
    const note = snackbar.items.at(-1)!;
    expect(note.message).toBe('Deleted "Road trip"');
    note.action!.run();
    await waitFor(() => expect(library.playlists.map((p) => p.name)).toEqual(['Road trip']));
    expect((await mock.playlistGet(id)).entries.map((e) => e.track.key)).toEqual([NEON.key, PAPER.key]);
  });

  it("a right-click on a playlist in the sidebar opens its menu beside the pointer: Play, Rename and Delete", async () => {
    setWide(true);
    await mock.playlistCreate('Road trip', [NEON, PAPER]);
    await openApp();
    const side = within(screen.getByRole('navigation', { name: 'Main' }));
    const entry = await side.findByRole('button', { name: /^Road trip/ });
    await fireEvent.contextMenu(entry, { clientX: 40, clientY: 300 });
    let menu = await screen.findByRole('menu', { name: 'Road trip' });
    expect(within(menu).getAllByRole('menuitem').map((b) => b.textContent)).toEqual(['Play', 'Shuffle', 'Rename', 'Delete playlist']);
    await fireEvent.click(within(menu).getByRole('menuitem', { name: 'Play' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.key)).toEqual([NEON.key, PAPER.key]));
    expect(screen.queryByRole('menu')).toBeNull();

    await fireEvent.contextMenu(entry, { clientX: 40, clientY: 300 });
    menu = await screen.findByRole('menu', { name: 'Road trip' });
    await fireEvent.click(within(menu).getByRole('menuitem', { name: 'Rename' }));
    await nameAndConfirm('Rename playlist', 'Long drive', 'Save');
    await waitFor(() => expect(library.playlists.map((p) => p.name)).toEqual(['Long drive']));

    // An empty playlist has nothing to play: the menu starts on Rename, and Escape closes it.
    await mock.playlistCreate('Empty', []);
    await fireEvent.contextMenu(await side.findByRole('button', { name: /^Empty/ }), { clientX: 40, clientY: 300 });
    menu = await screen.findByRole('menu', { name: 'Empty' });
    expect(within(menu).getAllByRole('menuitem').map((b) => b.textContent)).toEqual(['Rename', 'Delete playlist']);
    await waitFor(() => expect(document.activeElement?.textContent).toBe('Rename'));
    await fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    await mock.playlistDelete(library.playlists.find((p) => p.name === 'Empty')!.id);

    // Deleting the playlist that is open leaves its page for Library's playlists.
    await fireEvent.click(side.getByRole('button', { name: /^Long drive/ }));
    await screen.findByRole('heading', { name: 'Long drive' });
    await fireEvent.contextMenu(side.getByRole('button', { name: /^Long drive/ }), { clientX: 40, clientY: 300 });
    await fireEvent.click(within(await screen.findByRole('menu', { name: 'Long drive' })).getByRole('menuitem', { name: 'Delete playlist' }));
    await waitFor(() => expect(nav.route).toBe('library'));
    expect(nav.libraryTab).toBe('playlists');
    expect(library.playlists).toHaveLength(0);
  });

  async function openPlaylist(name: string) {
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    await fireEvent.click(await screen.findByRole('button', { name: new RegExp(`^${name}`) }));
    await screen.findByRole('heading', { name });
  }
  const titles = async (id: number) => (await mock.playlistGet(id)).entries.map((e) => e.track.title);

  it('Play queues the playlist in order; Shuffle turns shuffle on', async () => {
    await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT]);
    await openApp();
    await openPlaylist('Mix');
    await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Neon Harbor', 'Paper Planes', 'Slow Orbit']));
    await fireEvent.click(screen.getByRole('button', { name: 'Shuffle' }));
    await waitFor(() => expect(player.state.shuffle).toBe(true));
  });

  it('Keep offline downloads a playlist, shows how far it is, and is let go from Library > Offline with Undo', async () => {
    const id = await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT]);
    mock.offlinePending = new Set([PAPER.key, ORBIT.key]);
    await openApp();
    await openPlaylist('Mix');
    const keep = screen.getByTestId('offline-keep');
    expect(keep.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(keep);
    await waitFor(() => expect(keep.getAttribute('aria-pressed')).toBe('true'));
    expect(keep.textContent).toContain('Kept offline');
    expect(snackbar.items.at(-1)?.message).toBe('Keeping Mix offline. Its songs download in the background.');
    const bar = await screen.findByRole('progressbar', { name: 'Downloading for offline' });
    expect(bar.getAttribute('aria-valuenow')).toBe('1');
    expect(bar.getAttribute('aria-valuemax')).toBe('3');
    mock.offlinePending = new Set();
    mock.emitOffline();
    expect((await screen.findByTestId('offline-status')).textContent).toBe('Kept offline: all 3 songs are on this device.');
    expect(screen.queryByRole('progressbar', { name: 'Downloading for offline' })).toBeNull();

    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Offline' }));
    const kept = await screen.findByRole('region', { name: 'Kept offline' });
    expect(within(kept).getByRole('button', { name: 'Mix' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Remove played songs' })).toBeTruthy();
    await fireEvent.click(within(kept).getByRole('button', { name: 'Stop keeping Mix offline' }));
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Kept offline' })).toBeNull());
    expect((await mock.offlineGet()).lists).toEqual([]);
    const undo = snackbar.items.at(-1)!;
    expect(undo.message).toBe('Mix is no longer kept offline. Its songs stay until they make room for others.');
    undo.action!.run();
    await waitFor(async () => expect((await mock.offlineGet()).lists.map((l) => l.list)).toEqual([`playlist:${id}`]));
  });

  it('keeping Liked songs offline while offline songs are off turns them on, and says so', async () => {
    await mock.setLiked(NEON, true);
    await mock.audioCacheSetLimit(0);
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByTestId('offline-keep'));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('Keeping Liked songs offline. Offline songs are turned on, up to 1 GB: change it in Library > Offline.'));
    expect((await mock.audioCacheGet()).limitMb).toBe(1024);
    expect((await screen.findByTestId('offline-status')).textContent).toBe('Kept offline: its song is on this device.');
  });

  it('a row plays the playlist from that song and leaves shuffle as it is', async () => {
    await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT]);
    await openApp();
    await player.toggleShuffle();
    await openPlaylist('Mix');
    await fireEvent.click(await screen.findByRole('button', { name: new RegExp(`^${PAPER.title}`) }));
    await waitFor(() => expect(player.shown?.track.key).toBe(PAPER.key));
    expect(player.state.shuffle).toBe(true);
    expect(player.state.queue).toHaveLength(3);
  });

  it('the spine shows each song as a segment as long as the song, follows the order, and plays from a segment', async () => {
    await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT]);
    await openApp();
    await openPlaylist('Mix');
    const spine = await screen.findByTestId('spine');
    expect(spine.getAttribute('aria-hidden')).toBe('true'); // the list below is the way in for the keyboard and screen readers
    const segs = [...spine.querySelectorAll<HTMLButtonElement>('button')];
    expect(segs.map((b) => b.getAttribute('aria-label'))).toEqual(['Neon Harbor', 'Paper Planes', 'Slow Orbit']);
    expect(segs.map((b) => b.style.flexGrow)).toEqual([NEON, PAPER, ORBIT].map((t) => String(Math.max(30_000, t.durationMs ?? 180_000))));
    expect(segs.every((b) => b.tabIndex === -1)).toBe(true);
    await fireEvent.click(segs[1]!);
    await waitFor(() => expect(player.shown?.track.key).toBe(PAPER.key));
    await waitFor(() => expect(segs[1]!.hasAttribute('data-current')).toBe(true));
  });

  it('reorders by buttons and by dragging, and removal offers Undo', async () => {
    const id = await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT]);
    await openApp();
    await openPlaylist('Mix');
    await fireEvent.click(screen.getByRole('button', { name: 'Move Neon Harbor down' }));
    await waitFor(async () => expect(await titles(id)).toEqual(['Paper Planes', 'Neon Harbor', 'Slow Orbit']));
    // Dragging is by pointer events on the handle (HTML5 drag and drop can be swallowed by the window on Windows).
    const items = within(await screen.findByRole('list', { name: 'Songs in Mix' })).getAllByRole('listitem');
    items.forEach((li, i) => (li.getBoundingClientRect = () => ({ top: i * 40, height: 40, bottom: i * 40 + 40 }) as DOMRect));
    const handle = screen.getAllByTestId('drag-handle')[0]!;
    handle.setPointerCapture = vi.fn();
    handle.releasePointerCapture = vi.fn();
    const pointer = (type: string, y: number) =>
      handle.dispatchEvent(new PointerEvent(type, { pointerId: 1, clientY: y, button: 0, pointerType: 'mouse', bubbles: true, cancelable: true }));
    pointer('pointerdown', 20);
    pointer('pointermove', 130);
    pointer('pointerup', 130);
    await waitFor(async () => expect(await titles(id)).toEqual(['Neon Harbor', 'Slow Orbit', 'Paper Planes']));

    await fireEvent.click(await screen.findByRole('button', { name: 'Remove Slow Orbit from playlist' }));
    await waitFor(async () => expect(await titles(id)).toEqual(['Neon Harbor', 'Paper Planes']));
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(async () => expect(await titles(id)).toEqual(['Neon Harbor', 'Slow Orbit', 'Paper Planes']));
  });

  it('renames through the prompt, and shows a clear message for a bad name', async () => {
    const id = await mock.playlistCreate('Mix', [NEON]);
    await openApp();
    await openPlaylist('Mix');
    await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
    await nameAndConfirm('Rename playlist', 'Late night', 'Save');
    expect(await screen.findByRole('heading', { name: 'Late night' })).toBeTruthy();
    expect((await mock.playlistGet(id)).name).toBe('Late night');
  });

  it('deleting returns to the Library, and Undo brings the playlist back', async () => {
    await mock.playlistCreate('Mix', [NEON, PAPER]);
    await openApp();
    await openPlaylist('Mix');
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(library.playlists).toHaveLength(0));
    expect(await screen.findByText('No playlists yet')).toBeTruthy();
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(library.playlists.map((p) => [p.name, p.trackCount])).toEqual([['Mix', 2]]));
  });

  it('Export asks for this playlist to be saved and says what was saved', async () => {
    const id = await mock.playlistCreate('Mix', [NEON, PAPER]);
    await openApp();
    await openPlaylist('Mix');
    await fireEvent.click(screen.getByRole('button', { name: 'Export' }));
    await waitFor(() => expect(mock.exported).toEqual([id]));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('Saved 2 songs to Demo.json.'));
  });

  it('Import opens the playlist that was made, and says how many entries could not be used', async () => {
    const id = await mock.playlistCreate('Brought in', [NEON]);
    mock.importResult = { id, name: 'Brought in', songs: 1, skipped: 2, stopped: null };
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Import playlist' }));
    expect(await screen.findByRole('heading', { name: 'Brought in' })).toBeTruthy();
    expect(snackbar.items.at(-1)?.message).toBe('Imported “Brought in” with 1 song. 2 could not be found or used.');
  });

  it('a song list being matched shows how far it is, and an early stop is said', async () => {
    const id = await mock.playlistCreate('From a list', [NEON]);
    let finish: (r: ImportedPlaylistDto) => void = () => {};
    mock.playlistImport = () => new Promise<ImportedPlaylistDto>((resolve) => (finish = resolve));
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    const button = await screen.findByRole('button', { name: 'Import playlist' });
    await fireEvent.click(button);
    mock.emitImportProgress({ done: 3, total: 10 });
    const busy = await screen.findByRole('button', { name: 'Matching 3 of 10…' });
    expect((busy as HTMLButtonElement).disabled).toBe(true);
    // A bar above the page says how far it is, whichever tab is open.
    expect(within(screen.getByTestId('import-progress')).getByRole('progressbar').getAttribute('aria-valuetext')).toBe(
      "Finding the playlist's songs on YouTube Music: 3 of 10",
    );
    finish({ id, name: 'From a list', songs: 3, skipped: 1, stopped: 'YouTube is limiting requests right now.' });
    expect(await screen.findByRole('heading', { name: 'From a list' })).toBeTruthy();
    expect(snackbar.items.at(-1)?.message).toBe(
      'Imported “From a list” with 3 songs. 1 could not be found or used. It stopped early: YouTube is limiting requests right now.',
    );
  });

  describe('Spotify import', () => {
    const CLIENT = '0123456789abcdef0123456789ABCDEF';

    async function connect() {
      nav.openSettings('connections');
      const box = (await screen.findByRole('textbox', { name: 'Spotify client id' })) as HTMLInputElement;
      const button = () => screen.getByRole('button', { name: 'Connect' }) as HTMLButtonElement;
      await fireEvent.input(box, { target: { value: 'not an id' } });
      expect(button().disabled).toBe(true);
      await fireEvent.input(box, { target: { value: ` ${CLIENT} ` } });
      expect(button().disabled).toBe(false);
      await fireEvent.click(button());
    }

    async function openSheet() {
      await go(/Library/);
      await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'From Spotify' }));
      return screen.findByRole('dialog', { name: 'Import from Spotify' });
    }

    it("connects with the listener's own client id, then makes a playlist of a Spotify playlist and opens it", async () => {
      await openApp();
      await connect();
      expect(await screen.findByText(/^Connected\./)).toBeTruthy();
      expect(mock.spotify.clientId).toBe(CLIENT.toLowerCase());
      expect(screen.getByRole('button', { name: 'Disconnect' })).toBeTruthy();
      nav.themeSheetOpen = false;
      const sheet = await openSheet();
      const list = await within(sheet).findByRole('list', { name: 'Your Spotify playlists' });
      expect(within(list).getAllByRole('button').map((b) => b.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
        'Liked Songs 3 songs · You',
        'Road trip 2 songs · You',
        'Followed mix Someone else · songs not shared by Spotify',
      ]);
      // Spotify shares no songs of a playlist the listener only follows: it cannot be picked.
      expect((within(list).getByRole('button', { name: /Followed mix/ }) as HTMLButtonElement).disabled).toBe(true);
      await fireEvent.click(within(list).getByRole('button', { name: /Road trip/ }));
      expect(await screen.findByRole('heading', { name: 'Road trip' })).toBeTruthy();
      expect(mock.spotifyImports).toEqual([{ id: '37i9dQZF1DXcBWIGoYBM5M', name: 'Road trip' }]);
      expect(snackbar.items.at(-1)?.message).toBe('Imported “Road trip” with 2 songs.');
      // The import's progress ended with its last song: the file import is free again.
      await go(/Library/);
      await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
      expect((await screen.findByRole('button', { name: 'Import playlist' }) as HTMLButtonElement).disabled).toBe(false);
    });

    it('without a connection the sheet sends the listener to Settings > Connections', async () => {
      await openApp();
      const sheet = await openSheet();
      await fireEvent.click(within(sheet).getByRole('button', { name: 'Open Settings' }));
      await waitFor(() => expect(nav.themeSheetOpen).toBe(true));
      expect(nav.settingsTab).toBe('connections');
    });

    it('a refused sign-in says why, and a failed import says why and leaves the sheet open', async () => {
      await openApp();
      mock.spotifyFailure = 'Spotify did not sign you in (access_denied).';
      await connect();
      expect((await screen.findByRole('alert')).textContent).toContain('access_denied');
      expect(screen.getByText('Not connected.')).toBeTruthy();
      mock.spotifyFailure = null;
      await fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
      await screen.findByText(/^Connected\./);
      nav.themeSheetOpen = false;
      const sheet = await openSheet();
      const list = await within(sheet).findByRole('list', { name: 'Your Spotify playlists' });
      mock.spotifyFailure = 'Spotify is limiting requests right now.';
      await fireEvent.click(within(list).getByRole('button', { name: /Liked Songs/ }));
      await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('Spotify is limiting requests right now.'));
      expect(screen.getByRole('dialog', { name: 'Import from Spotify' })).toBeTruthy();
      expect(nav.route).toBe('library');
    });

    it('disconnecting forgets the sign-in and keeps the client id', async () => {
      await openApp();
      await connect();
      await fireEvent.click(await screen.findByRole('button', { name: 'Disconnect' }));
      expect(await screen.findByText('Not connected.')).toBeTruthy();
      expect(mock.spotify).toMatchObject({ connected: false, clientId: CLIENT.toLowerCase() });
      expect((screen.getByRole('textbox', { name: 'Spotify client id' }) as HTMLInputElement).value).toBe(CLIENT.toLowerCase());
    });
  });

  describe('Import from a link', () => {
    async function openSheet() {
      await go(/Library/);
      await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
      await fireEvent.click(await screen.findByRole('button', { name: 'From a link' }));
      return screen.findByRole('dialog', { name: 'Import from a link' });
    }

    async function paste(sheet: HTMLElement, link: string) {
      const box = within(sheet).getByRole('textbox', { name: /Playlist link/ }) as HTMLInputElement;
      await fireEvent.input(box, { target: { value: link } });
      await fireEvent.click(within(sheet).getByRole('button', { name: 'Import' }));
    }

    it('a YouTube Music playlist link makes a playlist of it and opens it, with no account', async () => {
      await openApp();
      const sheet = await openSheet();
      expect((within(sheet).getByRole('button', { name: 'Import' }) as HTMLButtonElement).disabled).toBe(true);
      await paste(sheet, '  https://music.youtube.com/playlist?list=PLabcdefghij123  ');
      expect(await screen.findByRole('heading', { name: 'Demo YouTube playlist' })).toBeTruthy();
      expect(mock.linkImports).toEqual(['https://music.youtube.com/playlist?list=PLabcdefghij123']);
      expect(snackbar.items.at(-1)?.message).toBe('Imported “Demo YouTube playlist” with 3 songs.');
      expect(screen.queryByRole('dialog', { name: 'Import from a link' })).toBeNull();
    });

    it('a Deezer playlist shows how far the matching on YouTube Music is', async () => {
      const id = await mock.playlistCreate('Road trip', [NEON]);
      let finish: (r: ImportedPlaylistDto) => void = () => {};
      mock.playlistImportLink = () => new Promise<ImportedPlaylistDto>((resolve) => (finish = resolve));
      await openApp();
      const sheet = await openSheet();
      await paste(sheet, 'https://www.deezer.com/en/playlist/3155776842');
      expect((await within(sheet).findByRole('status')).textContent).toBe('Reading the playlist…');
      mock.emitImportProgress({ done: 2, total: 9 });
      await waitFor(() => expect(within(sheet).getByRole('status').textContent).toBe('Finding the songs on YouTube Music…'));
      const bar = within(sheet).getByRole('progressbar');
      expect([bar.getAttribute('aria-valuenow'), bar.getAttribute('aria-valuemax')]).toEqual(['2', '9']);
      expect(bar.getAttribute('aria-valuetext')).toBe('Finding the songs on YouTube Music: 2 of 9');
      expect((within(sheet).getByRole('button', { name: 'Import' }) as HTMLButtonElement).disabled).toBe(true);
      finish({ id, name: 'Road trip', songs: 8, skipped: 1, stopped: null });
      expect(await screen.findByRole('heading', { name: 'Road trip' })).toBeTruthy();
      expect(snackbar.items.at(-1)?.message).toBe('Imported “Road trip” with 8 songs. 1 could not be found on YouTube Music.');
    });

    it('a link Pyxee cannot read says why and keeps the sheet open; a Spotify link leads to From Spotify', async () => {
      await openApp();
      const sheet = await openSheet();
      await paste(sheet, 'https://example.com/whatever');
      expect((await within(sheet).findByRole('alert')).textContent).toContain('Paste the link of a public YouTube, YouTube Music or Deezer playlist');
      expect(within(sheet).queryByRole('button', { name: 'From Spotify' })).toBeNull();
      await paste(sheet, 'https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc');
      await waitFor(() => expect(within(sheet).getByRole('alert').textContent).toContain('without an account'));
      await fireEvent.click(within(sheet).getByRole('button', { name: 'From Spotify' }));
      expect(await screen.findByRole('dialog', { name: 'Import from Spotify' })).toBeTruthy();
      await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Import from a link' })).toBeNull());
      expect(mock.playlistCalls).toEqual([]);
    });
  });

  it('closing the Import dialog changes nothing', async () => {
    await openApp();
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Playlists' }));
    const before = snackbar.items.length;
    await fireEvent.click(await screen.findByRole('button', { name: 'Import playlist' }));
    await waitFor(() => expect(snackbar.items.length).toBe(before));
    expect(screen.queryByRole('heading', { name: /Brought in/ })).toBeNull();
  });

  it('a playlist deleted elsewhere shows a gentle message, not an error', async () => {
    const id = await mock.playlistCreate('Mix', [NEON]);
    await openApp();
    await openPlaylist('Mix');
    await mock.playlistDelete(id);
    expect(await screen.findByText('This playlist no longer exists')).toBeTruthy();
  });

  it('Save queue as playlist stores the whole queue under the chosen name', async () => {
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    await waitFor(() => expect(player.state.queue.length).toBe(DEMO_TRACKS.length));
    await go(/Queue/);
    await fireEvent.click(await screen.findByRole('button', { name: 'Save as playlist' }));
    await nameAndConfirm('Save queue as playlist', 'Session', 'Save');
    await waitFor(() => expect(library.playlists.map((p) => [p.name, p.trackCount])).toEqual([['Session', DEMO_TRACKS.length]]));
    expect(snackbar.items.at(-1)?.message).toBe(`Saved ${DEMO_TRACKS.length} songs as Session`);
  });
});

describe('history and Home', () => {
  it('a song listened to for long enough appears under Today, and clearing can be undone', async () => {
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    await listen(NEON, 31);
    await waitFor(() => expect(library.snapshot.historyCount).toBe(1));
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'History' }));
    const today = await screen.findByRole('list', { name: 'Played Today' });
    expect(within(today).getByText('Neon Harbor')).toBeTruthy();
    // A diary: each play is stamped with its time of day (read out after the artist), and the day counts its plays.
    expect(within(today).getByText(/^, played at \d{1,2}:\d{2}/)).toBeTruthy();
    expect(screen.getAllByText('1 play')).toHaveLength(2); // the whole history, and the day

    await fireEvent.click(screen.getByRole('button', { name: 'Clear history' }));
    expect(await screen.findByText('No history yet')).toBeTruthy();
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(library.snapshot.historyCount).toBe(1));
  });

  it('Refresh covers checks the saved songs, says so, and cannot be started twice at once', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await go(/Library/);
    // Held until the test lets it finish, as a refresh of a big library takes a while.
    let finish!: () => void;
    const real = mock.libraryRefreshCovers.bind(mock);
    const calls = vi.fn();
    mock.libraryRefreshCovers = async () => {
      calls();
      await new Promise<void>((done) => (finish = done));
      return real();
    };
    const button = await screen.findByRole('button', { name: 'Refresh covers' });
    await fireEvent.click(button);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Refreshing covers…' }).hasAttribute('disabled')).toBe(true));
    await fireEvent.click(screen.getByRole('button', { name: 'Refreshing covers…' }));
    expect(calls).toHaveBeenCalledTimes(1);
    // The bar runs without an end until the first count, then fills song by song; it stays when the tab changes.
    const bar = () => within(screen.getByTestId('cover-progress')).getByRole('progressbar');
    expect(bar().getAttribute('aria-valuenow')).toBeNull();
    mock.emitCoverProgress({ done: 0, total: 1 });
    await waitFor(() => expect(bar().getAttribute('aria-valuetext')).toBe('Refreshing covers and albums: 0 of 1'));
    await fireEvent.click(screen.getByRole('tab', { name: 'Albums' }));
    expect(bar()).toBeTruthy();
    finish();
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('Checked 1 song: every cover was already right.'));
    expect(screen.queryByTestId('cover-progress')).toBeNull();
    await fireEvent.click(screen.getByRole('tab', { name: 'Liked songs' }));
    expect(screen.getByRole('button', { name: 'Refresh covers' }).hasAttribute('disabled')).toBe(false);
  });

  it('a song skipped quickly leaves no history', async () => {
    await openApp();
    await fireEvent.click(await row('Neon Harbor'));
    await listen(NEON, 5);
    expect(library.snapshot.historyCount).toBe(0);
  });

  it('Home fills with the top card ways in (likes, surprise), Recently played and On repeat as you listen, and Explore with radio cards', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await player.playTracks([NEON, ORBIT]);
    await listen(NEON, 31);
    await player.next();
    await listen(ORBIT, 31);
    await go(/Home/);
    expect(await screen.findByRole('button', { name: 'Surprise me' })).toBeTruthy(); // beside the top card
    expect(screen.queryByText(/Demo tracks/)).toBeNull();
    expect(screen.queryByRole('list', { name: 'Start a radio' })).toBeNull(); // radios are Explore's
    const recent = within(screen.getByRole('list', { name: 'Recently played' }));
    expect(recent.getByRole('button', { name: /^Neon Harbor/ })).toBeTruthy();
    // What you like but did not play lately is a favourite (a cover shelf of its own).
    expect(within(screen.getByRole('list', { name: 'On repeat' })).getByRole('button', { name: `Play ${PAPER.title}` })).toBeTruthy();
    // The song that is playing is the top card, so the list below does not show it a second time.
    expect(recent.queryByRole('button', { name: /^Slow Orbit/ })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: /Liked songs/ }));
    expect(await screen.findByRole('list', { name: 'Liked songs' })).toBeTruthy();
    await go(/Explore/);
    const radios = await screen.findByRole('list', { name: 'Start a radio' });
    // The song that is playing has its radio on already, so its artist is not offered again; the liked one's artist is.
    expect(within(radios).queryByRole('button', { name: `Start a radio from ${ORBIT.artist}` })).toBeNull();
    expect(within(radios).getByRole('button', { name: `Start a radio from ${PAPER.artist}` })).toBeTruthy();
  });

  it('a click on a Recently played song on Home starts a radio from it, Play recent replays the whole list, and Tune in on Explore starts a radio too', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await player.playTracks([NEON, ORBIT]);
    await listen(NEON, 31);
    await player.next();
    await listen(ORBIT, 31);
    await go(/Home/);
    const recent = within(await screen.findByRole('list', { name: 'Recently played' }));
    const related = vi.spyOn(mock, 'relatedGet');
    await fireEvent.click(recent.getByRole('button', { name: /^Neon Harbor/ }));
    await waitFor(() => expect(player.shown?.track.key).toBe(NEON.key));
    await waitFor(() => expect(related).toHaveBeenCalledWith(NEON.key, expect.any(Number))); // a radio: the shelf is not queued
    related.mockClear();
    await fireEvent.click(await screen.findByRole('button', { name: 'Play recently played songs again' }));
    await waitFor(() => expect(player.shown?.track.key).toBe(ORBIT.key)); // the button plays the shelf: the newest that is not the one playing
    expect(related).not.toHaveBeenCalled();
    await go(/Explore/);
    await fireEvent.click(within(await screen.findByRole('list', { name: 'Start a radio' })).getByRole('button', { name: `Start a radio from ${PAPER.artist}` }));
    await waitFor(() => expect(related).toHaveBeenCalledWith(PAPER.key, expect.any(Number)));
  });

  it('a right-click on a Recently played song on Home or the Pick up card opens the song menu', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await player.playTracks([NEON, ORBIT]);
    await listen(NEON, 31);
    await player.next();
    await listen(ORBIT, 31);
    await go(/Home/);
    const menuKey = () => nav.menuTrack?.key;
    const tile = within(await screen.findByRole('list', { name: 'Recently played' })).getByRole('button', { name: /^Neon Harbor/ });
    await fireEvent.contextMenu(tile);
    expect(menuKey()).toBe(NEON.key);
    expect(nav.menuOpener).toBe(tile);
    nav.menuTrack = null;
    await fireEvent.contextMenu(screen.getByTestId('resume'));
    expect(menuKey()).toBe(ORBIT.key);
  });

  it('the Pick up card follows the song that is playing and only says Resume while it is paused', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    await player.playTracks([NEON, ORBIT]);
    await listen(NEON, 31);
    await go(/Home/);
    const card = () => screen.getByTestId('resume');
    await waitFor(() => expect(within(card()).getByText(NEON.title)).toBeTruthy());
    expect(within(card()).getByText('Now playing')).toBeTruthy();
    expect(within(card()).getByRole('button', { name: `Pause ${NEON.title}` })).toBeTruthy();
    expect(within(card()).queryByRole('button', { name: /^Resume/ })).toBeNull();
    // The next song starts: the card changes with it, without leaving Home.
    await player.next();
    await listen(ORBIT, 1);
    await waitFor(() => expect(within(card()).getByText(ORBIT.title)).toBeTruthy());
    expect(within(card()).getByText('Now playing')).toBeTruthy();
    // Paused: now it is a place to pick up from.
    await fireEvent.click(within(card()).getByRole('button', { name: `Pause ${ORBIT.title}` }));
    await waitFor(() => expect(within(card()).getByText('Pick up where you left off')).toBeTruthy());
    await fireEvent.click(within(card()).getByRole('button', { name: `Resume ${ORBIT.title}` }));
    await waitFor(() => expect(within(card()).getByText('Now playing')).toBeTruthy());
  });

  it("Home's banner turns from the song that plays to a featured mix of your songs, and Save likes the song", async () => {
    for (const t of [PAPER, DEMO_TRACKS[3]!, DEMO_TRACKS[4]!, DEMO_TRACKS[5]!]) await mock.setLiked(t, true);
    await openApp();
    await player.playTracks([NEON, ORBIT]);
    await listen(NEON, 31);
    await player.next();
    await listen(ORBIT, 31);
    await go(/Home/);
    const card = () => within(screen.getByTestId('resume'));
    expect(await card().findByText('Now playing')).toBeTruthy();
    // Save likes the song on the card, and says so.
    await fireEvent.click(card().getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(library.isLiked(ORBIT.key)).toBe(true));
    expect(card().getByRole('button', { name: 'Saved' }).getAttribute('aria-pressed')).toBe('true');
    // The banner is a carousel: the song first, then a mix of what you play most and like, which plays from its first song.
    const banner = within(screen.getByRole('region', { name: 'Featured' }));
    expect(banner.getByRole('button', { name: `Show ${ORBIT.title}` }).getAttribute('aria-current')).toBe('true');
    await fireEvent.click(banner.getByRole('button', { name: 'Next feature' }));
    const mix = within(await banner.findByRole('group', { name: /^2 of \d+: Your mix$/ }));
    expect(mix.getByText('Featured mix')).toBeTruthy();
    expect(banner.getByRole('button', { name: 'Show Your mix' }).getAttribute('aria-current')).toBe('true');
    expect(screen.queryByTestId('resume')).toBeNull();
    // The dots go straight to a slide, and the arrows go round.
    await fireEvent.click(banner.getByRole('button', { name: `Show ${ORBIT.title}` }));
    expect(await screen.findByTestId('resume')).toBeTruthy();
    await fireEvent.click(banner.getByRole('button', { name: 'Previous feature' }));
    expect(banner.getByRole('button', { name: /^Show / , current: true })).toBe(banner.getAllByRole('button', { name: /^Show / }).at(-1));
    await fireEvent.click(banner.getByRole('button', { name: 'Show Your mix' }));
    await fireEvent.click(await banner.findByRole('button', { name: 'Play your mix' }));
    const mixFirst = (await mock.homeGet()).quickPicks[0]!;
    await waitFor(() => expect(player.shown?.track.key).toBe(mixFirst.key));
  });

  it("Home's mixes are made from the songs you played together, and the banner features playlists of the genres you play", async () => {
    const sitting = [NEON, PAPER, ORBIT, DEMO_TRACKS[3]!];
    await openApp();
    await player.playTracks(sitting);
    for (const [i, t] of sitting.entries()) {
      await listen(t, 31);
      if (i < sitting.length - 1 && player.shown?.track.key === t.key) await player.next(); // a short song may have ended by itself
    }
    await go(/Home/);
    // One sitting of four artists: one mix, led by one of them, with the others alongside.
    const mixes = within(await screen.findByRole('list', { name: 'Your mixes' }));
    const card = mixes.getByRole('button', { name: / Mix: / });
    for (const t of sitting) expect(card.getAttribute('aria-label')).toContain(t.artist);
    expect(within(card).getByText('4 songs')).toBeTruthy();
    await fireEvent.click(card);
    await waitFor(() => expect([player.shown?.track.key, ...player.upNext.map((e) => e.track.key)].sort()).toEqual(sitting.map((t) => t.key).sort()));
    // The banner turns to featured playlists of a genre you play, each saying why it is there; one that matches nothing
    // of yours is not featured.
    const banner = within(screen.getByRole('region', { name: 'Featured' }));
    await fireEvent.click(banner.getAllByRole('button', { name: /^Show / }).at(-1)!); // the playlists come after the song and your mix
    expect(await banner.findByText(/^Featured playlist · (Because you play|Like what's playing)/)).toBeTruthy();
    expect(banner.queryByText(/Today in /)).toBeNull();
    const tracks = vi.spyOn(mock, 'playlistTracksGet');
    await fireEvent.click(banner.getByRole('button', { name: /^Play (?!your mix)/ }));
    await waitFor(() => expect(tracks).toHaveBeenCalled());
    const first = (await tracks.mock.results[0]!.value)[0];
    await waitFor(() => expect(player.shown?.track.key).toBe(first.key));
  });

  it('with nothing loaded the top card offers to play the last song, not to resume it', async () => {
    mock.recordPlay(ORBIT);
    await openApp();
    const card = within(await screen.findByTestId('resume'));
    expect(card.getByText('Last played')).toBeTruthy();
    expect(card.queryByRole('button', { name: /^Resume/ })).toBeNull();
    await fireEvent.click(card.getByRole('button', { name: `Play ${ORBIT.title}` }));
    await waitFor(() => expect(player.shown?.track.title).toBe(ORBIT.title));
  });

  it('Surprise me with nothing but songs on this PC plays them all in a mixed order (a file has no radio)', async () => {
    const files = [NEON, PAPER, ORBIT].map((t) => ({ ...t, key: `file:/music/${t.title}.mp3` }));
    for (const f of files) mock.recordPlay(f);
    const related = vi.spyOn(mock, 'relatedGet');
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: 'Surprise me' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.key).sort()).toEqual(files.map((t) => t.key).sort()));
    expect(related).not.toHaveBeenCalled();
  });

  it('with no library data and no demo tracks, Home says what to do', async () => {
    mock.devCatalog = async () => [];
    await openApp();
    expect(await screen.findByText('Find your first song')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Search music' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Browse music' })).toBeTruthy();
  });
});

describe('library problems', () => {
  it('tells the user when the library could not be opened and changes will not be saved', async () => {
    mock.getLibrary = async () => ({ revision: 1, likedKeys: [], playlists: [], historyCount: 0, savedReleases: [], error: 'disk is read-only' });
    await openApp();
    const note = await screen.findByRole('status');
    expect(note.textContent).toContain("couldn't be opened");
    expect(note.textContent).toContain('disk is read-only');
    expect(note.textContent).toContain("won't be saved");
  });

  it('a failed like is reported, not swallowed', async () => {
    mock.setLiked = async () => { throw 'The library is unavailable.'; };
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: 'Like Neon Harbor' }));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('The library is unavailable.'));
    expect(library.isLiked(NEON.key)).toBe(false);
  });
});

describe('opening a playlist', () => {
  it('shows a skeleton while it loads, never "no longer exists"', async () => {
    const id = await mock.playlistCreate('Mix', [NEON]);
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const real = mock.playlistGet.bind(mock);
    mock.playlistGet = async (i: number) => {
      await gate;
      return real(i);
    };
    await openApp();
    nav.openPlaylist(id);
    expect(await screen.findByLabelText('Loading')).toBeTruthy();
    expect(screen.queryByText('This playlist no longer exists')).toBeNull();
    release();
    expect(await screen.findByRole('heading', { name: 'Mix' })).toBeTruthy();
  });

  it('a failed read is an error with Try again, not "no longer exists"', async () => {
    const id = await mock.playlistCreate('Mix', [NEON]);
    mock.playlistGet = async () => Promise.reject('The library is unavailable.');
    await openApp();
    nav.openPlaylist(id);
    expect(await screen.findByText('The playlist could not be opened.')).toBeTruthy();
    expect(screen.queryByText('This playlist no longer exists')).toBeNull();
  });
});

describe('the song menu in a wide window with a mouse', () => {
  const queueRow = (title: string) => () => [...document.querySelectorAll('li.row-edit')].find((l) => l.textContent?.includes(title))!;

  it('opens as a pop-up at the pointer, with the song on top, and Escape closes it', async () => {
    setWide(true);
    await openApp();
    await mock.setLiked(NEON, true);
    await go(/Library/);
    await fireEvent.contextMenu(await row('Neon Harbor'), { clientX: 120, clientY: 90 });
    const menu = await screen.findByRole('menu', { name: 'Neon Harbor' });
    expect(nav.menuAt).toMatchObject({ x: 120, y: 90, align: 'start' });
    for (const name of ['Play now', 'Play next', 'Add to queue', 'Start radio', 'Add to playlist', 'Go to artist']) expect(within(menu).getByRole('menuitem', { name })).toBeTruthy();
    await fireEvent.keyDown(menu, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    expect(nav.menuTrack).toBeNull();
  });

  it('the narrow window\'s sheet offers a radio too', async () => {
    await openApp();
    await mock.setLiked(NEON, true);
    await go(/Library/);
    await fireEvent.contextMenu(await row('Neon Harbor'));
    const sheet = within(await screen.findByRole('dialog', { name: 'Neon Harbor' }));
    await fireEvent.click(sheet.getByRole('button', { name: 'Start radio' }));
    await waitFor(() => expect(player.shown?.track.title).toBe('Neon Harbor'));
    expect(snackbar.items.at(-1)?.message).toBe('Starting a radio from Neon Harbor');
  });

  it('a song from this PC has no radio, and one without an artist has no artist to go to', async () => {
    await openApp();
    for (const wide of [false, true]) {
      setWide(wide);
      openTrackMenu({ ...NEON, key: 'file:/music/a.mp3', artist: '  ' }, { event: new MouseEvent('contextmenu') });
      const menu = within(await screen.findByRole(wide ? 'menu' : 'dialog', { name: 'Neon Harbor' }));
      const role = wide ? 'menuitem' : 'button';
      expect(menu.getByRole(role, { name: 'Add to playlist' })).toBeTruthy();
      expect(menu.queryByRole(role, { name: 'Start radio' })).toBeNull();
      expect(menu.queryByRole(role, { name: 'Go to artist' })).toBeNull();
      nav.closeMenu();
      await waitFor(() => expect(screen.queryByRole(wide ? 'menu' : 'dialog', { name: 'Neon Harbor' })).toBeNull());
    }
  });

  it('Go to artist from Now Playing closes it onto the artist page', async () => {
    await openApp();
    await player.playTracks([NEON, PAPER]);
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Now Playing' }));
    const np = await screen.findByTestId('np-root');
    await fireEvent.contextMenu([...np.querySelectorAll('li.row-edit')].find((l) => l.textContent?.includes('Paper Planes'))!);
    await fireEvent.click(await screen.findByRole('button', { name: 'Go to artist' }));
    await waitFor(() => expect(screen.queryByTestId('np-root')).toBeNull());
    expect(nav.nowPlayingOpen).toBe(false);
    expect(nav.route).toBe('artist');
    await screen.findByTestId('artist-page');
    expect(mock.artistFindCalls).toEqual([PAPER.artist]);
  });

  it('the song playing opens its menu from Now Playing (cover, title, its Up next row) and the dock', async () => {
    await openApp();
    await player.playTracks([NEON, PAPER]);
    const menuOf = async (el: Element) => {
      await fireEvent.contextMenu(el, { clientX: 40, clientY: 40 });
      const menu = within(await screen.findByRole('dialog', { name: 'Neon Harbor' }));
      expect(menu.getByRole('button', { name: 'Play from the start' })).toBeTruthy();
      nav.closeMenu();
      await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Neon Harbor' })).toBeNull());
    };
    await menuOf(within(await screen.findByTestId('player-bar')).getByRole('button', { name: 'Open Now Playing' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Now Playing' }));
    const np = await screen.findByTestId('np-root');
    await menuOf(within(np).getByTestId('np-art'));
    await menuOf(within(np).getByRole('heading', { name: 'Neon Harbor' }));
    await menuOf(np.querySelector('li.row-edit[data-current="true"]')!);
  });

  it("the song on the wide layout's deck opens its menu on a right-click", async () => {
    setWide(true);
    await openApp();
    await player.playTracks([NEON, PAPER]);
    const deck = await waitFor(() => {
      const el = document.querySelector('.deck-now');
      expect(el).not.toBeNull();
      return el!;
    });
    await fireEvent.contextMenu(deck, { clientX: 40, clientY: 40 });
    const menu = within(await screen.findByRole('menu', { name: 'Neon Harbor' }));
    expect(menu.getByRole('menuitem', { name: 'Play from the start' })).toBeTruthy();
    nav.closeMenu();
  });

  it('on a queue entry it offers to move or remove it, not to add it to the queue a second time', async () => {
    setWide(true);
    await openApp();
    await player.playTracks([NEON, PAPER, ORBIT]);
    await go(/Queue/);
    await fireEvent.contextMenu(await waitFor(() => queueRow('Slow Orbit')()));
    const menu = await screen.findByRole('menu');
    expect(within(menu).queryByRole('menuitem', { name: 'Add to queue' })).toBeNull();
    expect(within(menu).getByRole('menuitem', { name: 'Play next' })).toBeTruthy();
    await fireEvent.click(within(menu).getByRole('menuitem', { name: 'Play next' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Neon Harbor', 'Slow Orbit', 'Paper Planes']));
    await fireEvent.contextMenu(await waitFor(() => queueRow('Paper Planes')()));
    await fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove from queue' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Neon Harbor', 'Slow Orbit']));
  });

  it('a Recently played song on Home can be taken out of the history, and Undo puts it back', async () => {
    setWide(true);
    await openApp();
    await player.playTracks([NEON, PAPER, ORBIT]);
    await listen(NEON, 31);
    await player.next();
    await listen(PAPER, 31);
    await player.next();
    await listen(ORBIT, 31);
    await go(/Home/);
    const recent = () => screen.findByRole('list', { name: 'Recently played' });
    await fireEvent.contextMenu(within(await recent()).getByRole('button', { name: /^Neon Harbor/ }));
    const menu = await screen.findByRole('menu', { name: 'Neon Harbor' });
    expect(within(menu).getByRole('menuitem', { name: 'Play now' })).toBeTruthy();
    await fireEvent.click(within(menu).getByRole('menuitem', { name: 'Remove from Recently played' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: /^Neon Harbor/ })).toBeNull());
    expect(snackbar.items.at(-1)?.message).toBe('Removed "Neon Harbor" from Recently played');
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(within(screen.getByRole('list', { name: 'Recently played' })).getByRole('button', { name: /^Neon Harbor/ })).toBeTruthy());
  });

  it('a narrow window or a touch screen keeps the sheet', async () => {
    setWide(false);
    await openApp();
    await player.playTracks([NEON, PAPER]);
    await go(/Queue/);
    await fireEvent.contextMenu(await waitFor(() => queueRow('Paper Planes')()));
    expect(await screen.findByRole('dialog', { name: 'Paper Planes' })).toBeTruthy();
    expect(screen.queryByRole('menu')).toBeNull();
  });
});

describe('the queue beside the page', () => {
  it('the deck can show and hide the queue, and the Queue page has the song that plays beside its list', async () => {
    setWide(true);
    await openApp();
    await player.playTracks([NEON, PAPER, ORBIT]);
    await waitFor(() => expect(player.shown?.track.key).toBe(NEON.key));
    // Every width query matches in this test, so the lane has its column; the deck's button hides it and shows it again.
    expect(await screen.findByTestId('queue-lane')).toBeTruthy();
    await fireEvent.click(screen.getAllByRole('button', { name: 'Hide the queue' })[0]!);
    await waitFor(() => expect(screen.queryByTestId('queue-lane')).toBeNull());
    await fireEvent.click(await screen.findByRole('button', { name: 'Show the queue' }));
    expect(await screen.findByTestId('queue-lane')).toBeTruthy();
    await go(/Queue/);
    expect(await screen.findByRole('complementary', { name: 'Now playing' })).toBeTruthy();
    expect(screen.getByText('3 songs')).toBeTruthy();
    expect(screen.getByText(/· \d+ min/)).toBeTruthy();
  });
});

describe('the songs of a pasted playlist link', () => {
  const LINK = 'https://www.youtube.com/playlist?list=PLabcdefghij123';
  async function openLink() {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    void search.run(LINK);
    nav.search(LINK);
    await screen.findByRole('button', { name: 'Play all' });
  }

  it('Play all queues every song in order, and Shuffle turns shuffle on', async () => {
    await openLink();
    await fireEvent.click(screen.getByRole('button', { name: 'Play all' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.key)).toEqual(DEMO_TRACKS.slice(0, 3).map((t) => t.key)));
    expect(player.state.shuffle).toBe(false);
    await fireEvent.click(screen.getByRole('button', { name: 'Shuffle' }));
    await waitFor(() => expect(player.state.shuffle).toBe(true));
  });

  it('a row plays the list from that song, not that song alone', async () => {
    await openLink();
    await fireEvent.click(await screen.findByRole('button', { name: new RegExp(`^${PAPER.title}`) }));
    await waitFor(() => expect(player.shown?.track.key).toBe(PAPER.key));
    expect(player.state.queue.map((e) => e.track.key)).toEqual(DEMO_TRACKS.slice(0, 3).map((t) => t.key));
  });

  it('Save as playlist stores all the songs under the chosen name', async () => {
    await openLink();
    await fireEvent.click(screen.getByRole('button', { name: 'Save as playlist' }));
    const dialog = await screen.findByRole('dialog', { name: 'Save as playlist' });
    await fireEvent.input(within(dialog).getByRole('textbox', { name: 'Name' }), { target: { value: 'From a link' } });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(library.playlists.map((p) => [p.name, p.trackCount])).toEqual([['From a link', 3]]));
  });

  it('an ordinary search has no list controls and a row plays only its song', async () => {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    void search.run('lowtide');
    nav.search('lowtide');
    const results = await screen.findByRole('list', { name: 'Results' });
    await fireEvent.click(within(results).getByRole('button', { name: new RegExp(`^${NEON.title}`) }));
    await waitFor(() => expect(player.shown?.track.key).toBe(NEON.key));
    expect(screen.queryByRole('button', { name: 'Play all' })).toBeNull();
    expect(player.state.queue.map((e) => e.track.key)).toEqual([NEON.key]);
  });
});

describe('albums', () => {
  const [, , , , GLASS, AFTER, PARADE] = DEMO_TRACKS as (typeof DEMO_TRACKS)[0][];

  async function albumsTab() {
    await go(/Library/);
    await fireEvent.click(await screen.findByRole('tab', { name: 'Albums' }));
    return within(await screen.findByRole('list', { name: 'Albums' }));
  }

  it('groups the saved songs by album, says which do not name one, and an album opens on its songs to play', async () => {
    for (const t of [NEON, GLASS!, AFTER!, PARADE!]) await mock.setLiked(t, true);
    await openApp();
    const albums = await albumsTab();
    // Two songs of one release are one album; the song without an album is counted, not shown.
    expect(albums.getAllByRole('button').map((b) => b.querySelector('.trow-title')?.textContent)).toEqual(['Glass Rooms', 'Harbor Nights']);
    expect(screen.getByRole('status').textContent).toMatch(/^2 albums · 1 saved song does not name its album yet\.$/);
    expect(screen.getByRole('button', { name: 'Look them up' })).toBeTruthy();

    await fireEvent.click(albums.getByRole('button', { name: /^Glass Rooms/ }));
    await waitFor(() => expect(nav.route).toBe('album'));
    const page = within(await screen.findByTestId('album-page'));
    expect(page.getAllByText(/Glass Rooms|Afterimage/).length).toBeGreaterThanOrEqual(2);
    expect(screen.getByRole('heading', { name: 'Glass Rooms' })).toBeTruthy();
    // Saved songs of a release can be only part of it: the whole one is a press away.
    expect(screen.getByRole('button', { name: 'Whole album' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /^Play$/ }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.key)).toEqual([GLASS!.key, AFTER!.key]));

    // Back returns to Albums.
    nav.back();
    await waitFor(() => expect(nav.route).toBe('library'));
    expect(nav.libraryTab).toBe('albums');
  });

  it("a song's menu goes to its album on YouTube Music; songs with no album, and files, have no such line", async () => {
    await openApp();
    const asked = vi.spyOn(mock, 'albumPlaylist');
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Neon Harbor' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Go to album' }));
    await waitFor(() => expect(nav.route).toBe('release'));
    // The song names its album's page: that is what is read, with the title and artist for a search if it fails.
    expect(asked).toHaveBeenCalledWith('Harbor Nights', 'Lowtide', 'MPREb_demo0');
    expect(nav.release).toMatchObject({ id: 'OLAK5uy_demo0', title: 'Harbor Nights', artist: 'Lowtide' });
    expect(await screen.findByRole('heading', { name: 'Harbor Nights' })).toBeTruthy();

    // Not found: said, and the page stays.
    mock.albumPlaylist = async () => null;
    await fireEvent.click(await screen.findByRole('button', { name: /^Home/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Paper Planes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Go to album' }));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toBe('YouTube Music has no album called “Paper Weather” by Alma Vey.'));
    expect(nav.route).toBe('home');

    // A song that names no album has no line for it.
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    const PARADE = DEMO_TRACKS[6]!;
    expect(PARADE.album).toBeUndefined();
    openTrackMenu(PARADE);
    await screen.findByRole('dialog', { name: 'Low Light Parade' });
    expect(screen.queryByRole('button', { name: 'Go to album' })).toBeNull();
    nav.closeMenu();
    openTrackMenu({ key: 'file:C:\\Music\\a.flac', title: 'A file', artist: 'Me', durationMs: null, thumbnail: null, album: { title: 'Tags' } });
    await screen.findByRole('dialog', { name: 'A file' });
    expect(screen.queryByRole('button', { name: 'Go to album' })).toBeNull();
  });

  it('an album whose songs are all unliked says it is gone', async () => {
    await mock.setLiked(NEON, true);
    await openApp();
    await fireEvent.click((await albumsTab()).getByRole('button', { name: /^Harbor Nights/ }));
    await screen.findByTestId('album-page');
    await mock.setLiked(NEON, false);
    expect(await screen.findByText('This album is no longer in your library')).toBeTruthy();
  });

  it('shows the albums on this device beside the saved ones, filters them and keeps the chosen order', async () => {
    await mock.setLiked(NEON, true);
    await mock.localAddFolder();
    await openApp();
    const albums = await albumsTab();
    await waitFor(() => expect(albums.getAllByRole('button')).toHaveLength(2));
    expect(albums.getByRole('button', { name: /^Tidal Lines/ }).textContent).toContain('Lowtide');

    await fireEvent.click(screen.getByRole('button', { name: 'On this device' }));
    await waitFor(() => expect(within(screen.getByRole('list', { name: 'Albums' })).getAllByRole('button')).toHaveLength(1));
    expect(screen.getByRole('list', { name: 'Albums' }).textContent).toContain('Tidal Lines');
    await fireEvent.click(screen.getByRole('button', { name: 'All' }));

    await fireEvent.click(screen.getByRole('combobox', { name: 'Sort albums' }));
    await fireEvent.click(screen.getByRole('option', { name: 'Title' }));
    await waitFor(() =>
      expect([...screen.getByRole('list', { name: 'Albums' }).querySelectorAll('.trow-title')].map((e) => e.textContent)).toEqual(['Harbor Nights', 'Tidal Lines']),
    );
    expect(localStorage.getItem('pyxee.albumSort')).toBe('title');

    await fireEvent.input(screen.getByRole('searchbox', { name: 'Search your albums' }), { target: { value: 'tidal' } });
    await waitFor(() => expect(within(screen.getByRole('list', { name: 'Albums' })).getAllByRole('button')).toHaveLength(1));
    localStorage.removeItem('pyxee.albumSort');
  });
});

describe('selecting several songs', () => {
  const bar = () => screen.findByRole('toolbar', { name: 'Selected songs' });
  const rowIn = (list: HTMLElement, title: string) => within(list).getByRole('button', { name: new RegExp(`^${title}`) });

  it('Ctrl and a click picks songs of Liked songs, Shift takes in a run, and the bar queues them in the order of the list', async () => {
    for (const t of [ORBIT, PAPER, NEON]) await mock.setLiked(t, true);
    await openApp();
    await go(/Library/);
    const liked = await screen.findByRole('list', { name: 'Liked songs' });
    // Newest like first: Neon Harbor, Paper Planes, Slow Orbit.
    await fireEvent.click(rowIn(liked, 'Slow Orbit'), { ctrlKey: true });
    expect(within(await bar()).getByRole('status').textContent).toBe('1 selected');
    expect(rowIn(liked, 'Slow Orbit').getAttribute('aria-pressed')).toBe('true');
    // While a selection is going, a plain click picks instead of playing.
    await fireEvent.click(rowIn(liked, 'Neon Harbor'));
    expect(player.state.current).toBeNull();
    expect(within(await bar()).getByRole('status').textContent).toBe('2 selected');
    // Shift takes in the run from the last one picked (Neon Harbor) to Paper Planes.
    await fireEvent.click(rowIn(liked, 'Paper Planes'), { shiftKey: true });
    expect(within(await bar()).getByRole('status').textContent).toBe('3 selected');
    expect(within(await bar()).queryByRole('button', { name: 'Select all' })).toBeNull();
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Add to queue' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Neon Harbor', 'Paper Planes', 'Slow Orbit']));
    expect(snackbar.items.at(-1)?.message).toBe('Added 3 songs to the queue');
    // Done: the selection is over and a click plays again.
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: 'Selected songs' })).toBeNull());
    expect(rowIn(liked, 'Slow Orbit').getAttribute('aria-pressed')).toBeNull();
  });

  it('Select in the song menu starts one, Select all takes the list, Add to playlist adds them all, and Escape ends it', async () => {
    for (const t of [ORBIT, PAPER, NEON]) await mock.setLiked(t, true);
    const id = await mock.playlistCreate('Keep', []);
    await openApp();
    await go(/Library/);
    const liked = await screen.findByRole('list', { name: 'Liked songs' });
    await fireEvent.click(within(liked).getByRole('button', { name: 'More options for Paper Planes' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Select' }));
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Select all' }));
    expect(within(await bar()).getByRole('status').textContent).toBe('3 selected');
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Add to playlist' }));
    const picker = await screen.findByRole('dialog', { name: 'Add 3 songs to a playlist' });
    await fireEvent.click(within(picker).getByRole('button', { name: /^Keep/ }));
    await waitFor(async () => expect((await mock.playlistGet(id)).entries.map((e) => e.track.title)).toEqual(['Neon Harbor', 'Paper Planes', 'Slow Orbit']));
    expect(snackbar.items.at(-1)?.message).toBe('Added 3 songs to Keep');
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: 'Selected songs' })).toBeNull());

    await fireEvent.click(rowIn(liked, 'Neon Harbor'), { metaKey: true });
    await bar();
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: 'Selected songs' })).toBeNull());
  });

  it('in a playlist the picked songs are removed together, and one Undo puts each back in its place', async () => {
    const id = await mock.playlistCreate('Mix', [NEON, PAPER, ORBIT, DEMO_TRACKS[3]!]);
    await openApp();
    nav.openPlaylist(id);
    const songsIn = await screen.findByRole('list', { name: 'Songs in Mix' });
    const titles = async () => (await mock.playlistGet(id)).entries.map((e) => e.track.title);
    await fireEvent.click(rowIn(songsIn, 'Neon Harbor'), { ctrlKey: true });
    await fireEvent.click(rowIn(songsIn, 'Slow Orbit'));
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Remove from playlist' }));
    await waitFor(async () => expect(await titles()).toEqual(['Paper Planes', 'Golden Hour Static']));
    expect(snackbar.items.at(-1)?.message).toBe('Removed 2 songs');
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(async () => expect(await titles()).toEqual(['Neon Harbor', 'Paper Planes', 'Slow Orbit', 'Golden Hour Static']));
  });

  it('Like likes every picked song, and Undo unlikes only those it liked', async () => {
    await mock.setLiked(PAPER, true);
    await openApp();
    nav.openRelease({ id: 'OLAK5uy_demo0', title: 'Harbor Nights', subtitle: 'Album', thumbnail: null, artist: 'Lowtide' });
    const songsOn = await screen.findByRole('list', { name: /^Songs on/ });
    const first = within(songsOn).getAllByRole('button').find((b) => b.classList.contains('trow-main'))!;
    await fireEvent.click(first, { ctrlKey: true });
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Select all' }));
    const n = within(songsOn).getAllByRole('listitem').length;
    await fireEvent.click(within(await bar()).getByRole('button', { name: 'Like' }));
    await waitFor(() => expect(library.snapshot.likedKeys.length).toBeGreaterThanOrEqual(n));
    const message = snackbar.items.at(-1)!.message;
    expect(message).toMatch(/^Liked \d+ songs?$/);
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(library.snapshot.likedKeys).toEqual([PAPER.key]));
  });
});
