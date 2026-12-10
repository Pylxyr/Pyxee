import { describe, expect, it } from 'vitest';
import type { PlaylistEntryDto } from './bindings/PlaylistEntryDto';
import { sortedEntryIds } from './playlist-sort';

const e = (entryId: number, title: string, artist: string, extra: { album?: string; ms?: number | null; added?: number | null } = {}): PlaylistEntryDto => ({
  entryId,
  track: { key: `yt:${entryId}`, title, artist, durationMs: extra.ms ?? null, thumbnail: null, ...(extra.album ? { album: { title: extra.album } } : {}) },
  addedAt: extra.added ?? null,
});

describe('sortedEntryIds', () => {
  it('sorts titles as a reader would: case and accents aside, numbers by value', () => {
    const list = [e(1, 'track 10', 'A'), e(2, 'Élan', 'A'), e(3, 'Track 2', 'A'), e(4, 'elan', 'B'), e(5, 'apple', 'A')];
    expect(sortedEntryIds(list, 'title')).toEqual([5, 2, 4, 3, 1]);
  });

  it('files "The" bands under their name and keeps an album in its order', () => {
    const list = [
      e(1, 'Something', 'The Beatles', { album: 'Abbey Road' }),
      e(2, 'Come Together', 'The Beatles', { album: 'Abbey Road' }),
      e(3, 'Airbag', 'Radiohead', { album: 'OK Computer' }),
      e(4, 'Help!', 'The Beatles', { album: 'Help!' }),
      e(5, 'Song', 'ABBA'),
    ];
    expect(sortedEntryIds(list, 'artist')).toEqual([5, 1, 2, 4, 3]);
    // By album: songs with no album go last.
    expect(sortedEntryIds(list, 'album')).toEqual([1, 2, 4, 3, 5]);
  });

  it('puts unknown lengths last and sorts by when songs were added, old entries counting as oldest', () => {
    const list = [e(1, 'a', 'x', { ms: 300, added: 50 }), e(2, 'b', 'x', { ms: null, added: null }), e(3, 'c', 'x', { ms: 100, added: 90 }), e(4, 'd', 'x', { ms: 200, added: 50 })];
    expect(sortedEntryIds(list, 'length')).toEqual([3, 4, 1, 2]);
    expect(sortedEntryIds(list, 'added-new')).toEqual([3, 4, 1, 2]);
    expect(sortedEntryIds(list, 'added-old')).toEqual([2, 1, 4, 3]);
  });

  it('changes nothing when sorted twice', () => {
    const list = [e(1, 'b', 'x'), e(2, 'a', 'x'), e(3, 'a', 'x')];
    const once = sortedEntryIds(list, 'title');
    const byId = new Map(list.map((x) => [x.entryId, x]));
    expect(sortedEntryIds(once.map((id) => byId.get(id)!), 'title')).toEqual(once);
    expect(once).toEqual([2, 3, 1]);
  });
});
