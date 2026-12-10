import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { ExploreShelfDto } from './bindings/ExploreShelfDto';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import { artistNames, creditedArtists, dayKey, genreOf, listening, pageArtists, pagePlaylists, pickFeatured, scoreGenres, seededOrder, type GenrePage } from './featured';

const DAY = 86_400_000;
const NOW = Date.UTC(2026, 11, 8, 12);
const play = (artist: string, daysAgo: number): HistoryItemDto => ({
  track: { key: `yt:${artist}:${daysAgo}`, title: 'Song', artist, durationMs: 200_000, thumbnail: null },
  playedAt: NOW - daysAgo * DAY,
});
const pl = (id: string) => ({ id, title: `List ${id}`, subtitle: 'Playlist', thumbnail: null });
const page = (title: string, artists: string[], ids: string[]): GenrePage => ({ title, params: title, artists, playlists: ids.map(pl) });

describe('featured playlists (worked out on this PC)', () => {
  it('splits a credit into its artists', () => {
    expect(artistNames('YOASOBI, Ado & LiSA feat. Aimer')).toEqual(['yoasobi', 'ado', 'lisa', 'aimer']);
    expect(artistNames('Simon & Garfunkel')).toEqual(['simon', 'garfunkel']);
  });

  it("reads a genre page's artists and playlists, each once", () => {
    const shelves: ExploreShelfDto[] = [
      { kind: 'songs', id: 's', title: 'Songs', tracks: [{ key: 'a', title: 'x', artist: 'Ado', durationMs: null, thumbnail: null }] },
      { kind: 'playlists', id: 'p', title: 'Lists', playlists: [{ id: '1', title: 'One', subtitle: 'Playlist • LiSA, Aimer', thumbnail: null }, { id: '1', title: 'One', subtitle: '', thumbnail: null }] },
    ];
    expect(pageArtists(shelves).sort()).toEqual(['ado', 'aimer', 'lisa']);
    expect(pagePlaylists(shelves).map((p) => p.id)).toEqual(['1']);
  });

  it('weighs what you played lately more than what you played long ago', () => {
    const heard = listening([play('Ado', 0), play('Ado', 0), play('Queen', 60), play('Queen', 60), play('Queen', 60)], NOW);
    expect(heard.get('ado')).toBeCloseTo(2);
    expect(heard.get('queen')!).toBeLessThan(0.3);
  });

  it('puts the genres you play first, then the one of the song playing now ahead of them, and rotates by day', () => {
    const pages = [page('Rock', ['queen'], ['r1', 'r2', 'r3']), page('J-Pop', ['ado', 'yoasobi'], ['j1', 'j2', 'j3']), page('Jazz', ['miles davis'], ['z1', 'z2'])];
    const heard = listening([play('Ado', 1), play('YOASOBI', 2), play('Queen', 3)], NOW);
    const scores = scoreGenres(pages, heard);
    expect(scores.get('J-Pop')!).toBeGreaterThan(scores.get('Rock')!);
    expect(scores.get('Jazz')).toBe(0);

    const today = pickFeatured(pages, scores, null, '2026-12-08', 6);
    expect(today.map((f) => f.genre).slice(0, 3)).toEqual(['J-Pop', 'Rock', 'Jazz']);
    expect(today[0]!.reason).toBe('Because you play J-Pop');
    expect(today.find((f) => f.genre === 'Jazz')!.reason).toBe('Today in Jazz');
    expect(today[0]!.matched).toBe(true);
    expect(today.find((f) => f.genre === 'Jazz')!.matched).toBe(false);
    expect(new Set(today.map((f) => f.playlist.id)).size).toBe(today.length);
    // The same all day, another choice of playlists on another day.
    expect(pickFeatured(pages, scores, null, '2026-12-08', 6)).toEqual(today);
    const days = ['2026-12-09', '2026-12-10', '2026-12-11', '2026-12-12'].map((d) => pickFeatured(pages, scores, null, d, 3).map((f) => f.playlist.id).join());
    expect(new Set([today.slice(0, 3).map((f) => f.playlist.id).join(), ...days]).size).toBeGreaterThan(1);

    // Playing a song of a genre's artist puts that genre first.
    const current = genreOf(pages, 'Miles Davis', heard);
    expect(current).toBe('Jazz');
    const now = pickFeatured(pages, scores, current, '2026-12-08', 3);
    expect(now[0]!.genre).toBe('Jazz');
    expect(now[0]!.reason).toBe("Like what's playing: Jazz");
  });

  it('with no history yet still offers a few genres, in an order of the day', () => {
    const pages = [page('A', [], ['a']), page('B', [], ['b']), page('C', [], ['c'])];
    const picks = pickFeatured(pages, scoreGenres(pages, new Map()), null, '2026-12-08', 10);
    expect(picks.map((f) => f.playlist.id).sort()).toEqual(['a', 'b', 'c']);
    expect(seededOrder([1, 2, 3, 4, 5], 'x')).toEqual(seededOrder([1, 2, 3, 4, 5], 'x'));
  });

  it('changes the day at local midnight', () => {
    expect(dayKey(new Date(2026, 0, 5, 23, 59))).toBe('2026-01-05');
    expect(dayKey(new Date(2026, 0, 6, 0, 1))).toBe('2026-01-06');
  });
});

describe('creditedArtists (shared cases with credits.rs)', () => {
  const cases = (JSON.parse(readFileSync(resolve(process.cwd(), 'src/lib/credits.cases.json'), 'utf8')) as { cases: [string, string[]][] }).cases;
  it.each(cases)('%j', (credit, want) => expect(creditedArtists(credit)).toEqual(want));
});
