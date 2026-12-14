import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import LyricsPanel from './LyricsPanel.svelte';
import { EMPTY_STATE, player } from '$lib/player.svelte';
import { lyricsStore } from '$lib/lyrics.svelte';

const track = { key: 'k1', title: 'T', artist: 'A', durationMs: 60_000, thumbnail: null };
const lines = [
  { timeMs: 1_000, text: 'one' },
  { timeMs: 2_500, text: 'two' },
  { timeMs: 4_000, text: 'three' },
];

function show(transport: 'playing' | 'paused', positionMs: number) {
  player.state = {
    ...EMPTY_STATE,
    seq: 1,
    transport: transport === 'playing' ? { state: 'playing', id: 1 } : { state: 'paused', id: 1, loaded: true },
    audible: 1,
    current: 1,
    positionMs,
    queue: [{ id: 1, origin: 'user', track }],
  };
  lyricsStore.state = { kind: 'ready', key: 'k1', lyrics: { kind: 'synced', lines } };
}
const current = (c: HTMLElement) => c.querySelector('[data-current="true"]')?.textContent?.trim();

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.useRealTimers();
  player.state = EMPTY_STATE;
  lyricsStore.state = { kind: 'idle' };
});

describe('the lyric line being sung', () => {
  it('changes at its own time between the once-a-second position reports', async () => {
    show('playing', 1_000); // the last report: 1.0 s, line "one"
    const { container } = render(LyricsPanel, { active: true });
    flushSync();
    expect(current(container)).toBe('one');
    // No report arrives. The next line starts at 2.5 s: 1.5 s from the report.
    await vi.advanceTimersByTimeAsync(1_400);
    flushSync();
    expect(current(container)).toBe('one');
    await vi.advanceTimersByTimeAsync(150);
    flushSync();
    expect(current(container)).toBe('two');
    // The next report (2.55 s) arrives; the line after it starts at 4 s, 1.45 s later.
    show('playing', 2_550);
    flushSync();
    await vi.advanceTimersByTimeAsync(1_400);
    flushSync();
    expect(current(container)).toBe('two');
    await vi.advanceTimersByTimeAsync(100);
    flushSync();
    expect(current(container)).toBe('three');
  });

  it('does not keep timing off an old clock when the reports have stopped', async () => {
    show('playing', 1_000);
    render(LyricsPanel, { active: true });
    flushSync();
    await vi.advanceTimersByTimeAsync(10_000); // no report for 10 s: the window was asleep
    flushSync();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('sets no timer while paused', () => {
    show('paused', 1_000);
    render(LyricsPanel, { active: true });
    flushSync();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('recenters a paused line on resize while respecting manual scrolling', () => {
    let resize!: () => void;
    const disconnect = vi.fn();
    vi.stubGlobal('ResizeObserver', class {
      constructor(callback: () => void) { resize = callback; }
      observe() {}
      disconnect = disconnect;
    });
    try {
      show('paused', 2_500);
      const { container, unmount } = render(LyricsPanel, { active: true });
      flushSync();
      const box = container.querySelector<HTMLElement>('[data-testid="lyrics"]')!;
      const line = box.querySelector<HTMLElement>('[data-current="true"]')!;
      const scroll = vi.fn();
      box.scrollTo = scroll;
      Object.defineProperty(box, 'clientHeight', { value: 300 });
      line.getBoundingClientRect = () => new DOMRect(0, 420, 200, 60);
      resize();
      expect(scroll).toHaveBeenCalledWith({ top: 300, behavior: 'instant' });
      box.dispatchEvent(new Event('wheel', { bubbles: true }));
      resize();
      expect(scroll).toHaveBeenCalledTimes(1);
      unmount();
      expect(disconnect).toHaveBeenCalled();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('motion that follows the song', () => {
  function sing(transport: 'playing' | 'paused', positionMs: number, sungLines: { timeMs: number; text: string; words?: { timeMs: number; text: string }[] }[]) {
    show(transport, positionMs);
    lyricsStore.state = { kind: 'ready', key: 'k1', lyrics: { kind: 'synced', lines: sungLines } };
  }

  it('sweeps the word being sung over its own length, from as far into it as the song already is', () => {
    sing('playing', 1_300, [
      { timeMs: 1_000, text: 'hello there', words: [{ timeMs: 1_000, text: 'hello ' }, { timeMs: 1_800, text: 'there' }] },
      { timeMs: 2_400, text: 'next' },
    ]);
    const { container } = render(LyricsPanel, { active: true });
    flushSync();
    const word = container.querySelector<HTMLElement>('[data-sweeping]')!;
    expect(word.textContent).toBe('hello ');
    expect(word.style.getPropertyValue('--wd')).toBe('800ms'); // until the next word
    expect(word.style.getPropertyValue('--into')).toBe('-300ms'); // the song was 0.3 s into it
    expect(container.querySelector('[data-testid="lyrics"]')!.hasAttribute('data-paused')).toBe(false);
  });

  it('shows a breath across an instrumental gap of two seconds or more, held while paused', () => {
    sing('paused', 5_000, [
      { timeMs: 1_000, text: 'one' },
      { timeMs: 4_000, text: '' },
      { timeMs: 12_000, text: 'back' },
    ]);
    const { container } = render(LyricsPanel, { active: true });
    flushSync();
    const breath = container.querySelector<HTMLElement>('[data-testid="breath"]')!;
    expect(breath.style.getPropertyValue('--gap')).toBe('8000ms');
    expect(breath.style.getPropertyValue('--into')).toBe('-1000ms');
    expect(breath.querySelectorAll('i')).toHaveLength(3);
    expect(container.querySelector('[data-testid="lyrics"]')!.hasAttribute('data-paused')).toBe(true);
  });

  it('keeps the plain note for a gap too short to breathe in', () => {
    sing('playing', 4_200, [
      { timeMs: 4_000, text: '' },
      { timeMs: 5_000, text: 'soon' },
    ]);
    const { container } = render(LyricsPanel, { active: true });
    flushSync();
    expect(container.querySelector('[data-testid="breath"]')).toBeNull();
    expect(current(container)).toBe('♪');
  });
});
