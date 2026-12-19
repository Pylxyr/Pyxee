import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { Backend } from '$lib/backend';
import { library } from '$lib/library.svelte';
import { local } from '$lib/local.svelte';
import { noLibrary } from '$lib/test-utils';
import LocalMusic from './LocalMusic.svelte';

const song = { key: 'file:/a/1.mp3', title: 'Blue', artist: 'Band', durationMs: 1000, thumbnail: null };

async function open() {
  const localTracks = vi.fn(async () => [song]);
  const localPlayAll = vi.fn(async () => {});
  await library.init({ ...noLibrary, localTracks, localPlayAll } as unknown as Backend);
  local.info = { revision: 1, folders: ['/a'], trackCount: 1, scanning: false, unreachable: [], picked: [], musicAccess: null };
  render(LocalMusic);
  await vi.waitFor(() => expect(localTracks).toHaveBeenCalledTimes(1));
  return { localTracks, localPlayAll };
}

describe('the songs on this PC', () => {
  afterEach(() => vi.useRealTimers());

  it('asks once a word is typed, not once per letter', async () => {
    const { localTracks } = await open();
    vi.useFakeTimers();
    const box = screen.getByRole('searchbox', { name: 'Search your songs' });
    for (const q of ['b', 'bl', 'blu', 'blue']) await fireEvent.input(box, { target: { value: q } });
    expect(localTracks).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(200);
    expect(localTracks).toHaveBeenCalledTimes(2);
    expect(localTracks).toHaveBeenLastCalledWith('blue');
  });

  it('plays every song that matches through the backend, not only the listed ones', async () => {
    const { localPlayAll } = await open();
    await fireEvent.click(await screen.findByRole('button', { name: 'Play all' }));
    await vi.waitFor(() => expect(localPlayAll).toHaveBeenCalledWith(''));
  });
});
