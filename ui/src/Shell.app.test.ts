import { beforeEach, describe, expect, it, vi } from 'vitest';
import { choose, chosen, labelOf, optionsOf } from './test-select';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { DEMO_TRACKS, MockBackend } from '$lib/mock';
import { nav } from '$lib/nav.svelte';
import { player, EMPTY_STATE } from '$lib/player.svelte';
import { snackbar } from '$lib/snackbar.svelte';
import { search } from '$lib/search.svelte';
import { library } from '$lib/library.svelte';
import { theme } from '$lib/theme.svelte';
import { lyricsStore } from '$lib/lyrics.svelte';
import { sleep } from '$lib/sleep.svelte';
import { shellSettings } from '$lib/shell.svelte';
import { updates } from '$lib/updates.svelte';
import { LEVEL_TARGETS, prefs } from '$lib/prefs.svelte';
import { backdropVideo } from '$lib/backdropvideo.svelte';

let mock: MockBackend;
vi.mock('$lib/backend', async (orig) => ({
  ...(await orig<typeof import('$lib/backend')>()),
  createBackend: async () => mock,
}));

import App from './App.svelte';
import Flyout from './views/Flyout.svelte';
import Mini from './views/Mini.svelte';

beforeEach(() => {
  mock = new MockBackend();
  mock.searchLatencyMs = 0;
  search.filter = 'all';
  player.state = EMPTY_STATE;
  player.ready = false;
  player.catalog = null;
  library.ready = false;
  nav.route = 'home';
  nav.nowPlayingOpen = false;
  nav.menuTrack = null;
  nav.themeSheetOpen = false;
  nav.settingsTab = 'appearance';
  nav.sleepSheetOpen = false;
  nav.tab = 'upnext';
  lyricsStore.state = { kind: 'idle' };
  sleep.status = null;
  updates.reset();
  prefs.checkUpdatesAtStart = false; // the default: Pyxee does not look by itself
  shellSettings.settings = { closeToTray: false, startWithWindows: false, toastOnChange: false, trayControls: false, flyoutOnClick: true, alwaysOnTop: false, discordPresence: false, lastfmScrobbling: false, checkPrereleases: false };
  shellSettings.error = null;
  theme.settings = { followSystem: true, themeId: 'dark', lightId: 'light', darkId: 'dark', dynamicColor: false, dynamicMode: 'several', custom: [] };
  for (const s of [...snackbar.items]) snackbar.dismiss(s.id);
  window.matchMedia = ((q: string) => ({
    matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null,
  })) as typeof window.matchMedia;
});

async function playing() {
  render(App);
  await waitFor(() => expect(player.ready && library.ready).toBe(true));
  await screen.findByText(DEMO_TRACKS[0]!.title);
  await fireEvent.click(screen.getByRole('button', { name: /^Neon Harbor/ }));
  mock.tick(600);
  await screen.findByRole('button', { name: 'Pause' });
  await fireEvent.click(screen.getByRole('button', { name: 'Open Now Playing' }));
  await screen.findByRole('region', { name: 'Now Playing' });
}

async function lyricsTab() {
  await fireEvent.click(screen.getByRole('tab', { name: 'Lyrics' }));
}

describe('lyrics', () => {
  it('shows the lines of the song, highlights the one being sung and follows the position', async () => {
    await playing();
    await lyricsTab();
    const box = await screen.findByTestId('lyrics');
    await waitFor(() => expect(within(box).getAllByRole('button').length).toBeGreaterThan(2));
    const current = () => box.querySelector('[data-current="true"]')?.textContent;
    expect(current()).toBeUndefined(); // before the first line (it starts at 2 s; we are at 0.6 s)
    mock.tick(2_000); // 2.6 s
    await waitFor(() => expect(current()).toBe('Neon Harbor, line 1'));
    mock.tick(5_000); // 7.6 s
    await waitFor(() => expect(current()).toBe('Neon Harbor, line 2'));
  });

  it('lights up each word of the current line as it is sung when the lyrics carry word timing', async () => {
    mock.lyricsFor.set(DEMO_TRACKS[0]!.key, {
      kind: 'synced',
      lines: [
        {
          timeMs: 2_000,
          text: 'Hello big world',
          words: [
            { timeMs: 2_000, text: 'Hello ' },
            { timeMs: 3_000, text: 'big ' },
            { timeMs: 4_000, text: 'world' },
          ],
        },
        { timeMs: 6_000, text: 'plain next line' },
      ],
    });
    await playing();
    await lyricsTab();
    const box = await screen.findByTestId('lyrics');
    await waitFor(() => expect(within(box).getAllByRole('button').length).toBe(2));
    const sung = () => [...box.querySelectorAll('.lyric-word')].map((w) => w.getAttribute('data-sung') === 'true');
    expect(box.querySelector('.lyric-word')).toBeNull(); // before the line: no words drawn apart
    mock.tick(2_000); // 2.6 s
    await waitFor(() => expect(sung()).toEqual([true, false, false]));
    mock.tick(1_000); // 3.6 s
    await waitFor(() => expect(sung()).toEqual([true, true, false]));
    mock.tick(1_000); // 4.6 s
    await waitFor(() => expect(sung()).toEqual([true, true, true]));
    expect(box.querySelector('[data-current="true"]')?.textContent).toBe('Hello big world');
    mock.tick(2_000); // 6.6 s: the next line has no word timing, so it is one piece
    await waitFor(() => expect(box.querySelector('[data-current="true"]')?.textContent).toBe('plain next line'));
    expect(box.querySelector('.lyric-word')).toBeNull();
  });

  it('is asked for once per song, not on every tab flip or position tick', async () => {
    await playing();
    await lyricsTab();
    await screen.findByTestId('lyrics');
    await waitFor(() => expect(mock.lyricsRequests).toEqual([DEMO_TRACKS[0]!.key]));
    await fireEvent.click(screen.getByRole('tab', { name: 'Up next' }));
    await lyricsTab();
    mock.tick(1_000);
    expect(mock.lyricsRequests).toHaveLength(1);
  });

  it('clicking a line seeks to it', async () => {
    await playing();
    await lyricsTab();
    const box = await screen.findByTestId('lyrics');
    const line = await within(box).findByRole('button', { name: 'Neon Harbor, line 3' });
    await fireEvent.click(line);
    await waitFor(() => expect(player.positionMs).toBe(12_000));
  });

  it('says so when a song has no lyrics, is instrumental, or the lookup failed (and the lookup can be retried)', async () => {
    await playing();
    mock.lyricsFor.set(DEMO_TRACKS[0]!.key, { kind: 'notFound' });
    await lyricsTab();
    expect(await screen.findByText('No lyrics found for this song.')).toBeTruthy();

    mock.lyricsFor.set(DEMO_TRACKS[0]!.key, { kind: 'error', message: 'could not reach the lyrics service' });
    await lyricsStore.retry(player.shown!.track);
    expect(await screen.findByRole('alert')).toBeTruthy();
    mock.lyricsFor.set(DEMO_TRACKS[0]!.key, { kind: 'plain', text: 'just words' });
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('just words')).toBeTruthy();
    expect(screen.getByText(/not timed/)).toBeTruthy();

    mock.lyricsFor.set(DEMO_TRACKS[0]!.key, { kind: 'instrumental' });
    await lyricsStore.retry(player.shown!.track);
    expect(await screen.findByText(/instrumental/)).toBeTruthy();
  });
});

describe('sleep timer', () => {
  async function choose(label: string) {
    await fireEvent.click(screen.getByRole('button', { name: 'Sleep timer' }));
    const sheet = await screen.findByRole('dialog', { name: 'Sleep timer' });
    await fireEvent.click(within(sheet).getByRole('button', { name: label }));
  }

  it('a timer in minutes shows its countdown on Now Playing and pauses when it runs out', async () => {
    await playing();
    await choose('1 hour');
    const chip = await screen.findByTestId('sleep-chip');
    expect(chip.textContent).toBe('60 min left');
    mock.tick(30 * 60_000);
    await waitFor(() => expect(screen.getByTestId('sleep-chip').textContent).toBe('30 min left'));
    mock.tick(30 * 60_000 + 1_000);
    await waitFor(() => expect(screen.queryByTestId('sleep-chip')).toBeNull());
    await waitFor(() => expect(player.isPlaying).toBe(false));
  });

  it('can be extended by 15 minutes and turned off from its sheet', async () => {
    await playing();
    await choose('15 minutes');
    await fireEvent.click(screen.getByRole('button', { name: 'Sleep timer' }));
    const sheet = await screen.findByRole('dialog', { name: 'Sleep timer' });
    await fireEvent.click(within(sheet).getByRole('button', { name: '+15 min' }));
    await waitFor(() => expect(within(sheet).getByTestId('sleep-status').textContent).toBe('30 min left'));
    await fireEvent.click(within(sheet).getByRole('button', { name: 'Turn off' }));
    await waitFor(() => expect(sleep.status).toBeNull());
  });

  it('"End of this song" lets the song finish and then waits instead of starting the next', async () => {
    await playing();
    await choose('End of this song');
    expect((await screen.findByTestId('sleep-chip')).textContent).toBe('End of song');
    mock.tick(60_000); // the demo song is 38 s long
    await waitFor(() => expect(sleep.status).toBeNull());
    await waitFor(() => expect(player.isPlaying).toBe(false));
    expect(player.state.current).toBe(player.state.queue[1]!.id); // parked on the next song
  });

  it('choosing an option confirms with a snackbar that can turn it off', async () => {
    await playing();
    await choose('After 2 songs');
    const bar = await screen.findByText('Sleep timer: after 2 songs');
    expect(bar).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Turn off' }));
    await waitFor(() => expect(sleep.status).toBeNull());
  });
});

describe('Playback settings', () => {
  beforeEach(() => {
    try {
      localStorage.removeItem('pyxee.crossfade');
    } catch {
      /* ignore */
    }
    prefs.setCrossfade(0);
  });

  async function openPlayback() {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = 'playback';
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    return screen.findByRole('region', { name: 'Playback' });
  }

  it('crossfade is off by default and the choice reaches the audio engine', async () => {
    const section = await openPlayback();
    const select = within(section).getByRole('combobox', { name: 'Crossfade between songs' });
    expect(chosen(select)).toBe('Off');
    await waitFor(() => expect(mock.crossfade).toBe(0));
    await choose(select, '6 seconds');
    await waitFor(() => expect(mock.crossfade).toBe(6));
    expect(prefs.crossfade).toBe(6);
    expect(chosen(select)).toBe('6 seconds');
    await choose(select, 'Off');
    await waitFor(() => expect(mock.crossfade).toBe(0));
  });

  it('automix is off by default and the switch reaches the audio engine', async () => {
    try {
      localStorage.removeItem('pyxee.automix');
    } catch {
      /* ignore */
    }
    prefs.setAutomix(false);
    const section = await openPlayback();
    const toggle = within(section).getByLabelText(/Automix/) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await waitFor(() => expect(mock.automix).toBe(false));
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.automix).toBe(true));
    expect(prefs.automix).toBe(true);
    expect(localStorage.getItem('pyxee.automix')).toBe('true');
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.automix).toBe(false));
  });

  it('volume levelling is on by default and the switch reaches the audio engine', async () => {
    try {
      localStorage.removeItem('pyxee.leveling');
    } catch {
      /* ignore */
    }
    prefs.setLeveling(true);
    const section = await openPlayback();
    const toggle = within(section).getByLabelText(/Even out the volume/) as HTMLInputElement;
    expect(toggle.checked).toBe(true);
    await waitFor(() => expect(mock.leveling).toBe(true));
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.leveling).toBe(false));
    expect(prefs.leveling).toBe(false);
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.leveling).toBe(true));
  });

  it('the loudness target reaches the audio engine and is offered only while levelling is on', async () => {
    prefs.setLeveling(true);
    prefs.setLevelTarget(-14);
    const section = await openPlayback();
    const select = within(section).getByRole('combobox', { name: 'Loudness target' });
    const at = (lufs: number) => LEVEL_TARGETS.find((t) => t.lufs === lufs)!.label;
    expect((await optionsOf(select)).map(labelOf)).toEqual(LEVEL_TARGETS.map((t) => t.label));
    expect(chosen(select)).toBe(at(-14));
    await choose(select, at(-23));
    await waitFor(() => expect(mock.levelTarget).toBe(-23));
    prefs.setLevelTarget(-5);
    expect(prefs.levelTarget).toBe(-14);
    prefs.setLeveling(false);
    await waitFor(() => expect(within(section).queryByLabelText('Loudness target')).toBeNull());
    prefs.setLeveling(true);
  });

  it('only the offered lengths are kept, and a damaged stored value means off', () => {
    prefs.setCrossfade(7);
    expect([6, 8]).toContain(prefs.crossfade);
    prefs.setCrossfade(500);
    expect(prefs.crossfade).toBe(12);
    prefs.setCrossfade(Number.NaN);
    expect(prefs.crossfade).toBe(0);
  });
});

describe('Library settings: back up and restore', () => {
  async function openLibrarySettings() {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = 'library';
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    return screen.findByRole('region', { name: 'Library' });
  }
  const [A, B, C] = DEMO_TRACKS as [(typeof DEMO_TRACKS)[0], (typeof DEMO_TRACKS)[0], (typeof DEMO_TRACKS)[0]];

  it('backs up the whole library, says what it saved, and a restore asks first, then puts it back with Undo', async () => {
    await mock.setLiked(A, true);
    await mock.playlistCreate('Road', [A, B]);
    mock.recordPlay(C);
    const section = await openLibrarySettings();
    await fireEvent.click(within(section).getByRole('button', { name: 'Back up…' }));
    await waitFor(() => expect(snackbar.items.at(-1)?.message).toMatch(/^Backed up 1 like, 1 playlist and 1 play to Pyxee library \d{4}-\d{2}-\d{2}\.json\.$/));

    // The library changes after the backup.
    await mock.setLiked(B, true);
    await mock.playlistCreate('Later', []);
    await fireEvent.click(within(section).getByRole('button', { name: 'Restore…' }));
    const ask = await screen.findByRole('dialog', { name: 'Restore this backup?' });
    expect(ask.textContent).toMatch(/it holds 1 like, 1 playlist \(2 songs\) and 1 play\./);
    await fireEvent.click(within(ask).getByRole('button', { name: 'Restore' }));
    await waitFor(() => expect(library.snapshot.likedKeys).toEqual([A.key]));
    expect(library.playlists.map((p) => p.name)).toEqual(['Road']);
    const undo = snackbar.items.at(-1)!;
    expect(undo.message).toBe('Your library was restored from the backup');
    snackbar.act(undo.id);
    await waitFor(() => expect(library.playlists.map((p) => p.name).sort()).toEqual(['Later', 'Road']));
    expect(library.snapshot.likedKeys.sort()).toEqual([A.key, B.key].sort());
  });

  it('Cancel changes nothing, and a closed dialog asks nothing', async () => {
    await mock.setLiked(A, true);
    const section = await openLibrarySettings();
    await fireEvent.click(within(section).getByRole('button', { name: 'Restore…' }));
    // No backup made yet: the dialog was closed.
    await waitFor(() => expect((within(section).getByRole('button', { name: 'Restore…' }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole('dialog', { name: 'Restore this backup?' })).toBeNull();
    await mock.libraryBackup('Before');
    await mock.setLiked(A, false);
    await fireEvent.click(within(section).getByRole('button', { name: 'Restore…' }));
    const ask = await screen.findByRole('dialog', { name: 'Restore this backup?' });
    await fireEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Restore this backup?' })).toBeNull());
    expect(library.snapshot.likedKeys).toEqual([]);
    await expect(mock.libraryRestoreApply()).rejects.toBe('Choose a backup to restore first.');
  });
});

describe('Windows settings', () => {
  // Settings has a list of categories; one shows at a time. These tests are about the Windows one unless they say otherwise.
  async function openSettings(tab: 'system' | 'connections' = 'system') {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = tab;
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    return screen.findByRole('region', { name: tab === 'system' ? 'Windows' : 'Connections' });
  }

  it('the three switches save through the backend', async () => {
    const section = await openSettings();
    await fireEvent.click(within(section).getByLabelText(/Keep playing in the tray/));
    await waitFor(() => expect(mock.shell.closeToTray).toBe(true));
    await fireEvent.click(within(section).getByLabelText(/Start Pyxee when I sign in/));
    await fireEvent.click(within(section).getByLabelText(/notification when the song changes/));
    await waitFor(() => expect(mock.shell).toEqual({ closeToTray: true, startWithWindows: true, toastOnChange: true, trayControls: false, flyoutOnClick: true, alwaysOnTop: false, discordPresence: false, lastfmScrobbling: false, checkPrereleases: false }));
  });

  it('always on top saves through the backend, and the tray menu turning it over shows in Settings', async () => {
    const section = await openSettings();
    const onTop = within(section).getByLabelText(/Keep the window on top of other windows/) as HTMLInputElement;
    expect(onTop.checked).toBe(false);
    await fireEvent.click(onTop);
    await waitFor(() => expect(mock.shell.alwaysOnTop).toBe(true));
    mock.trayToggleOnTop();
    await waitFor(() => expect(onTop.checked).toBe(false));
    expect(mock.shell.alwaysOnTop).toBe(false);
  });

  it('the notification area switches say what they do and save through the backend', async () => {
    const section = await openSettings();
    const buttons = within(section).getByLabelText(/previous, play and next buttons in the notification area/i);
    const click = within(section).getByLabelText(/Clicking the Pyxee tray icon opens the mini controls/i);
    expect((buttons as HTMLInputElement).checked).toBe(false);
    expect((click as HTMLInputElement).checked).toBe(true);
    expect(within(section).getByText(/hidden-icons flyout/i)).toBeTruthy();
    await fireEvent.click(buttons);
    await waitFor(() => expect(mock.shell.trayControls).toBe(true));
    await fireEvent.click(click);
    await waitFor(() => expect(mock.shell.flyoutOnClick).toBe(false));
  });

  it('the Discord switch is off by default and saves through the backend', async () => {
    const section = await openSettings('connections');
    const discord = within(section).getByLabelText(/playing on Discord/i);
    expect((discord as HTMLInputElement).checked).toBe(false);
    await fireEvent.click(discord);
    await waitFor(() => expect(mock.shell.discordPresence).toBe(true));
    await fireEvent.click(discord);
    await waitFor(() => expect(mock.shell.discordPresence).toBe(false));
  });

  it('Layout offers a video of yours behind Now Playing: choosing one turns it on, forgetting it turns it off', async () => {
    backdropVideo.reset();
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = 'layout';
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    const section = await screen.findByRole('region', { name: 'Video behind Now Playing' });
    const group = within(section).getByRole('group', { name: 'Video behind Now Playing' });
    expect((within(group).getByRole('button', { name: 'My video file' }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(within(section).getByRole('button', { name: 'Choose a video' }));
    expect((await within(section).findByTestId('backdrop-video-name')).textContent).toBe('loop.mp4');
    expect(within(group).getByRole('button', { name: 'My video file' }).getAttribute('aria-pressed')).toBe('true');
    expect(localStorage.getItem('pyxee.videoBackdrop')).toBe('file');
    await fireEvent.click(within(section).getByRole('button', { name: 'Forget it' }));
    await waitFor(() => expect(within(group).getByRole('button', { name: 'Off' }).getAttribute('aria-pressed')).toBe('true'));
    expect(mock.backdropVideo).toBeNull();
    backdropVideo.reset();
  });

  it("Layout offers the song's music video from YouTube, off by default, up to 4K, and says what it asks for", async () => {
    backdropVideo.reset();
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = 'layout';
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    const section = await screen.findByRole('region', { name: 'Video behind Now Playing' });
    const group = within(section).getByRole('group', { name: 'Video behind Now Playing' });
    expect(within(group).getByRole('button', { name: 'Off' }).getAttribute('aria-pressed')).toBe('true');
    expect(within(section).queryByTestId('video-youtube-note')).toBeNull();
    await fireEvent.click(within(group).getByRole('button', { name: 'Music video from YouTube' }));
    expect(within(section).getByTestId('video-youtube-note').textContent).toContain('asks YouTube');
    const sizes = within(section).getByRole('group', { name: 'Largest music video' });
    expect(within(sizes).getAllByRole('button').map((b) => b.textContent?.trim())).toEqual(['720p', '1080p', '1440p', '4K']);
    expect(within(sizes).getByRole('button', { name: '1080p' }).getAttribute('aria-pressed')).toBe('true');
    await fireEvent.click(within(sizes).getByRole('button', { name: '4K' }));
    expect(localStorage.getItem('pyxee.videoMaxHeight')).toBe('2160');
    expect(localStorage.getItem('pyxee.videoBackdrop')).toBe('youtube');
    await fireEvent.click(within(group).getByRole('button', { name: 'Off' }));
    backdropVideo.setMaxHeight(1080);
    backdropVideo.reset();
  });

  it('Find a setting narrows the categories to those holding it, Enter opens the first, and Escape clears it first', async () => {
    await openSettings();
    const panel = screen.getByRole('dialog', { name: 'Settings' });
    const box = within(panel).getByRole('searchbox', { name: 'Find a setting' });
    await fireEvent.input(box, { target: { value: 'scrobble' } });
    expect(within(panel).getAllByRole('tab').map((t) => t.textContent)).toEqual(['Connections']);
    await fireEvent.keyDown(box, { key: 'Enter' });
    expect(within(panel).getByRole('tab', { name: 'Connections' }).getAttribute('aria-selected')).toBe('true');
    expect(within(panel).getByTestId('settings-heading').textContent).toBe('Connections');
    await fireEvent.input(box, { target: { value: 'zzz nothing' } });
    expect(within(panel).getByText(/^No setting matches/).getAttribute('role')).toBe('status');
    await fireEvent.keyDown(box, { key: 'Escape' });
    expect((box as HTMLInputElement).value).toBe('');
    expect(screen.getByRole('dialog', { name: 'Settings' })).toBeTruthy(); // the first Escape only cleared the box
    expect(within(panel).getByRole('tablist').hasAttribute('data-needle')).toBe(true);
  });

  it('Settings is a centred panel with its categories on the side, and closes with its button, Escape or a click outside', async () => {
    await openSettings();
    const tab = screen.getByRole('dialog', { name: 'Settings' });
    expect(tab.getAttribute('data-side')).toBe('dialog');
    expect(within(tab).getByRole('tablist')).toBeTruthy();
    expect(within(tab).getByRole('tab', { name: 'Windows' }).getAttribute('aria-selected')).toBe('true');
    await fireEvent.click(within(tab).getByRole('button', { name: 'Close Settings' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    await fireEvent.keyDown(await screen.findByRole('dialog', { name: 'Settings' }), { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Settings' })).toBeNull());
  });

  it('on a wide window Settings is the same panel, and a category can be chosen with the arrow keys', async () => {
    window.matchMedia = ((q: string) => ({
      matches: q.includes('min-width'), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false, onchange: null,
    })) as typeof window.matchMedia;
    await openSettings();
    const tab = screen.getByRole('dialog', { name: 'Settings' });
    expect(tab.getAttribute('data-side')).toBe('dialog');
    const windows = within(tab).getByRole('tab', { name: 'Windows' });
    windows.focus();
    await fireEvent.keyDown(windows.parentElement!, { key: 'ArrowDown' });
    await waitFor(() => expect(within(tab).getByRole('tab', { name: 'Connections' }).getAttribute('aria-selected')).toBe('true'));
  });

  it('a switch that could not be saved goes back and says why', async () => {
    const section = await openSettings();
    mock.shellError = 'Windows refused';
    const box = within(section).getByLabelText(/Start Pyxee when I sign in/) as HTMLInputElement;
    await fireEvent.click(box);
    expect((await within(section).findByRole('alert')).textContent).toContain('Windows refused');
    await waitFor(() => expect(box.checked).toBe(false));
    expect(mock.shell.startWithWindows).toBe(false);
  });

  it('the sleep timer can be opened from Settings', async () => {
    const section = await openSettings();
    await fireEvent.click(within(section).getByRole('button', { name: /Sleep timer/ }));
    expect(await screen.findByRole('dialog', { name: 'Sleep timer' })).toBeTruthy();
  });
});

describe('tray flyout and mini player', () => {
  async function started(view: typeof Flyout | typeof Mini) {
    render(view);
    await waitFor(() => expect(player.ready).toBe(true));
  }

  it('the flyout shows the song, controls it, and Escape closes it', async () => {
    mock.start(); // not needed; ticks are driven by hand
    mock.stop();
    await mock.dispatch({ type: 'playTracks', tracks: DEMO_TRACKS.slice(0, 3), start: 0 });
    mock.tick(600);
    await started(Flyout);
    await waitFor(() => expect(screen.getByTestId('compact-title').textContent).toBe('Neon Harbor'));
    await fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    await waitFor(() => expect(player.isPlaying).toBe(false));
    await fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    await waitFor(() => expect(screen.getByTestId('compact-title').textContent).toBe('Paper Planes'));
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(mock.trayCalls).toContain('flyoutHide');
    await fireEvent.click(screen.getByRole('button', { name: 'Open Pyxee' }));
    expect(mock.trayCalls).toContain('flyoutOpenMain');
  });

  it('the flyout shows a thin progress line that follows the song', async () => {
    await mock.dispatch({ type: 'playTracks', tracks: DEMO_TRACKS.slice(0, 1), start: 0 });
    mock.tick(600);
    await started(Flyout);
    mock.tick(18_400);
    const expected = () => String(Math.round((player.positionMs / 38_000) * 100));
    await waitFor(() => expect(screen.getByRole('progressbar', { name: 'Progress' }).getAttribute('aria-valuenow')).toBe(expected()));
    expect(Number(expected())).toBeGreaterThan(40);
  });

  it('with nothing playing the flyout says so instead of showing an empty card', async () => {
    await started(Flyout);
    expect(screen.getByTestId('compact-title').textContent).toBe('Nothing playing');
  });

  it('the mini player is draggable, and its buttons open the app or close it', async () => {
    await mock.dispatch({ type: 'playTracks', tracks: DEMO_TRACKS.slice(0, 2), start: 0 });
    mock.tick(600);
    await started(Mini);
    expect(screen.getByTestId('mini').hasAttribute('data-tauri-drag-region')).toBe(true);
    await waitFor(() => expect(screen.getByTestId('compact-title').textContent).toBe('Neon Harbor'));
    const buttons = screen.getAllByRole('button', { name: 'Open Pyxee' });
    await fireEvent.click(buttons[buttons.length - 1]!);
    expect(mock.trayCalls).toContain('mainShow');
    await fireEvent.click(screen.getByRole('button', { name: 'Close mini player' }));
    expect(mock.trayCalls).toContain('miniToggle');
  });
});

describe('Updates settings', () => {
  async function openUpdates() {
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    nav.settingsTab = 'updates';
    await fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    return screen.findByRole('region', { name: 'Updates' });
  }

  it('lets people include pre-releases, saves that, and checks again', async () => {
    const section = await openUpdates();
    const toggle = within(section).getByLabelText(/Include pre-releases/i) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    const checks = () => mock.updateCalls.filter((c) => c === 'checkApp').length;
    const before = checks();
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.shell.checkPrereleases).toBe(true));
    await waitFor(() => expect(checks()).toBe(before + 1));
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.shell.checkPrereleases).toBe(false));
  });

  it('says when Pyxee is up to date', async () => {
    const section = await openUpdates();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    await waitFor(() => expect(within(section).getByTestId('app-update-status').textContent).toContain('latest version (0.1.0)'));
    expect(within(section).queryByRole('button', { name: /Download and install/ })).toBeNull();
  });

  it('offers the install only for a newer release that can be verified, and installs through the backend', async () => {
    const section = await openUpdates();
    mock.appUpdate = { current: '0.1.0', latest: '0.2.0', available: true, notesUrl: 'https://example.test/r', notes: '', installable: true, portable: false };
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    await fireEvent.click(await within(section).findByRole('button', { name: 'Download and install 0.2.0' }));
    await waitFor(() => expect(mock.updateCalls.filter((c) => c !== 'checkApp')).toEqual(['installApp']));
  });

  it('a release without an installer and checksums points to its page instead of offering the install', async () => {
    const section = await openUpdates();
    mock.appUpdate = { current: '0.1.0', latest: '0.2.0', available: true, notesUrl: 'https://example.test/r', notes: '', installable: false, portable: false };
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    await waitFor(() => expect(within(section).getByText(/https:\/\/example.test\/r/)).toBeTruthy());
    expect(within(section).queryByRole('button', { name: /Download and install/ })).toBeNull();
  });

  it('a portable copy is told to download the zip, never offered the installer', async () => {
    const section = await openUpdates();
    mock.appUpdate = { current: '0.1.0', latest: '0.2.0', available: true, notesUrl: 'https://example.test/r', notes: '', installable: false, portable: true };
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    expect((await within(section).findByTestId('portable-update')).textContent).toContain('portable copy');
    expect(within(section).queryByRole('button', { name: /Download and install/ })).toBeNull();
  });

  it('a failed check shows why and can be tried again', async () => {
    mock.updateFailure = 'GitHub is limiting requests right now.';
    const section = await openUpdates();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    expect((await within(section).findByText(/limiting requests/)).getAttribute('role')).toBe('alert');
    expect((within(section).getByRole('button', { name: 'Check for updates' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('updates yt-dlp when a newer one exists and says it is used from the next search', async () => {
    mock.ytdlpUpdate = { available: true, currentVersion: '2026.01.01' };
    const section = await openUpdates();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check yt-dlp' }));
    await fireEvent.click(await within(section).findByRole('button', { name: 'Update yt-dlp' }));
    await waitFor(() => expect(within(section).getByTestId('ytdlp-update-status').textContent).toContain('Updated to 2026.10.01'));
    expect(within(section).queryByRole('button', { name: 'Update yt-dlp' })).toBeNull();
  });

  it('a yt-dlp update that fails says why and leaves the button to retry', async () => {
    mock.ytdlpUpdate = { available: true, currentVersion: '2026.01.01' };
    const section = await openUpdates();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check yt-dlp' }));
    mock.updateFailure = 'The download does not match its published checksum.';
    await fireEvent.click(await within(section).findByRole('button', { name: 'Update yt-dlp' }));
    expect(await within(section).findByText(/does not match its published checksum/)).toBeTruthy();
    expect(within(section).getByRole('button', { name: 'Update yt-dlp' })).toBeTruthy();
  });

  it('keeps helper installation and consent separate', async () => {
    const section = await openUpdates();
    const toggle = within(section).getByLabelText(/Allow the playback helper/) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await fireEvent.click(toggle);
    await waitFor(() => expect(within(section).getByText(/No helper found/)).toBeTruthy());
    expect(toggle.checked).toBe(false);
    await fireEvent.click(within(section).getByRole('button', { name: 'Install playback helper' }));
    await waitFor(() => expect(mock.helperInstalled).toBe(true));
    expect(mock.helperEnabled).toBe(false);
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.helperEnabled).toBe(true));
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.helperEnabled).toBe(false));
  });

  it('Use yt-dlp is off by default and the switch reaches the app', async () => {
    try {
      localStorage.removeItem('pyxee.useYtdlp');
    } catch {
      /* ignore */
    }
    prefs.setYtdlp(false);
    const section = await openUpdates();
    const toggle = within(section).getByLabelText(/Use yt-dlp/) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await waitFor(() => expect(mock.ytdlp).toBe(false));
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.ytdlp).toBe(true));
    expect(prefs.ytdlp).toBe(true);
    await fireEvent.click(toggle);
    await waitFor(() => expect(mock.ytdlp).toBe(false));
    expect(prefs.ytdlp).toBe(false);
  });

  it('without a yt-dlp the section says it is optional and offers to install it', async () => {
    mock.ytdlpUpdate = { available: true, currentVersion: null };
    const section = await openUpdates();
    expect(within(section).getByText('yt-dlp (optional)')).toBeTruthy();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check yt-dlp' }));
    await waitFor(() => expect(within(section).getByTestId('ytdlp-update-status').textContent).toContain('yt-dlp is not installed'));
    expect(within(section).getByTestId('ytdlp-update-status').textContent).toContain('plays and searches music without it');
    await fireEvent.click(within(section).getByRole('button', { name: 'Install yt-dlp' }));
    await waitFor(() => expect(within(section).getByTestId('ytdlp-update-status').textContent).toContain('Installed 2026.10.01'));
  });

  const NEWER = { current: '0.1.0', latest: '0.2.0', available: true, notesUrl: 'https://example.test/r', notes: "## What's new\n- Faster search\n- **Fixed** a skip bug", installable: true, portable: false };

  it('shows the changelog at once when the start-up check finds a newer version', async () => {
    prefs.checkUpdatesAtStart = true;
    mock.appUpdate = NEWER;
    render(App);
    const dialog = await screen.findByRole('dialog', { name: "What's new" });
    expect(within(dialog).getByTestId('changelog-version').textContent).toContain('0.2.0');
    expect(within(dialog).getByText('Faster search')).toBeTruthy();
    expect(within(dialog).getByText('Fixed a skip bug')).toBeTruthy();
    expect(mock.updateCalls).toEqual(['checkApp']);
  });

  it('does not look for a newer version at start-up unless "Check for updates on startup" is on (the default is off)', async () => {
    expect(prefs.checkUpdatesAtStart).toBe(false);
    mock.appUpdate = NEWER; // a newer version exists, but nobody asked
    render(App);
    await waitFor(() => expect(player.ready && library.ready).toBe(true));
    await new Promise((r) => setTimeout(r, 50)); // the start-up work has run
    expect(mock.updateCalls).toEqual([]);
    expect(screen.queryByRole('dialog', { name: "What's new" })).toBeNull();
  });

  it('has a "Check for updates on startup" switch, off at first, that is saved and does not check by itself', async () => {
    const section = await openUpdates();
    const toggle = within(section).getByLabelText(/Check for updates on startup/i) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await fireEvent.click(toggle);
    expect(prefs.checkUpdatesAtStart).toBe(true);
    expect(localStorage.getItem('pyxee.checkUpdatesAtStart')).toBe('true');
    expect(mock.updateCalls).toEqual([]); // it takes effect at the next start; pressing the button is the check for now
    await fireEvent.click(toggle);
    expect(prefs.checkUpdatesAtStart).toBe(false);
    expect(localStorage.getItem('pyxee.checkUpdatesAtStart')).toBe('false');
  });

  it('stays quiet at start-up when Pyxee is up to date or the check fails', async () => {
    prefs.checkUpdatesAtStart = true;
    render(App);
    await waitFor(() => expect(mock.updateCalls).toEqual(['checkApp']));
    expect(screen.queryByRole('dialog', { name: "What's new" })).toBeNull();
    expect(updates.error).toBeNull();
  });

  it('a failed start-up check shows no error', async () => {
    prefs.checkUpdatesAtStart = true;
    mock.updateFailure = 'offline';
    render(App);
    await waitFor(() => expect(mock.updateCalls).toEqual(['checkApp']));
    await waitFor(() => expect(updates.phase).toBe('idle'));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByRole('dialog', { name: "What's new" })).toBeNull();
  });

  it('shows the changelog when "Check for updates" finds a newer version, and "Later" closes it', async () => {
    const section = await openUpdates();
    mock.appUpdate = NEWER;
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    const dialog = await screen.findByRole('dialog', { name: "What's new" });
    expect(within(dialog).getByText('Faster search')).toBeTruthy();
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Later' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: "What's new" })).toBeNull());
    // It can be read again from the Updates section.
    await fireEvent.click(within(section).getByRole('button', { name: "What's new" }));
    expect(await screen.findByRole('dialog', { name: "What's new" })).toBeTruthy();
  });

  it('installs from the changelog through the backend', async () => {
    prefs.checkUpdatesAtStart = true;
    mock.appUpdate = NEWER;
    render(App);
    const dialog = await screen.findByRole('dialog', { name: "What's new" });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Download and install 0.2.0' }));
    await waitFor(() => expect(mock.updateCalls).toContain('installApp'));
  });

  it('says so when the release has no written changelog', async () => {
    prefs.checkUpdatesAtStart = true;
    mock.appUpdate = { ...NEWER, notes: '' };
    render(App);
    const dialog = await screen.findByRole('dialog', { name: "What's new" });
    expect(within(dialog).getByText('This release has no written changelog.')).toBeTruthy();
  });

  it('does not open a changelog when the check finds nothing newer', async () => {
    const section = await openUpdates();
    await fireEvent.click(within(section).getByRole('button', { name: 'Check for updates' }));
    await waitFor(() => expect(within(section).getByTestId('app-update-status').textContent).toContain('latest version'));
    expect(screen.queryByRole('dialog', { name: "What's new" })).toBeNull();
  });
});
