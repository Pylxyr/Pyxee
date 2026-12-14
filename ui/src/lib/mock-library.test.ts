import { describe, expect, it, vi } from 'vitest';
import type { TrackDto } from './bindings/TrackDto';
import { MockLibrary } from './mock-library';

const t = (n: string): TrackDto => ({ key: `yt:${n}`, title: `Title ${n}`, artist: 'A', durationMs: 1000, thumbnail: null });
const titles = async (l: MockLibrary, id: number) => (await l.playlistGet(id)).entries.map((e) => e.track.title);

// These mirror the Rust library's tests: the mock must follow the same rules, or UI tests prove nothing.
describe('MockLibrary follows the Rust library rules', () => {
  it('liking is idempotent and newest first; unliking removes only that song', async () => {
    const l = new MockLibrary();
    await l.setLiked(t('a'), true);
    await l.setLiked(t('b'), true);
    await l.setLiked(t('a'), true);
    expect((await l.getLibrary()).likedKeys).toEqual(['yt:b', 'yt:a']);
    await l.setLiked(t('a'), false);
    expect((await l.likedGet()).map((x) => x.title)).toEqual(['Title b']);
  });

  it('saves an album or playlist once, newest first; saving again keeps its time; forget gives it back for Undo', async () => {
    const l = new MockLibrary();
    const r = (id: string, title: string) => ({ id, title, artist: 'A', subtitle: 'Album', thumbnail: null });
    vi.useFakeTimers({ now: 1000 });
    expect(await l.releaseSave(r('OLAK5uy_a', ' First '))).toBe(true);
    vi.setSystemTime(2000);
    expect(await l.releaseSave(r('PLb', 'Second'))).toBe(true);
    vi.useRealTimers();
    expect(await l.releaseSave({ ...r('OLAK5uy_a', 'First, renamed'), thumbnail: null })).toBe(false);
    const saved = (await l.getLibrary()).savedReleases;
    expect(saved.map((x) => [x.id, x.title])).toEqual([['PLb', 'Second'], ['OLAK5uy_a', 'First, renamed']]);
    await expect(l.releaseSave(r('a b', 'x'))).rejects.toBe('That is not an album or playlist of YouTube Music.');
    await expect(l.releaseSave(r('PLc', '  '))).rejects.toMatch(/1 to 100/);
    const gone = await l.releaseForget('PLb');
    expect(gone?.title).toBe('Second');
    expect(await l.releaseForget('PLb')).toBeNull();
    expect(await l.releaseRestore(gone!)).toBe(true);
    expect((await l.getLibrary()).savedReleases.map((x) => x.id)).toEqual(['PLb', 'OLAK5uy_a']);
  });

  it('playlist names are trimmed and must be 1 to 100 characters', async () => {
    const l = new MockLibrary();
    const id = await l.playlistCreate('  Road trip ', []);
    expect((await l.playlistGet(id)).name).toBe('Road trip');
    await expect(l.playlistCreate('   ', [])).rejects.toBe('Playlist names must be 1 to 100 characters.');
    await expect(l.playlistCreate('x'.repeat(101), [])).rejects.toMatch(/1 to 100/);
    await expect(l.playlistRename(id, '')).rejects.toMatch(/1 to 100/);
    await expect(l.playlistRename(99, 'x')).rejects.toBe('That playlist no longer exists.');
  });

  it('adding skips songs already present and reports it', async () => {
    const l = new MockLibrary();
    const id = await l.playlistCreate('P', [t('a')]);
    expect(await l.playlistAdd(id, [t('a'), t('b'), t('b'), t('c')])).toEqual({ added: 2, skipped: 2, versions: [] });
    expect(await titles(l, id)).toEqual(['Title a', 'Title b', 'Title c']);
  });

  it('names an added song that looks like another version of one already there', async () => {
    const l = new MockLibrary();
    const song = { key: 'yt:s', title: 'A Thousand Miles', artist: 'Vanessa Carlton', durationMs: null, thumbnail: null };
    const id = await l.playlistCreate('P', [song]);
    const video = { ...song, key: 'yt:v', title: 'Vanessa Carlton - A Thousand Miles (Official Video)', artist: 'VanessaCarltonVEVO' };
    const other = { ...song, key: 'yt:o', title: 'White Houses' };
    expect((await l.playlistAdd(id, [video, other])).versions).toEqual([video.title]);
  });

  it('takes a new order, gives back the old one, and Undo of a removal keeps the entry as it was', async () => {
    const l = new MockLibrary();
    const id = await l.playlistCreate('P', [t('a'), t('b'), t('c')]);
    const before = (await l.playlistGet(id)).entries;
    const ids = before.map((e) => e.entryId);
    expect(await l.playlistSetOrder(id, [ids[2]!, 999, ids[0]!])).toEqual(ids);
    expect(await titles(l, id)).toEqual(['Title c', 'Title a', 'Title b']);
    await l.playlistSetOrder(id, ids);
    const removed = await l.playlistRemoveEntry(ids[1]!);
    expect(await l.playlistRestoreEntry(removed)).toBe(ids[1]);
    expect((await l.playlistGet(id)).entries).toEqual(before);
  });

  it('deleting a playlist returns a snapshot that restores it exactly', async () => {
    const l = new MockLibrary();
    const id = await l.playlistCreate('Keep', [t('a'), t('b')]);
    const snap = await l.playlistDelete(id);
    await expect(l.playlistGet(id)).rejects.toMatch(/no longer exists/);
    await l.playlistRestore(snap);
    expect(await titles(l, id)).toEqual(['Title a', 'Title b']);
  });

  it('removing an entry can be restored in place, and moving works like dragging', async () => {
    const l = new MockLibrary();
    const id = await l.playlistCreate('P', [t('a'), t('b'), t('c'), t('d')]);
    const entries = (await l.playlistGet(id)).entries;
    const removed = await l.playlistRemoveEntry(entries[1]!.entryId);
    expect(removed.position).toBe(1);
    expect(await titles(l, id)).toEqual(['Title a', 'Title c', 'Title d']);
    await l.playlistRestoreEntry(removed);
    expect(await titles(l, id)).toEqual(['Title a', 'Title b', 'Title c', 'Title d']);
    await l.playlistMoveEntry((await l.playlistGet(id)).entries[0]!.entryId, 2);
    expect(await titles(l, id)).toEqual(['Title b', 'Title c', 'Title a', 'Title d']);
  });

  it('clearing history can be undone and keeps newest-first order', async () => {
    const l = new MockLibrary();
    l.recordPlay(t('a'));
    l.recordPlay(t('b'));
    const before = await l.historyGet(10);
    const cleared = await l.historyClear();
    expect((await l.getLibrary()).historyCount).toBe(0);
    await l.historyUndoClear(cleared);
    expect(await l.historyGet(10)).toEqual(before);
  });

  it('removing one song from history forgets all its plays, can be undone, and an unknown song changes nothing', async () => {
    const l = new MockLibrary();
    // Each play gets its own time, as in real use, so the order after Undo is the order before.
    vi.useFakeTimers();
    for (const [n, at] of [['a', 1000], ['b', 2000], ['a', 3000]] as const) {
      vi.setSystemTime(at);
      l.recordPlay(t(n));
    }
    vi.useRealTimers();
    const before = await l.historyGet(10);
    const removed = await l.historyRemove(t('a').key);
    expect(removed).toHaveLength(2);
    expect((await l.historyGet(10)).map((h) => h.track.key)).toEqual([t('b').key]);
    const seen: number[] = [];
    const off = await l.onLibrary((s) => seen.push(s.revision));
    expect(await l.historyRemove(t('a').key)).toEqual([]);
    expect(seen).toEqual([]);
    off();
    await l.historyRestore(removed);
    expect(await l.historyGet(10)).toEqual(before);
  });

  it('every change notifies subscribers with a higher revision', async () => {
    const l = new MockLibrary();
    const seen: number[] = [];
    const off = await l.onLibrary((s) => seen.push(s.revision));
    await l.setLiked(t('a'), true);
    await l.playlistCreate('P', []);
    off();
    await l.setLiked(t('b'), true);
    expect(seen.length).toBe(2);
    expect(seen[1]!).toBeGreaterThan(seen[0]!);
  });

  it('home favours songs you play and like', async () => {
    const l = new MockLibrary();
    for (let i = 0; i < 3; i++) l.recordPlay(t('often'));
    await l.setLiked(t('liked'), true);
    l.recordPlay(t('once'));
    const h = await l.homeGet();
    expect(h.quickPicks.map((x) => x.key)).toEqual(['yt:often', 'yt:liked', 'yt:once']);
    expect(h.recent.map((x) => x.key)).toEqual(['yt:once', 'yt:often']);
    expect(h.likedCount).toBe(1);
  });

  it('makes the lists from listening by the Rust rules: counts, six months, newest first', async () => {
    const day = 86_400_000;
    const l = new MockLibrary();
    vi.useFakeTimers();
    try {
      const play = (n: string, at: number) => {
        vi.setSystemTime(at);
        l.recordPlay(t(n));
      };
      for (const at of [1, 2, 3]) play('a', at * day);
      play('b', 398 * day);
      play('b', 399 * day);
      play('c', 399 * day);
      vi.setSystemTime(10 * day);
      await l.setLiked(t('a'), true);
      vi.setSystemTime(20 * day);
      await l.setLiked(t('d'), true);
      vi.setSystemTime(400 * day);
      const lists = Object.fromEntries((await l.smartListsGet()).map((x) => [x.id, x.tracks.map((tr) => tr.title)]));
      expect(lists).toEqual({
        mostPlayed: ['Title a', 'Title b'],
        recentlyAdded: ['Title d', 'Title a'],
        likedUnplayed: ['Title d'],
        forgotten: ['Title a'],
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it('reviews a span by the Rust rules: the same plays, months and rankings as its test', async () => {
    const day = 86_400_000;
    const l = new MockLibrary();
    const song = (n: string, artist: string, album: string | null): TrackDto => ({ ...t(n), artist, durationMs: 200_000, ...(album ? { album: { title: album } } : {}) });
    const [a1, a2, b1, u1] = [song('a1', 'Ann', 'Blue'), song('a2', 'ann', 'Blue'), song('b1', 'Bob', null), song('u1', 'Unknown artist', 'Ghost')];
    vi.useFakeTimers();
    try {
      const plays: [TrackDto, number][] = [[a1, 5], [b1, 11], [a1, 12], [a2, 13], [a2, 21], [a2, 22], [u1, 35], [b1, 40]];
      for (const [track, at] of plays) {
        vi.setSystemTime(at * day);
        l.recordPlay(track);
      }
      const r = await l.reviewGet([10, 20, 30, 40].map((d) => d * day));
      expect([r.plays, r.songs, r.listenedMs, r.firstPlay]).toEqual([6, 4, 6 * 200_000, 5 * day]);
      expect(r.stretches.map((x) => x.plays)).toEqual([3, 2, 1]);
      const ranked = (v: typeof r.topSongs) => v.map((x) => [x.name, x.plays, x.track.key]);
      expect(ranked(r.topSongs)).toEqual([['Title a2', 3, 'yt:a2'], ['Title b1', 1, 'yt:b1'], ['Title a1', 1, 'yt:a1'], ['Title u1', 1, 'yt:u1']]);
      expect(ranked(r.topArtists)).toEqual([['Ann', 4, 'yt:a2'], ['Bob', 1, 'yt:b1']]);
      expect(ranked(r.topAlbums)).toEqual([['Blue', 4, 'yt:a2'], ['Ghost', 1, 'yt:u1']]);
    } finally {
      vi.useRealTimers();
    }
  });
});
