import { beforeEach, describe, expect, it, vi } from 'vitest';
import { choose, chosen } from './test-select';
import { goToArtist } from '$lib/actions';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { DEMO_TRACKS, MockBackend } from '$lib/mock';
import { nav } from '$lib/nav.svelte';
import { prefs } from '$lib/prefs.svelte';
import { player, EMPTY_STATE } from '$lib/player.svelte';
import { snackbar } from '$lib/snackbar.svelte';
import { search } from '$lib/search.svelte';
import { library } from '$lib/library.svelte';
import { explore } from '$lib/explore.svelte';
import { about } from '$lib/about.svelte';
import { theme } from '$lib/theme.svelte';
import { BUILTIN_THEMES } from '$lib/themes';

let mock: MockBackend;
vi.mock('$lib/backend', async (orig) => ({
  ...(await orig<typeof import('$lib/backend')>()),
  createBackend: async () => mock,
}));

import App from './App.svelte';

function setWide(wide: boolean) {
  window.matchMedia = ((q: string) => ({
    matches: wide && q.includes('min-width'), media: q,
    addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null,
  })) as typeof window.matchMedia;
}

beforeEach(() => {
  mock = new MockBackend();
  mock.searchLatencyMs = 0;
  search.query = '';
  search.filter = 'all';
  search.status = 'idle';
  search.items = [];
  search.error = null;
  search.suggestions = [];
  player.state = EMPTY_STATE;
  player.ready = false;
  player.catalog = null;
  library.ready = false;
  nav.route = 'home';
  nav.artist = null;
  nav.release = null;
  nav.nowPlayingOpen = false;
  nav.menuTrack = null;
  nav.themeSheetOpen = false;
  nav.themeEditorOpen = false;
  nav.tab = 'upnext';
  theme.preview = null;
  theme.settings = { followSystem: true, themeId: 'dark', lightId: 'light', darkId: 'dark', dynamicColor: false, dynamicMode: 'several', custom: [] };
  theme.systemDark = true;
  for (const s of [...snackbar.items]) snackbar.dismiss(s.id);
  setWide(false);
});

async function openApp() {
  render(App);
  // The stores are singletons: wait until THIS app instance is connected to THIS backend.
  await waitFor(() => expect(player.ready && library.ready).toBe(true));
  await screen.findByText(DEMO_TRACKS[0]!.title);
}

describe('App shell', () => {
  it('shows skeletons first, then the demo tracks, and no player bar before anything plays', async () => {
    render(App);
    expect(screen.getByLabelText('Loading')).toBeTruthy();
    await screen.findByText(DEMO_TRACKS[0]!.title);
    expect(screen.queryByTestId('player-bar')).toBeNull();
  });

  it('the island moves with its arrow keys, says where it went and remembers it; scrolling down hides it until scrolling up', async () => {
    prefs.setIslandAnchor('bottom');
    await openApp();
    const island = screen.getByRole('navigation', { name: 'Main' });
    const grip = within(island).getByRole('button', { name: /Move navigation, now at the bottom\./ });
    await fireEvent.keyDown(grip, { key: 'ArrowLeft' });
    expect(island.getAttribute('data-anchor')).toBe('bottom-start');
    expect(localStorage.getItem('pyxee.islandAnchor')).toBe('bottom-start');
    expect(island.textContent).toContain('Navigation moved to the bottom left');
    await fireEvent.keyDown(grip, { key: 'ArrowUp' });
    expect(island.getAttribute('data-anchor')).toBe('start');
    expect(island.getAttribute('data-orientation')).toBe('column');
    await fireEvent.keyDown(grip, { key: 'ArrowUp' }); // nowhere further up
    expect(island.getAttribute('data-anchor')).toBe('start');
    // The page's list scrolls down: the island goes; back up a little: it returns.
    const list = screen.getByTestId('page-scroll');
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 3000 });
    Object.defineProperty(list, 'clientHeight', { configurable: true, value: 600 });
    for (const top of [40, 120, 200]) {
      list.scrollTop = top;
      await fireEvent.scroll(list);
    }
    expect(island.hasAttribute('data-hidden')).toBe(true);
    list.scrollTop = 150;
    await fireEvent.scroll(list);
    expect(island.hasAttribute('data-hidden')).toBe(false);
    prefs.setIslandAnchor('bottom');
  });

  it('offers a direct path from the empty library to search and discovery', async () => {
    await openApp();
    const welcome = screen.getByRole('region', { name: 'Start listening' });
    await fireEvent.click(within(welcome).getByRole('button', { name: 'Search music' }));
    expect(document.activeElement).toBe(screen.getByRole('combobox', { name: 'Search' }));
    await fireEvent.click(within(welcome).getByRole('button', { name: 'Browse music' }));
    await waitFor(() => expect(nav.route).toBe('explore'));
  });

  it('uses the navigation island when narrow, with the four destinations', async () => {
    await openApp();
    const narrow = screen.getAllByRole('navigation', { name: 'Main' });
    expect(narrow).toHaveLength(1);
    expect(narrow[0]!.getAttribute('data-layout')).toBe('island');
    expect(narrow[0]!.textContent).toMatch(/Home.*Explore.*Library.*Queue/);
    // Settings lives in the top bar.
    expect(screen.getByRole('button', { name: 'Settings' })).toBeTruthy();
  });

  it('keeps desktop navigation and history available without reserving empty playback panels', async () => {
    setWide(true);
    await openApp();
    const rail = screen.getByRole('navigation', { name: 'Main' });
    expect(rail.getAttribute('data-layout')).toBe('rail');
    expect(rail.textContent).toMatch(/Pyxee.*Home.*Explore.*Library.*Queue.*Collection.*Liked songs.*Recently played.*On this device.*Playlists.*Create playlist.*Offline songs.*Settings.*About/);
    const collection = within(rail).getByRole('group', { name: 'Your collection' });
    expect(within(collection).getByRole('button', { name: /^Liked songs/ })).toBeTruthy();
    expect(within(collection).queryByRole('button', { name: 'Create playlist' })).toBeNull();
    expect(rail.querySelector('[aria-current="page"]')?.textContent).toContain('Home');
    expect(within(rail).getByRole('group', { name: 'Your playlists' })).toBeTruthy();
    expect(within(rail).getByRole('button', { name: 'Create a new playlist' })).toBeTruthy();
    const top = screen.getByRole('banner');
    expect(within(top).getByRole('combobox', { name: 'Search' })).toBeTruthy();
    expect(within(top).queryByRole('button', { name: 'Settings' })).toBeNull();
    expect(screen.getAllByRole('navigation', { name: 'Main' })).toHaveLength(1);
    expect(screen.queryByRole('region', { name: 'Player' })).toBeNull();
    expect(screen.queryByRole('complementary', { name: 'Up next' })).toBeNull();
    // Back and Forward walk the pages that were opened, the library's shelves included.
    const back = within(top).getByRole('button', { name: 'Back' }) as HTMLButtonElement;
    const forward = within(top).getByRole('button', { name: 'Forward' }) as HTMLButtonElement;
    await fireEvent.click(within(rail).getByRole('button', { name: 'Explore' }));
    await fireEvent.click(within(rail).getByRole('button', { name: /^Recently played/ }));
    await waitFor(() => expect(nav.route).toBe('library'));
    expect(nav.libraryTab).toBe('history');
    expect(back.disabled).toBe(false);
    await fireEvent.click(back);
    await waitFor(() => expect(nav.route).toBe('explore'));
    expect(forward.disabled).toBe(false);
    await fireEvent.keyDown(window, { key: 'ArrowLeft', altKey: true });
    await waitFor(() => expect(nav.route).toBe('home'));
    await fireEvent.click(forward);
    await waitFor(() => expect(nav.route).toBe('explore'));
    await fireEvent.mouseUp(window, { button: 4 });
    await waitFor(() => expect(nav.route).toBe('library'));
    expect(nav.libraryTab).toBe('history');
    expect(forward.disabled).toBe(true);
    // Settings and About sit at the foot of the sidebar and open their sheets.
    await fireEvent.click(within(rail).getByRole('button', { name: 'About' }));
    expect(await screen.findByRole('dialog', { name: 'About Pyxee' })).toBeTruthy();
    nav.aboutOpen = false;
    await fireEvent.click(within(rail).getByRole('button', { name: 'Settings' }));
    expect(nav.themeSheetOpen).toBe(true);
  });

  it('the wide layout shows what plays on the deck (transport, seek) and Up next in the lane, with a way to play from it', async () => {
    setWide(true);
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: /^Neon Harbor/ }));
    const deck = await screen.findByTestId('player-bar');
    expect(screen.getByRole('region', { name: 'Player' })).toBe(deck);
    expect(within(deck).getByRole('button', { name: 'Previous' })).toBeTruthy();
    expect(within(deck).getByRole('slider', { name: 'Seek' })).toBeTruthy();
    const lane = await screen.findByTestId('queue-lane');
    expect(within(lane).getByRole('tab', { name: 'Up next queue' }).getAttribute('aria-selected')).toBe('true');
    await fireEvent.click(within(within(lane).getByRole('list', { name: 'Playing and up next' })).getByRole('button', { name: /^Paper Planes/ }));
    await waitFor(() => expect(player.shown?.track.title).toBe('Paper Planes'));
    await fireEvent.click(within(lane).getByRole('button', { name: 'Open queue' }));
    expect(nav.route).toBe('queue');
  });

  it('moves from the desktop shortcut to focused lyrics without replacing playback', async () => {
    setWide(true);
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: /^Neon Harbor/ }));
    const shortcut = await screen.findByRole('button', { name: 'Open lyrics in Now Playing' });
    const track = player.shown?.track.key;
    await fireEvent.click(shortcut);
    const np = await screen.findByTestId('np-root');
    const focus = await within(np).findByRole('button', { name: 'Focus lyrics' });
    expect(within(np).queryByRole('button', { name: 'Open queue' })).toBeNull();
    await fireEvent.click(focus);
    expect(np.hasAttribute('data-lyric-focus')).toBe(true);
    expect(within(np).queryByRole('button', { name: 'Open queue' })).toBeNull();
    expect(focus.getAttribute('aria-pressed')).toBe('true');
    expect(within(np).getByRole('slider', { name: 'Seek' })).toBeTruthy();
    await fireEvent.click(focus);
    expect(np.hasAttribute('data-lyric-focus')).toBe(false);
    expect(player.shown?.track.key).toBe(track);
    await fireEvent.click(within(np).getByRole('button', { name: 'Close Now Playing' }));
  });

  it('offers the full queue only on Up next and preserves playback when opening it', async () => {
    setWide(true);
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: /^Neon Harbor/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Now Playing' }));
    const panel = within(await screen.findByTestId('np-root'));
    const key = player.shown?.track.key;
    await fireEvent.click(panel.getByRole('tab', { name: 'About' }));
    expect(panel.queryByRole('button', { name: 'Open queue' })).toBeNull();
    await fireEvent.click(panel.getByRole('tab', { name: 'Up next' }));
    await fireEvent.click(panel.getByRole('button', { name: 'Open queue' }));
    await waitFor(() => expect(nav.route).toBe('queue'));
    expect(player.shown?.track.key).toBe(key);
  });

  it("clicking the deck's empty space opens the queue, and its buttons keep their own jobs", async () => {
    setWide(true);
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: /^Neon Harbor/ }));
    const deck = await screen.findByTestId('player-bar');
    await fireEvent.click(within(deck).getByRole('button', { name: 'Next' }));
    expect(nav.route).not.toBe('queue');
    await fireEvent.click(deck);
    expect(nav.route).toBe('queue');
  });

  it('in a window too narrow for the lane the queue is a drawer: Escape (wherever the focus is) and a click outside close it', async () => {
    // 900 px is wide enough for the tabs and the deck, 1440 px (the lane's column) is not reached.
    window.matchMedia = ((q: string) => ({
      matches: q.includes('900px'), media: q,
      addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null,
    })) as typeof window.matchMedia;
    await openApp();
    await fireEvent.click(await screen.findByRole('button', { name: /^Neon Harbor/ }));
    const deck = await screen.findByTestId('player-bar');
    await fireEvent.click(within(deck).getByRole('button', { name: 'Show the queue' }));
    const drawer = await screen.findByTestId('queue-lane');
    expect(drawer.hasAttribute('data-drawer')).toBe(true);
    // The songs after the playing one are dragged by the row itself: no grip icon, and they carry the drag hook.
    expect(within(drawer).queryByTestId('drag-handle')).toBeNull();
    expect(drawer.querySelectorAll('li[data-lane-row]').length).toBeGreaterThan(1);
    // The focus is still on the deck's button, outside the drawer: Escape closes it all the same.
    await fireEvent.keyDown(within(deck).getByRole('button', { name: 'Hide the queue' }), { key: 'Escape' });
    await waitFor(() => expect(screen.queryByTestId('queue-lane')).toBeNull());
    await fireEvent.click(within(deck).getByRole('button', { name: 'Show the queue' }));
    await screen.findByTestId('queue-lane');
    await fireEvent.click(screen.getByRole('button', { name: 'Close the queue' }));
    await waitFor(() => expect(screen.queryByTestId('queue-lane')).toBeNull());
  });

  it('marks the song that is playing in every list it appears in', async () => {
    await openApp();
    const row = await screen.findByRole('button', { name: /^Neon Harbor/ });
    expect(row.closest('li')!.getAttribute('data-current')).toBe('false');
    await fireEvent.click(row);
    await waitFor(() => expect(row.closest('li')!.getAttribute('data-current')).toBe('true'));
    const other = screen.getByRole('button', { name: /^Paper Planes/ });
    expect(other.closest('li')!.getAttribute('data-current')).toBe('false');
  });

  it('navigates between Home, Explore and Library', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Library/ }));
    expect(screen.getByRole('heading', { name: 'Library' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    expect(screen.getByRole('heading', { name: 'Explore' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Home/ }));
    expect(screen.getByRole('heading', { name: /^(Tune in|Demo songs)$/ })).toBeTruthy();
  });

  it('Explore shows shelves built from what you like and play, and no moods', async () => {
    explore.status = 'idle';
    mock.likedGet = async () => [DEMO_TRACKS[0]!];
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    expect(screen.queryByRole('heading', { name: 'Trending' })).toBeNull();
    expect(screen.queryByRole('heading', { name: 'New albums & singles' })).toBeNull();
    expect(await screen.findByRole('heading', { name: `Because you liked ${DEMO_TRACKS[0]!.title}` })).toBeTruthy();
    expect(await screen.findByRole('list', { name: `Because you liked ${DEMO_TRACKS[0]!.title}` })).toBeTruthy();
    expect(screen.queryByRole('list', { name: 'Moods' })).toBeNull();
    expect(screen.queryByText(/Start from a mood/)).toBeNull();
    // The shelf is drawn around its seed: the seed's cover starts a radio from it.
    const related = vi.spyOn(mock, 'relatedGet');
    await fireEvent.click(screen.getByRole('button', { name: `Start a radio from ${DEMO_TRACKS[0]!.title}` }));
    await waitFor(() => expect(related).toHaveBeenCalledWith(DEMO_TRACKS[0]!.key, expect.any(Number)));
    await waitFor(() => expect(player.shown?.track.key).toBe(DEMO_TRACKS[0]!.key));
    // Let the page finish its shelves, so nothing of this test's load is still running in the next one.
    await waitFor(() => expect(explore.shelves.every((x) => x.status !== 'loading')).toBe(true));
  });

  it('Explore lists genres with anime, J-Pop and K-Pop first; a genre swaps the page for its playlists and a playlist plays', async () => {
    explore.status = 'idle';
    explore.genresStatus = 'idle';
    explore.selectedGenre = null;
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    const group = await screen.findByRole('group', { name: 'Genres' });
    expect(within(group).getAllByRole('button').map((b) => b.textContent)).toEqual(['For you', 'Charts', 'Anime', 'J-Pop', 'K-Pop', 'Chill', 'Rock']);
    // One needle paints the pressed chip and moves with the choice; the chips themselves stay plain toggle buttons.
    await waitFor(() => expect(group.hasAttribute('data-needle')).toBe(true));
    await fireEvent.click(within(group).getByRole('button', { name: 'K-Pop' }));
    expect(within(group).getByRole('button', { name: 'K-Pop' }).getAttribute('aria-pressed')).toBe('true');
    expect(group.hasAttribute('data-needle')).toBe(true);
    expect(await screen.findByRole('list', { name: 'Featured playlists' })).toBeTruthy();
    expect(mock.genreCalls).toEqual(['p-kpop']);
    expect(screen.queryByRole('heading', { name: 'Trending' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Play Essentials' }));
    await waitFor(() => expect(mock.playlistCalls).toEqual(['RDdemo1']));
    await fireEvent.click(within(group).getByRole('button', { name: 'For you' }));
    await waitFor(() => expect(screen.queryByRole('list', { name: 'Featured playlists' })).toBeNull());
  });

  it('Charts show the country\'s video charts and ranked artists; a country is remembered, a rank opens the artist and Mix plays their station', async () => {
    explore.status = 'idle';
    explore.genresStatus = 'idle';
    explore.selectedGenre = null;
    explore.chartsOpen = false;
    explore.chartsCountry = null;
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    const group = await screen.findByRole('group', { name: 'Genres' });
    await fireEvent.click(within(group).getByRole('button', { name: 'Charts' }));
    expect(within(group).getByRole('button', { name: 'Charts' }).getAttribute('aria-pressed')).toBe('true');
    expect(within(group).getByRole('button', { name: 'For you' }).getAttribute('aria-pressed')).toBe('false');
    const ranks = await screen.findByRole('list', { name: 'Top artists' });
    expect(within(ranks).getAllByRole('listitem').map((li) => li.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
      '1 Number 1: Demo Artist 12.4M views',
      '2 Number 2: Other Artist 8.1M views',
    ]);
    // Only the artist the chart offers a station for has a Mix button.
    expect(within(ranks).getAllByRole('button', { name: /mix$/ }).map((b) => b.getAttribute('aria-label'))).toEqual(['Play Demo Artist mix']);
    expect(screen.getByRole('list', { name: 'Video charts' })).toBeTruthy();
    expect(mock.chartsCalls).toEqual([null]);
    const country = screen.getByRole('combobox', { name: 'Charts country' });
    expect(chosen(country)).toBe('United States');
    await choose(country, 'Japan');
    await screen.findByRole('button', { name: 'Play Top 100 Music Videos Japan' });
    expect(mock.chartsCalls).toEqual([null, 'JP']);
    expect(localStorage.getItem('pyxee.chartsCountry')).toBe('JP');
    await fireEvent.click(within(screen.getByRole('list', { name: 'Top artists' })).getByRole('button', { name: 'Play Demo Artist mix' }));
    await waitFor(() => expect(mock.stationCalls).toEqual([{ id: 'RDEMdemo1', count: 50 }]));
    await fireEvent.click(within(screen.getByRole('list', { name: 'Top artists' })).getByRole('button', { name: /Other Artist/ }));
    await waitFor(() => expect(nav.route).toBe('artist'));
    expect(mock.artistCalls).toEqual(['UC-other']);
    localStorage.removeItem('pyxee.chartsCountry');
  });

  it('charts that fail to load say why and can be asked again; a genre closes them', async () => {
    explore.status = 'idle';
    explore.genresStatus = 'idle';
    explore.selectedGenre = null;
    explore.chartsOpen = false;
    explore.chartsCountry = 'DE';
    mock.chartsFailure = { kind: 'offline', message: "You're offline." };
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    const group = await screen.findByRole('group', { name: 'Genres' });
    await fireEvent.click(within(group).getByRole('button', { name: 'Charts' }));
    expect((await screen.findByText(/Couldn't load the charts/)).textContent).toContain("You're offline.");
    expect(mock.chartsCalls).toEqual(['DE']);
    mock.chartsFailure = null;
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await screen.findByRole('list', { name: 'Top artists' });
    expect(mock.chartsCalls).toEqual(['DE', 'DE']);
    await fireEvent.click(within(group).getByRole('button', { name: 'Anime' }));
    await screen.findByRole('list', { name: 'Featured playlists' });
    expect(screen.queryByRole('list', { name: 'Top artists' })).toBeNull();
    expect(within(group).getByRole('button', { name: 'Charts' }).getAttribute('aria-pressed')).toBe('false');
    explore.chartsCountry = null;
  });

  it('a playlist that fails to open says why instead of doing nothing', async () => {
    explore.status = 'idle';
    explore.genresStatus = 'idle';
    explore.selectedGenre = null;
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /Explore/ }));
    const group = await screen.findByRole('group', { name: 'Genres' });
    await fireEvent.click(within(group).getByRole('button', { name: 'Anime' }));
    await screen.findByRole('list', { name: 'Featured playlists' });
    mock.genreFailure = { kind: 'offline', message: "You're offline." };
    await fireEvent.click(screen.getByRole('button', { name: 'Play Rising' }));
    await waitFor(() => expect(snackbar.items.map((x) => x.message).join(' ')).toContain("You're offline."));
  });

  it('searching opens the results page with the query', async () => {
    await openApp();
    const box = screen.getByRole('combobox', { name: 'Search' });
    await fireEvent.input(box, { target: { value: '  lowtide ' } });
    await fireEvent.submit(box.closest('form')!);
    expect(screen.getByRole('heading', { name: /Results for/ }).textContent).toContain('lowtide');
  });
});

describe('playing from the UI', () => {
  it('clicking a track shows it as loading, then playing only once the backend says it is audible', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Slow Orbit/ }));
    const bar = await screen.findByTestId('player-bar');
    expect(bar.textContent).toContain('Slow Orbit');
    expect(screen.getByRole('button', { name: /Loading/ })).toBeTruthy();
    mock.tick(600);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Pause' })).toBeTruthy());
  });

  it('play/pause and next work from the bar and update what is shown', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    await screen.findByTestId('player-bar');
    mock.tick(600);
    await fireEvent.click(await screen.findByRole('button', { name: 'Pause' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Play' })).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    await waitFor(() => expect(screen.getByTestId('player-bar').textContent).toContain('Paper Planes'));
  });

  it('the narrow window has Previous as well as Play and Next on its bar, and Previous goes back a song', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    const bar = await screen.findByTestId('player-bar');
    mock.tick(600);
    expect(within(bar).getByRole('button', { name: 'Next' })).toBeTruthy();
    await fireEvent.click(within(bar).getByRole('button', { name: 'Next' }));
    await waitFor(() => expect(screen.getByTestId('player-bar').textContent).toContain('Paper Planes'));
    await fireEvent.click(within(screen.getByTestId('player-bar')).getByRole('button', { name: 'Previous' }));
    await waitFor(() => expect(screen.getByTestId('player-bar').textContent).toContain('Neon Harbor'));
  });

  it('keyboard: space toggles and n skips, but typing in search does not', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    mock.tick(600);
    await fireEvent.keyDown(document.body, { key: ' ' });
    await waitFor(() => expect(player.state.transport.state).toBe('paused'));
    await fireEvent.keyDown(document.body, { key: 'n' });
    await waitFor(() => expect(player.shown?.track.title).toBe('Paper Planes'));
    const box = screen.getByRole('combobox', { name: 'Search' });
    await fireEvent.keyDown(box, { key: 'n' });
    expect(player.shown?.track.title).toBe('Paper Planes');
  });

  it('shows a failure with a retry button in the player bar', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    const id = player.state.current!;
    player.state = { ...player.state, transport: { state: 'failed', id, failure: { kind: 'offline' } }, loading: null };
    expect((await screen.findByRole('alert')).textContent).toMatch(/offline/i);
    await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  });
});

describe('row menu (in-page sheet) and snackbars', () => {
  it('Play next / Add to queue go to the backend and confirm with a snackbar', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: 'More options for Glass Rooms' }));
    const dialog = await screen.findByRole('dialog', { name: 'Glass Rooms' });
    expect(dialog).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Add to queue' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Glass Rooms']));
    expect(snackbar.items.at(-1)?.message).toBe('Glass Rooms is added to queue');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Glass Rooms' })).toBeNull());
  });

  it('Play next names the song in its notice: "<song> will play next"', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: 'More options for Glass Rooms' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Play next' }));
    expect(snackbar.items.at(-1)?.message).toBe('Glass Rooms will play next');
  });

  it('a very long title is cut short in the notice', async () => {
    await openApp();
    nav.menuTrack = { ...DEMO_TRACKS[0]!, title: 'A'.repeat(90) };
    await fireEvent.click(await screen.findByRole('button', { name: 'Play next' }));
    const message = snackbar.items.at(-1)!.message;
    expect(message.endsWith('… will play next')).toBe(true);
    expect(message.length).toBeLessThan(70);
  });

  it('asking for Play next twice puts the latest song first, right after the current one', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    mock.tick(600);
    await screen.findByRole('button', { name: 'Pause' });
    const asked = async (title: string) => {
      nav.menuTrack = DEMO_TRACKS.find((t) => t.title === title)!;
      await fireEvent.click(await screen.findByRole('button', { name: 'Play next' }));
    };
    await asked('Glass Rooms');
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toContain('Glass Rooms'));
    await asked('Slow Orbit');
    await waitFor(() => {
      const titles = player.state.queue.map((e) => e.track.title);
      const cur = titles.indexOf('Neon Harbor');
      expect(titles.slice(cur + 1, cur + 3)).toEqual(['Slow Orbit', 'Glass Rooms']);
    });
  });
});

describe('Now Playing', () => {
  async function playing() {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    mock.tick(600);
    await screen.findByRole('button', { name: 'Pause' });
  }

  it('opens from the bar, lists up next, and closes with Escape', async () => {
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    const np = await screen.findByRole('region', { name: 'Now Playing' });
    expect(np.textContent).toContain('Up next');
    expect(np.textContent).toContain('Paper Planes');
    await fireEvent.keyDown(document.body, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Now Playing' })).toBeNull());
  });

  it('removing a queued track offers Undo, and Undo puts it back', async () => {
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    const before = player.state.queue.length;
    await fireEvent.click(await screen.findByRole('button', { name: 'Remove Paper Planes from queue' }));
    await waitFor(() => expect(player.state.queue).toHaveLength(before - 1));
    const snack = snackbar.items.at(-1)!;
    expect(snack.message).toContain('Paper Planes');
    expect(snack.action?.label).toBe('Undo');
    snackbar.act(snack.id);
    await waitFor(() => expect(player.state.queue).toHaveLength(before));
  });

  it('Up next can be reordered with its buttons: Play next puts a song right after the current one', async () => {
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    const names = () => player.upNext.map((e) => e.track.title);
    const before = names();
    expect(before.length).toBeGreaterThan(2);
    const last = before[before.length - 1];
    await fireEvent.click(await screen.findByRole('button', { name: `Play ${last} next` }));
    await waitFor(() => expect(names()[0]).toBe(last));
    expect(names().slice(1)).toEqual(before.slice(0, -1));
    // The first row has nothing above it to move to.
    expect(screen.getByRole('button', { name: `Move ${last} up` }).hasAttribute('disabled')).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: `Move ${last} down` }));
    await waitFor(() => expect(names()[1]).toBe(last));
  });

  it('tabs switch panels: Lyrics shows the lyrics, Up next the queue', async () => {
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    await fireEvent.click(await screen.findByRole('tab', { name: 'Lyrics' }));
    expect(within(screen.getByRole('tabpanel')).getByRole('region', { name: 'Lyrics' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('tab', { name: 'Up next' }));
    expect(screen.getByRole('tabpanel').textContent).toContain('Paper Planes');
  });

  it('About tells about the artist of the song, in place of Related, and goes to their page', async () => {
    about.reset();
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    expect(screen.queryByRole('tab', { name: 'Related' })).toBeNull();
    await fireEvent.click(await screen.findByRole('tab', { name: 'About' }));
    const panel = screen.getByRole('tabpanel');
    expect(within(panel).getByTestId('artist-about').textContent).toContain(player.shown!.track.artist);
    expect(await within(panel).findByText('A demo artist.', { exact: false }, { timeout: 3000 })).toBeTruthy();
    await fireEvent.click(within(panel).getByRole('button', { name: /^Go to / }));
    await waitFor(() => expect(nav.route).toBe('artist'));
    await waitFor(() => expect(nav.nowPlayingOpen).toBe(false));
  });

  it('shuffle and repeat buttons reflect and change state', async () => {
    await playing();
    await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
    const shuffle = await screen.findByRole('button', { name: 'Shuffle' });
    expect(shuffle.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(shuffle);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Shuffle' }).getAttribute('aria-pressed')).toBe('true'));
    await fireEvent.click(screen.getByRole('button', { name: 'Repeat: off' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Repeat: all' })).toBeTruthy());
  });
});

describe('appearance', () => {
  async function openAppearance() {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    return screen.findByRole('group', { name: 'Theme' });
  }

  it('switching to Frost (light) and Ink (dark) sets the theme on the document', async () => {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Frost' }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe('light'));
    await fireEvent.click(screen.getByRole('button', { name: 'Ink' }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe('dark'));
  });

  it('offers Ink, Frost and the other themes, and applies the one picked', async () => {
    const group = await openAppearance();
    for (const name of ['Studio', 'Daylight', 'Ink', 'Frost', 'OLED black', 'Deep blue', 'Graphite and gold']) expect(within(group).getByRole('button', { name })).toBeTruthy();
    await fireEvent.click(within(group).getByRole('button', { name: 'OLED black' }));
    await waitFor(() => expect(document.documentElement.dataset.themeId).toBe('oled'));
    expect(document.documentElement.style.getPropertyValue('--t-accent')).toBe('#ff5c6a');
    expect(within(group).getByRole('button', { name: 'OLED black' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('tells the native window which theme to follow (a fixed one, or the system again)', async () => {
    const group = await openAppearance();
    await fireEvent.click(within(group).getByRole('button', { name: 'Deep blue' }));
    await waitFor(() => expect(mock.windowTheme).toBe('dark'));
    await fireEvent.click(within(group).getByRole('button', { name: 'Sky' }));
    await waitFor(() => expect(mock.windowTheme).toBe('light'));
    await fireEvent.click(screen.getByRole('checkbox', { name: /Match system/ }));
    await waitFor(() => expect(mock.windowTheme).toBeNull());
  });

  it('with Color from album art on, the theme list still works and sets whether the cover colours sit on light or dark', async () => {
    const group = await openAppearance();
    await fireEvent.click(screen.getByRole('checkbox', { name: /Color from album art/ }));
    await waitFor(() => expect(theme.settings.dynamicColor).toBe(true));
    const picker = group.closest('.theme-picker') as (HTMLElement & { inert?: boolean }) | null;
    expect(picker).not.toBeNull();
    expect(picker!.inert === true || picker!.hasAttribute('inert')).toBe(false); // not switched off
    expect(screen.getByTestId('theme-picker-note')).toBeTruthy();
    await fireEvent.click(within(group).getByRole('button', { name: 'Frost' }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe('light'));
    expect(theme.settings.dynamicColor).toBe(true);
    await fireEvent.click(within(group).getByRole('button', { name: 'Ink' }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe('dark'));
    expect(theme.settings.dynamicColor).toBe(true);
  });

  it('while matching the system, one theme is used for light and another for dark', async () => {
    await openAppearance();
    await choose(screen.getByRole('combobox', { name: 'Dark theme' }), 'Graphite and gold');
    await waitFor(() => expect(theme.settings.darkId).toBe('graphitegold'));
  });

  it('customizing: edits show live, Cancel throws them away, Save keeps them as a new theme', async () => {
    await openAppearance();
    await fireEvent.click(screen.getByRole('button', { name: 'Customize…' }));
    const editor = await screen.findByRole('dialog', { name: 'Customize theme' });
    const accent = within(editor).getByRole('textbox', { name: 'Accent hex' });
    await fireEvent.input(accent, { target: { value: '#00ff88' } });
    await waitFor(() => expect(document.documentElement.style.getPropertyValue('--t-accent')).toBe('#00ff88'));
    await fireEvent.click(within(editor).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(document.documentElement.style.getPropertyValue('--t-accent')).not.toBe('#00ff88'));
    expect(theme.settings.custom).toHaveLength(0);

    await fireEvent.click(screen.getByRole('button', { name: 'Customize…' }));
    const again = await screen.findByRole('dialog', { name: 'Customize theme' });
    await fireEvent.input(within(again).getByRole('textbox', { name: 'Theme name' }), { target: { value: 'Neon' } });
    await fireEvent.input(within(again).getByRole('textbox', { name: 'Accent hex' }), { target: { value: '#00ff88' } });
    await fireEvent.click(within(again).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(theme.settings.custom.map((t) => t.name)).toEqual(['Neon']));
    expect(theme.active.name).toBe('Neon');
    expect(document.documentElement.style.getPropertyValue('--t-accent')).toBe('#00ff88');
    expect(within(screen.getByRole('group', { name: 'Theme' })).getByRole('button', { name: 'Neon' })).toBeTruthy();
  });

  it('warns when the colours chosen are hard to read', async () => {
    await openAppearance();
    await fireEvent.click(screen.getByRole('button', { name: 'Customize…' }));
    const editor = await screen.findByRole('dialog', { name: 'Customize theme' });
    await fireEvent.input(within(editor).getByRole('textbox', { name: 'Text hex' }), { target: { value: '#101010' } });
    expect((await within(editor).findByRole('status', { name: 'Readability' })).textContent).toContain('Text on background');
  });

  it('a theme can be exported and imported again', async () => {
    const copied: string[] = [];
    Object.assign(navigator, { clipboard: { writeText: async (t: string) => void copied.push(t) } });
    await openAppearance();
    await fireEvent.click(screen.getByRole('button', { name: 'Customize…' }));
    const editor = await screen.findByRole('dialog', { name: 'Customize theme' });
    await fireEvent.input(within(editor).getByRole('textbox', { name: 'Theme name' }), { target: { value: 'Shared' } });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Export' }));
    await waitFor(() => expect(copied).toHaveLength(1));
    await fireEvent.input(within(editor).getByRole('textbox', { name: 'Theme name' }), { target: { value: 'Changed' } });
    await fireEvent.input(within(editor).getByRole('textbox', { name: 'Theme text' }), { target: { value: copied[0]! } });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Import' }));
    await waitFor(() => expect((within(editor).getByRole('textbox', { name: 'Theme name' }) as HTMLInputElement).value).toBe('Shared'));
    await fireEvent.input(within(editor).getByRole('textbox', { name: 'Theme text' }), { target: { value: 'garbage' } });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Import' }));
    expect((await within(editor).findByRole('alert')).textContent).toContain("isn't theme text");
  });

  it('a saved theme can be deleted', async () => {
    theme.saveCustom({ id: '', name: 'Temp', scheme: 'dark', colors: { ...BUILTIN_THEMES[0]!.colors } });
    theme.select(theme.settings.custom[0]!.id);
    await openAppearance();
    await fireEvent.click(screen.getByRole('button', { name: 'Customize…' }));
    const editor = await screen.findByRole('dialog', { name: 'Customize theme' });
    await fireEvent.click(within(editor).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(theme.settings.custom).toHaveLength(0));
    expect(theme.active.id).toBe('dark');
  });
});

describe('search', () => {
  async function typeAndSubmit(text: string) {
    const box = screen.getByRole('combobox', { name: 'Search' });
    await fireEvent.input(box, { target: { value: text } });
    await fireEvent.submit(box.closest('form')!);
  }

  it('shows skeletons, then results with artist and duration, and clicking plays the song', async () => {
    mock.searchLatencyMs = 40;
    await openApp();
    await typeAndSubmit('lowtide');
    expect(screen.getByRole('heading', { name: /Results for/ }).textContent).toContain('lowtide');
    expect(screen.getByLabelText('Loading')).toBeTruthy();
    const row = await screen.findByRole('button', { name: /^Neon Harbor/ });
    expect(row.textContent).toContain('Lowtide');
    expect(row.textContent).toContain('0:38');
    await fireEvent.click(row);
    await waitFor(() => expect(player.shown?.track.title).toBe('Neon Harbor'));
    expect(player.state.queue).toHaveLength(1);
  });

  it('suggestions appear while typing and picking one searches for it', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await openApp();
      const box = screen.getByRole('combobox', { name: 'Search' });
      await fireEvent.input(box, { target: { value: 'lowt' } });
      await vi.advanceTimersByTimeAsync(200);
      const options = await screen.findAllByRole('option');
      expect(options.map((o) => o.textContent?.trim())).toContain('Lowtide');
      await fireEvent.keyDown(box, { key: 'ArrowDown' });
      await fireEvent.submit(box.closest('form')!);
      await waitFor(() => expect(search.query).toBe(options[0]!.textContent!.trim()));
    } finally {
      vi.useRealTimers();
    }
  });

  it('the row menu offers Play next, Add to queue, Like, Add to playlist and Go to artist', async () => {
    await openApp();
    await typeAndSubmit('harbor');
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Neon Harbor' }));
    const dialog = await screen.findByRole('dialog', { name: 'Neon Harbor' });
    expect((screen.getByRole('button', { name: 'Add to playlist' }) as HTMLButtonElement).disabled).toBe(false);
    expect(dialog.textContent).toContain('Like');
    expect(dialog.textContent).toContain('Go to artist');
    await fireEvent.click(screen.getByRole('button', { name: 'Play next' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.title)).toEqual(['Neon Harbor']));
  });

  it('marks the words of the query in the titles, and the top result can start a radio', async () => {
    await openApp();
    await typeAndSubmit('harbor');
    const row = await screen.findByRole('button', { name: /^Neon Harbor/ });
    expect([...row.querySelectorAll('mark.hit')].map((m) => m.textContent)).toEqual(['Harbor']);
    const top = screen.getByRole('region', { name: 'Top result' });
    const related = vi.spyOn(mock, 'relatedGet');
    const title = top.querySelector('.top-title')!.textContent!;
    await fireEvent.click(within(top).getByRole('button', { name: `Start a radio from ${title}` }));
    await waitFor(() => expect(related).toHaveBeenCalled());
  });

  async function goToLowtide() {
    await openApp();
    await typeAndSubmit('harbor');
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Neon Harbor' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Go to artist' }));
  }

  it('Go to artist opens the artist\'s page, found by name', async () => {
    await goToLowtide();
    await screen.findByTestId('artist-page');
    expect(mock.artistFindCalls).toEqual(['Lowtide']);
    expect(mock.artistCalls).toEqual(['UC-demo']);
    expect(nav.route).toBe('artist');
    expect(screen.getByRole('heading', { name: 'Demo Artist' })).toBeTruthy();
    expect(screen.getByText('1.2M monthly audience')).toBeTruthy();
    // Top songs are a ranking, numbered like Home's On repeat; a rank plays from that song.
    const chart = screen.getByRole('list', { name: 'Top songs by Demo Artist' });
    expect(within(chart).getAllByRole('listitem').map((li) => li.querySelector('.chart-rank')?.textContent)).toEqual(['01', '02', '03']);
    expect(within(chart).getByRole('button', { name: `Play ${DEMO_TRACKS[1]!.title}` })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Open First Album' })).toBeTruthy();
    expect(screen.getByTestId('artist-about').textContent).toContain('A demo artist.');
    // The picture (whole, never cropped) sits beside the About text, at the top of the page.
    const intro = screen.getByRole('region', { name: 'About Demo Artist' });
    expect(within(intro).getByTestId('artist-banner').querySelectorAll('img').length).toBe(1);
    expect(within(intro).getByTestId('artist-about')).toBeTruthy();
  });

  it('a picture the image service refuses leaves no empty box: the About text stays', async () => {
    await goToLowtide();
    await screen.findByTestId('artist-page');
    await fireEvent.error(screen.getByTestId('artist-banner').querySelector('img')!);
    await waitFor(() => expect(screen.queryByTestId('artist-banner')).toBeNull());
    expect(screen.getByTestId('artist-about').textContent).toContain('A demo artist.');
  });

  it('an artist with no About text has their top songs beside the picture, not an empty space', async () => {
    mock.artistPage.about = null;
    await goToLowtide();
    await screen.findByTestId('artist-page');
    const intro = screen.getByRole('region', { name: 'Demo Artist' });
    expect(within(intro).getByTestId('artist-banner')).toBeTruthy();
    expect(within(intro).getByRole('list', { name: 'Top songs by Demo Artist' })).toBeTruthy();
    expect(screen.getAllByRole('list', { name: 'Top songs by Demo Artist' }).length).toBe(1);
    expect(screen.queryByTestId('artist-about')).toBeNull();
  });

  it('Play on an artist page plays their top songs', async () => {
    await goToLowtide();
    await screen.findByTestId('artist-page');
    await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => expect(player.state.queue.map((e) => e.track.key)).toEqual(DEMO_TRACKS.slice(0, 3).map((t) => t.key)));
  });

  it('Mix plays the artist\'s own station', async () => {
    await goToLowtide();
    await screen.findByTestId('artist-page');
    await fireEvent.click(screen.getByRole('button', { name: 'Mix' }));
    await waitFor(() => expect(mock.stationCalls).toEqual([{ id: 'RDEMdemo1', count: 50 }]));
    await waitFor(() => expect(player.state.queue.length).toBe(Math.min(50, DEMO_TRACKS.length)));
    expect(mock.relatedCalls).toEqual([]);
  });

  it('Mix falls back to a radio from the first top song when the station cannot be had, or there is none', async () => {
    mock.stationFailure = { kind: 'offline', message: "You're offline." };
    await goToLowtide();
    await screen.findByTestId('artist-page');
    await fireEvent.click(screen.getByRole('button', { name: 'Mix' }));
    await waitFor(() => expect(mock.relatedCalls).toEqual([DEMO_TRACKS[0]!.key]));
    expect(player.shown?.track.key).toBe(DEMO_TRACKS[0]!.key);
  });

  it('a release\'s Radio plays YouTube Music\'s radio of it', async () => {
    await goToLowtide();
    await fireEvent.click(await screen.findByRole('button', { name: 'Open First Album' }));
    await screen.findByTestId('release-page');
    await fireEvent.click(screen.getByRole('button', { name: 'Radio' }));
    await waitFor(() => expect(mock.stationCalls).toEqual([{ id: 'OLAK5uy_demo', count: 50 }]));
    mock.stationFailure = { kind: 'rateLimited', message: 'Wait a little.' };
    mock.relatedFailure = { kind: 'rateLimited', message: 'Wait a little.' };
    await fireEvent.click(screen.getByRole('button', { name: 'Radio' }));
    // No station: the release's first song plays with similar songs behind it, and the failed lookup says so.
    await waitFor(() => expect(mock.relatedCalls).toHaveLength(1));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toMatch(/Playing just this song/));
  });

  it('an album tile opens a page with its songs, which play from the one clicked', async () => {
    await goToLowtide();
    await fireEvent.click(await screen.findByRole('button', { name: 'Open First Album' }));
    await screen.findByTestId('release-page');
    expect(nav.route).toBe('release');
    expect(mock.playlistCalls).toEqual(['OLAK5uy_demo']);
    expect(screen.getByRole('heading', { name: 'First Album' })).toBeTruthy();
    expect(screen.getByRole('list', { name: 'Songs on First Album' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => expect(player.state.queue).toHaveLength(3));
  });

  it('a name with no artist on YouTube Music falls back to the artists a search finds for it, not to songs', async () => {
    mock.artistFound = null;
    await goToLowtide();
    await waitFor(() => expect(search.query).toBe('Lowtide'));
    expect(search.filter).toBe('artists');
    expect(nav.route).toBe('search');
    expect(mock.artistCalls).toEqual([]);
  });

  it('a similar artist opens by its id, with no lookup', async () => {
    await goToLowtide();
    await fireEvent.click(await screen.findByRole('button', { name: 'Open Other Artist' }));
    await waitFor(() => expect(mock.artistCalls).toEqual(['UC-demo', 'UC-other']));
    expect(mock.artistFindCalls).toEqual(['Lowtide']);
  });

  it('a failed artist page says so, can be retried, and can fall back to the search', async () => {
    mock.artistFailure = { kind: 'offline', message: 'You are offline' };
    await goToLowtide();
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('You are offline');
    mock.artistFailure = null;
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await screen.findByTestId('artist-page');
  });

  it('a failed artist page can search for the artist instead', async () => {
    mock.artistFailure = { kind: 'offline', message: 'You are offline' };
    await goToLowtide();
    await fireEvent.click(await screen.findByRole('button', { name: 'Search for the artist instead' }));
    await waitFor(() => expect(search.query).toBe('Lowtide'));
    expect(search.filter).toBe('artists');
  });

  it('Go to artist on a credit of several artists shows the artists found, and one opens its own page by its id', async () => {
    await openApp();
    await goToArtist('Lowtide & Marlow');
    expect(search.query).toBe('Lowtide & Marlow');
    expect(search.filter).toBe('artists');
    expect(nav.route).toBe('search');
    // No lookup of the whole credit as if it were one name.
    expect(mock.artistFindCalls).toEqual([]);
    const faces = await screen.findByRole('list', { name: 'Artists' });
    expect(within(faces).getAllByRole('button').map((b) => b.getAttribute('aria-label'))).toEqual(['Open Lowtide', 'Open Marlow']);
    await fireEvent.click(within(faces).getByRole('button', { name: 'Open Marlow' }));
    await screen.findByTestId('artist-page');
    expect(nav.route).toBe('artist');
    expect(mock.artistCalls).toEqual(['UC-marlow']);
    expect(mock.artistFindCalls).toEqual([]);
  });

  it('Go to artist on one artist whose name only reads like several ("Wren & Co.") opens that artist at once', async () => {
    await openApp();
    await typeAndSubmit('parade');
    await fireEvent.click(await screen.findByRole('button', { name: 'More options for Low Light Parade' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Go to artist' }));
    await screen.findByTestId('artist-page');
    expect(nav.route).toBe('artist');
    // "& Co." ends the name: one artist, looked up by that name, not a search for several.
    expect(nav.artist?.name).toBe('Wren & Co.');
    expect(mock.artistFindCalls).toEqual(['Wren & Co.']);
    expect(search.filter).not.toBe('artists');
  });

  it('an album result opens its page, with its songs, artist and year', async () => {
    await openApp();
    await typeAndSubmit('lowtide');
    await screen.findByRole('button', { name: /^Neon Harbor/ });
    await fireEvent.click(screen.getByRole('button', { name: 'Albums' }));
    const album = await screen.findByRole('button', { name: /Lowtide essentials/ });
    expect(album.textContent).toContain('Album • 2024 · Lowtide');
    await fireEvent.click(album);
    await screen.findByTestId('release-page');
    expect(mock.playlistCalls).toEqual(['OLAK5uy_demo0']);
    expect(screen.getByRole('heading', { name: 'Lowtide essentials' })).toBeTruthy();
  });

  it('a playlist result opens its page instead of a "not available" note', async () => {
    await openApp();
    await typeAndSubmit('lowtide');
    await screen.findByRole('button', { name: /^Neon Harbor/ });
    await fireEvent.click(screen.getByRole('button', { name: 'Playlists' }));
    await fireEvent.click(await screen.findByRole('button', { name: /lowtide mix/ }));
    await screen.findByTestId('release-page');
    expect(mock.playlistCalls).toEqual(['1']);
  });

  it('filters switch the results, and an unsupported filter is disabled with an explanation', async () => {
    mock.unsupportedFilters = ['videos'];
    await openApp();
    await typeAndSubmit('lowtide');
    await screen.findByRole('button', { name: /^Neon Harbor/ });
    const videos = screen.getByRole('button', { name: 'Videos' }) as HTMLButtonElement;
    expect(videos.disabled).toBe(true);
    expect(videos.title).toMatch(/not available/i);
    expect((screen.getByRole('button', { name: 'Albums' }) as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.click(screen.getByRole('button', { name: 'Artists' }));
    // Artists come as faces: each one opens that artist's page.
    const faces = await screen.findByRole('list', { name: 'Artists' });
    expect(within(faces).getAllByRole('button', { name: /^Open / }).length).toBeGreaterThan(0);
    expect(screen.getByRole('button', { name: 'Artists' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('explains failures, offers a retry, and recovers', async () => {
    await openApp();
    await typeAndSubmit('!offline');
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toMatch(/offline/i);
    expect(alert.textContent).toMatch(/connection/i);
    await fireEvent.input(screen.getByRole('combobox', { name: 'Search' }), { target: { value: 'lowtide' } });
    await fireEvent.submit(screen.getByRole('combobox', { name: 'Search' }).closest('form')!);
    await screen.findByRole('button', { name: /^Neon Harbor/ });
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('a missing yt-dlp is called out specifically; "no results" is not an error', async () => {
    await openApp();
    await typeAndSubmit('!missing');
    expect((await screen.findByRole('alert')).textContent).toMatch(/yt-dlp/);
    await typeAndSubmit('zzzz-no-match');
    expect(await screen.findByText('No results')).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('queue screen', () => {
  async function withQueue() {
    await openApp();
    await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
    await waitFor(() => expect(player.state.queue.length).toBeGreaterThan(3));
    mock.tick(600);
    await fireEvent.click(screen.getByRole('button', { name: /Queue/ }));
    await screen.findByRole('list', { name: 'Queue' });
  }
  const titles = () => player.state.queue.map((e) => e.track.title);

  it('lists the queue and marks what is playing', async () => {
    await withQueue();
    const rows = within(screen.getByRole('list', { name: 'Queue' })).getAllByRole('listitem');
    expect(rows).toHaveLength(player.state.queue.length);
    expect(rows[0]!.textContent).toContain('Now playing');
    expect(screen.getByRole('heading', { name: 'Queue' })).toBeTruthy();
    expect(screen.getByText(`${player.state.queue.length} songs`)).toBeTruthy();
  });

  it('reads as a timeline: each song still to come says when it starts, and the panel says when it all ends', async () => {
    await withQueue();
    const rows = within(screen.getByRole('list', { name: 'Queue' })).getAllByRole('listitem').filter((li) => li.hasAttribute('data-row'));
    expect(rows[0]!.querySelector('.row-when')).toBeNull(); // the one playing has already started
    const clock = /^\d{1,2}:\d{2}/;
    expect(rows[1]!.querySelector('.row-when')?.textContent).toMatch(clock);
    expect(rows.at(-1)!.querySelector('.row-when')?.textContent).toMatch(clock);
    expect(screen.getByText('Ends at').nextElementSibling?.textContent).toMatch(clock);
    // Paused, the times count from pressing play instead.
    await player.toggle();
    await waitFor(() => expect(rows[1]!.querySelector('.row-when')?.textContent).toMatch(/^(in \d+ min|next)$/));
    expect(screen.queryByText('Ends at')).toBeNull();
  });

  it("Hide what's next veils the songs still to come everywhere they are listed, until each is pressed", async () => {
    await withQueue();
    const upcoming = player.upNext.map((e) => e.track.title);
    const list = screen.getByRole('list', { name: 'Queue' });
    await fireEvent.click(screen.getByRole('button', { name: "Hide what's next" }));
    expect(screen.getByRole('button', { name: "Hide what's next" }).getAttribute('aria-pressed')).toBe('true');
    expect(localStorage.getItem('pyxee.hideUpcoming')).toBe('true');
    // No title, menu or button label gives a song away; the one playing stays shown.
    for (const title of upcoming) expect(within(list).queryByText(title)).toBeNull();
    expect(within(list).getByText(player.shown!.track.title)).toBeTruthy();
    expect(within(list).getByRole('button', { name: 'Remove song 2 from queue' })).toBeTruthy();
    const veil = within(list).getByRole('button', { name: 'Still to come, song 2: press to reveal it' });
    await fireEvent.click(veil);
    expect(await within(list).findByText(upcoming[0]!)).toBeTruthy();
    expect(within(list).queryByText(upcoming[1]!)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: "Hide what's next" }));
    for (const title of upcoming) expect(within(list).getByText(title)).toBeTruthy();
    expect(prefs.hideUpcoming).toBe(false);
  });

  it('move buttons reorder, and the first and last rows cannot move out of range', async () => {
    await withQueue();
    expect((screen.getByRole('button', { name: 'Move Neon Harbor up' }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: 'Move Neon Harbor down' }));
    await waitFor(() => expect(titles().slice(0, 2)).toEqual(['Paper Planes', 'Neon Harbor']));
  });

  it('dragging a row by its handle past other rows reorders the queue (pointer events, not HTML5 drag)', async () => {
    await withQueue();
    const items = within(screen.getByRole('list', { name: 'Queue' })).getAllByRole('listitem').filter((li) => li.hasAttribute('data-row'));
    // jsdom has no layout: give the rows 40px-high boxes, one under the other.
    items.forEach((li, i) => {
      li.getBoundingClientRect = () => ({ top: i * 40, height: 40, bottom: i * 40 + 40 }) as DOMRect;
    });
    const handle = within(items[0]!).getByTestId('drag-handle');
    handle.setPointerCapture = () => {};
    handle.releasePointerCapture = () => {};
    const fire = (type: string, y: number) =>
      handle.dispatchEvent(new PointerEvent(type, { pointerId: 7, clientY: y, button: 0, pointerType: 'mouse', bubbles: true, cancelable: true }));
    fire('pointerdown', 20);
    fire('pointermove', 105); // below the middle of the third row
    fire('pointerup', 105);
    await waitFor(() => expect(titles()[2]).toBe('Neon Harbor'));
  });

  it('clicking a row plays it; removing offers Undo', async () => {
    await withQueue();
    await fireEvent.click(screen.getByRole('button', { name: /^Slow Orbit/ }));
    await waitFor(() => expect(player.shown?.track.title).toBe('Slow Orbit'));
    const before = player.state.queue.length;
    await fireEvent.click(screen.getByRole('button', { name: 'Remove Glass Rooms from queue' }));
    await waitFor(() => expect(player.state.queue).toHaveLength(before - 1));
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(player.state.queue).toHaveLength(before));
  });

  it('clearing empties the queue, shows the empty state, and Undo brings it back', async () => {
    await withQueue();
    const before = player.state.queue.length;
    await fireEvent.click(screen.getByRole('button', { name: 'Clear queue' }));
    await waitFor(() => expect(player.state.queue).toHaveLength(0));
    expect(await screen.findByText('Your queue is empty')).toBeTruthy();
    snackbar.act(snackbar.items.at(-1)!.id);
    await waitFor(() => expect(player.state.queue).toHaveLength(before));
  });

  it('"Save as playlist" opens a name prompt for the queue', async () => {
    await withQueue();
    const save = screen.getByRole('button', { name: 'Save as playlist' }) as HTMLButtonElement;
    expect(save.disabled).toBe(false);
    await fireEvent.click(save);
    expect(await screen.findByRole('dialog', { name: 'Save queue as playlist' })).toBeTruthy();
  });
});
