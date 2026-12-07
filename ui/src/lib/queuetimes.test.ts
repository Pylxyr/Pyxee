import { describe, expect, it } from 'vitest';
import { endOffset, startOffsets } from './queuetimes';

const e = (id: number, durationMs: number | null) => ({ id, track: { durationMs } });

describe('queue timeline', () => {
  it('adds the lengths up in play order, starting from what is left of the song playing now', () => {
    const up = [e(7, 200_000), e(3, 180_000), e(9, 60_000)];
    expect([...startOffsets(up, 50_000)]).toEqual([[7, 50_000], [3, 250_000], [9, 430_000]]);
    expect(endOffset(up, 50_000)).toBe(490_000);
  });

  it('says nothing past a song of unknown length', () => {
    const up = [e(1, 100_000), e(2, null), e(3, 100_000)];
    expect([...startOffsets(up, 0)]).toEqual([[1, 0], [2, 100_000], [3, null]]);
    expect(endOffset(up, 0)).toBeNull();
    expect(startOffsets(up, null).get(1)).toBeNull();
  });

  it('ends when the current song ends with nothing after it, and never counts below zero', () => {
    expect(endOffset([], 30_000)).toBe(30_000);
    expect(startOffsets([e(1, 1000)], -500).get(1)).toBe(0);
  });
});
