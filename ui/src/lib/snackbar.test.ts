import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { showNotice } from './actions';
import { snackbar, SnackbarStore } from './snackbar.svelte';

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('SnackbarStore', () => {
  it('shows a message and auto-dismisses it', () => {
    const s = new SnackbarStore();
    s.push('Added to queue');
    expect(s.items.map((i) => i.message)).toEqual(['Added to queue']);
    vi.advanceTimersByTime(4001);
    expect(s.items).toHaveLength(0);
  });
  it('keeps messages with an Undo action up longer', () => {
    const s = new SnackbarStore();
    s.push('Removed', { action: { label: 'Undo', run: () => {} } });
    vi.advanceTimersByTime(4001);
    expect(s.items).toHaveLength(1);
    vi.advanceTimersByTime(3000);
    expect(s.items).toHaveLength(0);
  });
  it('runs the action once and closes the snack', () => {
    const s = new SnackbarStore();
    const run = vi.fn();
    const id = s.push('Removed', { action: { label: 'Undo', run } });
    s.act(id);
    s.act(id);
    expect(run).toHaveBeenCalledTimes(1);
    expect(s.items).toHaveLength(0);
  });
  it('shows at most three at a time, newest last', () => {
    const s = new SnackbarStore();
    for (const m of ['a', 'b', 'c', 'd']) s.push(m);
    expect(s.items.map((i) => i.message)).toEqual(['b', 'c', 'd']);
  });
  it('the same plain message is not stacked twice: its timer starts again', () => {
    const s = new SnackbarStore();
    const a = s.push('Could not reach the network');
    vi.advanceTimersByTime(3000);
    const b = s.push('Could not reach the network');
    expect(b).toBe(a);
    expect(s.items).toHaveLength(1);
    vi.advanceTimersByTime(3000);
    expect(s.items).toHaveLength(1);
    vi.advanceTimersByTime(1100);
    expect(s.items).toHaveLength(0);
  });
  it('two messages with an Undo each stay separate', () => {
    const s = new SnackbarStore();
    s.push('Removed', { action: { label: 'Undo', run: () => {} } });
    s.push('Removed', { action: { label: 'Undo', run: () => {} } });
    expect(s.items).toHaveLength(2);
  });
  it('a snack waits while the pointer or focus is on it, then runs out its time', () => {
    const s = new SnackbarStore();
    const id = s.push('Added to queue');
    vi.advanceTimersByTime(2000);
    s.pause(id);
    vi.advanceTimersByTime(60_000);
    expect(s.items).toHaveLength(1);
    s.resume(id);
    vi.advanceTimersByTime(1900);
    expect(s.items).toHaveLength(1);
    vi.advanceTimersByTime(200);
    expect(s.items).toHaveLength(0);
  });

  describe('the time rail', () => {
    it('follows the timer: full and fresh for a new snack, the same length as its timeout', () => {
      const s = new SnackbarStore();
      const id = s.push('Removed', { action: { label: 'Undo', run: () => {} } });
      expect(s.rails[id]).toEqual({ ms: 7000, seq: 1, fresh: true, held: false });
      s.dismiss(id);
      expect(s.rails[id]).toBeUndefined();
    });
    it('is held with the snack and carries on (not fresh) over the time left, at least a second', () => {
      const s = new SnackbarStore();
      const id = s.push('Hello');
      vi.advanceTimersByTime(1000);
      s.pause(id);
      expect(s.rails[id]).toMatchObject({ held: true, seq: 1 });
      s.resume(id);
      expect(s.rails[id]).toEqual({ ms: 3000, seq: 2, fresh: false, held: false });
      vi.advanceTimersByTime(3001);
      expect(s.items).toHaveLength(0);
      expect(s.rails[id]).toBeUndefined();
    });
    it('starts full again when the same message is shown again', () => {
      const s = new SnackbarStore();
      const id = s.push('Could not load');
      s.push('Could not load');
      expect(s.rails[id]).toMatchObject({ seq: 2, fresh: true });
    });
  });
});

describe('a message from the app', () => {
  const url = 'https://www.last.fm/api/auth/?api_key=k&token=t';
  afterEach(() => {
    for (const s of [...snackbar.items]) snackbar.dismiss(s.id);
    vi.unstubAllGlobals();
  });

  it('shows plain text for ten seconds', () => {
    showNotice('A song was skipped.');
    expect(snackbar.items[0]!.action).toBeUndefined();
    vi.advanceTimersByTime(10_001);
    expect(snackbar.items).toHaveLength(0);
  });

  it('keeps a web address up long enough to use, and copies it', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    showNotice(`Last.fm: open this page to allow Pyxee: ${url}`);
    vi.advanceTimersByTime(60_000);
    expect(snackbar.items[0]!.action?.label).toBe('Copy link');
    snackbar.act(snackbar.items[0]!.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(writeText).toHaveBeenCalledWith(url);
    expect(snackbar.items.map((s) => s.message)).toEqual(['Link copied']);
  });

  it('puts the address back when it cannot be copied', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: () => Promise.reject(new Error('denied')) } });
    showNotice(`Open ${url}`);
    snackbar.act(snackbar.items[0]!.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(snackbar.items.map((s) => s.message)).toEqual([`Open ${url}`, 'Could not copy the link. Select it and copy it by hand.']);
  });
});
