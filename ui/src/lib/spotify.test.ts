import { expect, it } from 'vitest';
import { MockBackend } from './mock';
import { SpotifyStore } from './spotify.svelte';

it('discards delayed authorization and playlists when disconnected', async () => {
  const store = new SpotifyStore();
  const backend = new MockBackend();
  backend.spotify.connected = true;
  await store.init(backend);
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => { finish = resolve; });
  backend.spotifyConnect = async () => { await wait; return { ...backend.spotify, connected: true }; };
  backend.spotifyPlaylists = async () => { await wait; return backend.spotifyLists; };
  const connect = store.connect('a'.repeat(32));
  const playlists = store.loadPlaylists();
  await store.disconnect();
  finish();
  expect(await connect).toBe(false);
  await playlists;
  expect(store.status.connected).toBe(false);
  expect(store.busy).toBe(false);
  expect(store.playlists).toEqual([]);
  expect(store.playlistsStatus).toBe('idle');
});

it('reports unsuccessful credential deletion and permits retry', async () => {
  const store = new SpotifyStore();
  const backend = new MockBackend();
  backend.spotify.connected = true;
  await store.init(backend);
  const retry = backend.spotifyDisconnect.bind(backend);
  backend.spotifyDisconnect = async () => { throw new Error('locked'); };
  await store.disconnect();
  expect(store.error).toContain('locked');
  expect(store.status.connected).toBe(true);
  backend.spotifyDisconnect = retry;
  await store.disconnect();
  expect(store.status.connected).toBe(false);
  expect(store.error).toBeNull();
});
