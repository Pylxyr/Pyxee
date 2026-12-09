import { describe, expect, it } from 'vitest';
import { artistOf, count, formatProgress, formatTime, hueFor, songs, titleOf } from './format';

describe('formatTime', () => {
  it('formats minutes and seconds', () => {
    expect(formatTime(0)).toBe('0:00');
    expect(formatTime(83_000)).toBe('1:23');
    expect(formatTime(59_999)).toBe('0:59');
  });
  it('adds hours when needed', () => {
    expect(formatTime(3_725_000)).toBe('1:02:05');
  });
  it('shows a placeholder for unknown durations', () => {
    expect(formatTime(null)).toBe('–:––');
    expect(formatTime(undefined)).toBe('–:––');
    expect(formatTime(-5)).toBe('–:––');
    expect(formatTime(Number.NaN)).toBe('–:––');
  });
});

describe('hueFor', () => {
  it('is stable and in range', () => {
    expect(hueFor('demo:1')).toBe(hueFor('demo:1'));
    for (const k of ['a', 'demo:2', 'yt:abcdef']) {
      const h = hueFor(k);
      expect(h).toBeGreaterThanOrEqual(0);
      expect(h).toBeLessThan(360);
    }
  });
});

describe('formatProgress', () => {
  it('shows elapsed and total when the length is known', () => {
    expect(formatProgress(42_000, 225_000)).toBe('0:42 / 3:45');
  });
  it('shows only the elapsed time when the length is unknown, never a dead placeholder', () => {
    expect(formatProgress(42_000, null)).toBe('0:42');
    expect(formatProgress(42_000, undefined)).toBe('0:42');
    expect(formatProgress(42_000, 0)).toBe('0:42');
  });
});

describe('titleOf and artistOf', () => {
  it('show what the song has', () => {
    expect(titleOf({ title: 'Neon Harbor' })).toBe('Neon Harbor');
    expect(artistOf({ artist: 'Lowtide' })).toBe('Lowtide');
  });

  it('give a song without a title or artist a readable stand-in', () => {
    expect(titleOf({ title: '' })).toBe('Untitled');
    expect(titleOf({ title: '   ' })).toBe('Untitled');
    expect(artistOf({ artist: '' })).toBe('Unknown artist');
  });
});

describe('count', () => {
  it('puts the noun in the plural unless the count is one', () => {
    expect(count(0, 'song')).toBe('0 songs');
    expect(count(1, 'song')).toBe('1 song');
    expect(count(2, 'play')).toBe('2 plays');
    expect(count(3, 'saved song does', 'saved songs do')).toBe('3 saved songs do');
    expect(songs(1)).toBe('1 song');
    expect(songs(12)).toBe('12 songs');
  });
});
