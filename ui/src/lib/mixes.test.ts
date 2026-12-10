import { describe, expect, it } from 'vitest';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { TrackDto } from './bindings/TrackDto';
import { artistLine, buildMixes, together } from './mixes';

const NOW = Date.UTC(2026, 11, 8, 12);
const MIN = 60_000;
const t = (key: string, artist: string): TrackDto => ({ key, title: key, artist, durationMs: 180_000, thumbnail: null }) as TrackDto;
const play = (track: TrackDto, minutesAgo: number): HistoryItemDto => ({ track, playedAt: NOW - minutesAgo * MIN });

// Two sittings: one of Sān-Z and HOYO-MiX, one of Reol and Ado, a day apart.
const history: HistoryItemDto[] = [
  play(t('s1', 'Sān-Z'), 10),
  play(t('h1', 'HOYO-MiX'), 14),
  play(t('s2', 'Sān-Z & HOYO-MiX'), 18),
  play(t('s3', 'Sān-Z'), 22),
  play(t('h2', 'HOYO-MiX'), 26),
  play(t('s1', 'Sān-Z'), 30),
  play(t('r1', 'Reol'), 1500),
  play(t('a1', 'Ado'), 1504),
  play(t('r2', 'Reol'), 1508),
];

describe("Home's mixes, made from the history on this PC", () => {
  it('counts the artists played in the same sitting, and not across a long gap', () => {
    const pairs = together(history);
    expect(pairs.get('hoyo-mix\u0000sān-z')).toBe(1);
    expect(pairs.get('ado\u0000reol')).toBe(1);
    expect([...pairs.keys()].some((k) => k.includes('reol') && k.includes('sān-z'))).toBe(false);
  });

  it('builds one mix per group of artists you play together, led by the one you play most, named as the credits write them', () => {
    const mixes = buildMixes(history, [], NOW, '2026-12-08');
    expect(mixes.map((m) => m.lead)).toEqual(['Sān-Z']);
    expect(mixes[0]!.artists).toEqual(['Sān-Z', 'HOYO-MiX']);
    // Each song once, the one played most first (its cover is the mix's).
    expect(mixes[0]!.tracks[0]!.key).toBe('s1');
    expect(new Set(mixes[0]!.tracks.map((x) => x.key))).toEqual(new Set(['s1', 's2', 's3', 'h1', 'h2']));
  });

  it('counts liked songs, so a group with few plays can still make a mix', () => {
    const liked = [t('a2', 'Ado'), t('a3', 'Ado')];
    const mixes = buildMixes(history, liked, NOW, '2026-12-08');
    expect(mixes.map((m) => m.lead)).toEqual(['Sān-Z', expect.stringMatching(/^(Ado|Reol)$/)]);
    expect(new Set(mixes[1]!.tracks.map((x) => x.key))).toEqual(new Set(['r1', 'r2', 'a1', 'a2', 'a3']));
  });

  it('keeps the same order all day and changes it the next day', () => {
    const many = Array.from({ length: 12 }, (_, i) => play(t(`k${i}`, 'Sān-Z'), 10 + i));
    const order = (day: string) => buildMixes(many, [], NOW, day)[0]!.tracks.map((x) => x.key).join();
    expect(order('2026-12-08')).toBe(order('2026-12-08'));
    expect(order('2026-12-08')).not.toBe(order('2026-12-09'));
  });

  it('is made only of artists a song credits first', () => {
    const credits = [play(t('w1', 'Wren & Cole'), 10), play(t('w2', 'Wren & Cole'), 12), play(t('w3', 'Wren & Cole'), 14), play(t('w4', 'Wren & Cole'), 16)];
    const mixes = buildMixes(credits, [], NOW, '2026-12-08');
    expect(mixes.map((m) => m.lead)).toEqual(['Wren']);
    expect(mixes[0]!.artists).toEqual(['Wren']);
  });

  it('makes nothing from a history too short for a mix', () => {
    expect(buildMixes(history.slice(0, 2), [], NOW, '2026-12-08')).toEqual([]);
  });

  it('writes the artists as a line', () => {
    expect(artistLine(['A'])).toBe('A');
    expect(artistLine(['A', 'B'])).toBe('A and B');
    expect(artistLine(['A', 'B', 'C'])).toBe('A, B and C');
  });
});
