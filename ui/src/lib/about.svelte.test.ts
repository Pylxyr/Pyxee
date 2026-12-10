import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Backend } from './backend';
import { about, SETTLE_MS } from './about.svelte';

function fakeBackend() {
  const asked: string[] = [];
  const backend = {
    artistFind: vi.fn(async (name: string) => {
      asked.push(name);
      return name === 'Nobody' ? null : `id-${name}`;
    }),
    artistGet: vi.fn(async (id: string) => ({ id, name: id, about: `  About ${id}.  ` })),
  } as unknown as Backend;
  return { backend, asked };
}
const song = (artist: string, key = `yt:${artist}`) => ({ key, artist });

describe('the About tabs', () => {
  beforeEach(() => {
    about.reset();
    vi.useFakeTimers();
  });
  afterEach(() => vi.useRealTimers());

  it('asks for the artist a moment after the song changes, and only for the one that stays', async () => {
    const { backend, asked } = fakeBackend();
    const stop = about.want(backend, song('Skipped'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS / 2);
    stop();
    about.want(backend, song('Alma Vey'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 100);
    expect(asked).toEqual(['Alma Vey']);
    expect(about.of('Alma Vey')).toEqual({ name: 'Alma Vey', id: 'id-Alma Vey', about: 'About id-Alma Vey.' });
    expect(about.of('Skipped')).toBeNull();
  });

  it('asks once per artist, however many tabs want it, and nothing for a song on this device or without a backend', async () => {
    const { backend, asked } = fakeBackend();
    about.want(backend, song('Marlow'));
    about.want(backend, song('Marlow', 'yt:other'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 100);
    about.want(backend, song('Marlow'));
    about.want(backend, song('Lowtide', 'file:C:/Music/a.flac'));
    about.want(null, song('Harbor Lines'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 100);
    expect(asked).toEqual(['Marlow']);
    expect(about.of('Lowtide')).toBeNull();
  });

  it('knows when YouTube Music has no artist by that name', async () => {
    const { backend } = fakeBackend();
    about.want(backend, song('Nobody'));
    await vi.advanceTimersByTimeAsync(SETTLE_MS + 100);
    expect(about.of('Nobody')).toEqual({ name: 'Nobody', id: null, about: null });
  });
});
