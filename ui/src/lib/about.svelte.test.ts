import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Backend } from './backend';
import { about } from './about.svelte';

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

describe('the Now playing panel\'s About text', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    about.follow(null, null);
    vi.useRealTimers();
  });

  it('asks for the artist a moment after the song changes, and only for the one that stays', async () => {
    const { backend, asked } = fakeBackend();
    about.follow(backend, song('Skipped'));
    about.follow(backend, song('Alma Vey'));
    await vi.advanceTimersByTimeAsync(1000);
    expect(asked).toEqual(['Alma Vey']);
    expect(about.current).toEqual({ name: 'Alma Vey', id: 'id-Alma Vey', about: 'About id-Alma Vey.' });
  });

  it('asks once per artist, and nothing for a song on this PC or with the panel hidden', async () => {
    const { backend, asked } = fakeBackend();
    about.follow(backend, song('Marlow'));
    await vi.advanceTimersByTimeAsync(1000);
    about.follow(backend, song('Nova Fen'));
    await vi.advanceTimersByTimeAsync(1000);
    about.follow(backend, song('Marlow', 'yt:other'));
    await vi.advanceTimersByTimeAsync(0);
    expect(about.current?.name).toBe('Marlow');
    about.follow(backend, song('Lowtide', 'file:C:/Music/a.flac'));
    about.follow(null, song('Harbor Lines'));
    await vi.advanceTimersByTimeAsync(1000);
    expect(asked).toEqual(['Marlow', 'Nova Fen']);
    expect(about.current).toBeNull();
  });

  it('shows nothing for a name YouTube Music has no artist for', async () => {
    const { backend } = fakeBackend();
    about.follow(backend, song('Nobody'));
    await vi.advanceTimersByTimeAsync(1000);
    expect(about.current).toEqual({ name: 'Nobody', id: null, about: null });
  });
});
