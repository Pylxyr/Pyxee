import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Backend } from './backend';
import { FeaturedStore } from './featured.svelte';

const KEY = 'pyxee.featured';

function fakeBackend(failing: string[] = []) {
  const shelves = (params: string) => [{ kind: 'playlists', title: 'Playlists', playlists: [{ id: `pl-${params}`, title: `Best of ${params}`, subtitle: '', thumbnail: null }] }];
  return {
    historyGet: vi.fn(async () => []),
    likedGet: vi.fn(async () => []),
    genresGet: vi.fn(async () => [
      { title: 'Pop', params: 'pop' },
      { title: 'Jazz', params: 'jazz' },
    ]),
    genreGet: vi.fn(async (params: string) => {
      if (failing.includes(params)) throw { kind: 'offline', message: 'offline' };
      return shelves(params);
    }),
  };
}
const asBackend = (b: ReturnType<typeof fakeBackend>) => b as unknown as Backend;

describe("Home's featured playlists", () => {
  beforeEach(() => localStorage.removeItem(KEY));

  it('reads the genre pages once a day, keeps them on this PC, and reads the history every time', async () => {
    const b = fakeBackend();
    const store = new FeaturedStore();
    const monday = new Date(2026, 11, 7, 9);
    await store.refresh(asBackend(b), monday);
    expect(store.status).toBe('ready');
    expect(store.pages.map((p) => p.title).sort()).toEqual(['Jazz', 'Pop']);
    expect(JSON.parse(localStorage.getItem(KEY)!).pages).toHaveLength(2);
    await store.refresh(asBackend(b), new Date(2026, 11, 7, 22));
    expect(b.genresGet).toHaveBeenCalledTimes(1);
    expect(b.genreGet).toHaveBeenCalledTimes(2);
    expect(b.historyGet).toHaveBeenCalledTimes(2);
    // A new store (the app opened again) the same day uses what was kept, and asks nothing.
    const again = new FeaturedStore();
    expect(again.pages).toHaveLength(2);
    await again.refresh(asBackend(b), new Date(2026, 11, 7, 23));
    expect(b.genresGet).toHaveBeenCalledTimes(1);
    // The next day the pages are read again.
    await again.refresh(asBackend(b), new Date(2026, 11, 8, 8));
    expect(b.genresGet).toHaveBeenCalledTimes(2);
  });

  it('leaves out a genre that cannot be read, and keeps nothing when none can', async () => {
    const some = new FeaturedStore();
    await some.refresh(asBackend(fakeBackend(['jazz'])));
    expect(some.pages.map((p) => p.title)).toEqual(['Pop']);
    localStorage.removeItem(KEY);
    const none = new FeaturedStore();
    await none.refresh(asBackend(fakeBackend(['pop', 'jazz'])));
    expect(none.status).toBe('error');
    expect(none.pages).toEqual([]);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it('picks playlists from the kept pages', async () => {
    const store = new FeaturedStore();
    await store.refresh(asBackend(fakeBackend()));
    expect(store.picks(null).map((f) => f.playlist.id).sort()).toEqual(['pl-jazz', 'pl-pop']);
  });
});
