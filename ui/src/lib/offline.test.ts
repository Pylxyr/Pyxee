import { describe, expect, it } from 'vitest';
import { offlineDownloading, offlineLine, playlistList } from './offline.svelte';
import type { OfflineDto } from './bindings/OfflineDto';

const status = (over: Partial<OfflineDto>, kept = 4, songs = 10): OfflineDto => ({
  lists: [{ list: 'playlist:3', songs, kept }],
  state: 'ready',
  current: null,
  failed: 0,
  ...over,
});

describe('a kept list says how much of it is here and why the rest is not', () => {
  it('says nothing for a list that is not kept', () => {
    expect(offlineLine(null, 'liked')).toBeNull();
    expect(offlineLine(status({}), 'liked')).toBeNull();
    expect(playlistList(3)).toBe('playlist:3');
  });

  it('whole, empty, or only local songs', () => {
    expect(offlineLine(status({}, 10), 'playlist:3')).toBe('Kept offline: all 10 songs are on this device.');
    expect(offlineLine(status({}, 1, 1), 'playlist:3')).toBe('Kept offline: its song is on this device.');
    expect(offlineLine(status({}, 0, 0), 'playlist:3')).toBe('Kept offline. Nothing here needs downloading.');
  });

  it('names what holds the rest back', () => {
    expect(offlineLine(status({ state: 'downloading' }), 'playlist:3')).toBe('4 of 10 songs kept offline.');
    expect(offlineLine(status({ state: 'metered' }), 'playlist:3')).toContain('wait for Wi-Fi');
    expect(offlineLine(status({ state: 'full' }), 'playlist:3')).toContain('raise the limit');
    expect(offlineLine(status({ failed: 2 }), 'playlist:3')).toContain('tried again later');
    expect(offlineLine(status({ state: 'cacheOff' }), 'playlist:3')).toContain('offline songs are off');
  });

  it('shows a bar only while this list is downloading', () => {
    expect(offlineDownloading(status({ state: 'downloading' }), 'playlist:3')).toBe(true);
    expect(offlineDownloading(status({ state: 'downloading' }, 10), 'playlist:3')).toBe(false);
    expect(offlineDownloading(status({ state: 'metered' }), 'playlist:3')).toBe(false);
    expect(offlineDownloading(status({ state: 'downloading' }), 'liked')).toBe(false);
  });
});
