import { flushSync } from 'svelte';
import { describe, expect, it, vi } from 'vitest';

const GREEN = { primary: '#116622', secondary: '#224433' };
vi.mock('./color', () => ({
  knownCoverColors: (u: string) => (u === 'green' ? GREEN : undefined),
  coverColors: async () => null,
}));

import { coverColorsOf } from './covercolors.svelte';

describe('the colours of the cover shown', () => {
  it('are not left on a new cover that gives none', async () => {
    let url = $state<string | null>('green');
    let seen!: { readonly value: unknown };
    const stop = $effect.root(() => {
      seen = coverColorsOf(() => url);
    });
    flushSync();
    expect(seen.value).toEqual(GREEN);
    url = 'unreadable';
    flushSync();
    await Promise.resolve();
    await Promise.resolve();
    expect(seen.value).toBeNull();
    stop();
  });
});
