import { describe, expect, it } from 'vitest';
import { fold, shownAlbums, shownArtists, sortName } from './albums';
import type { AlbumSummaryDto } from './bindings/AlbumSummaryDto';

const album = (title: string, artist: string, year: number | null, source: 'device' | 'saved' = 'device'): AlbumSummaryDto => ({
  key: `${source}:${artist}/${title}`, title, artist, year, thumbnail: null, songCount: 1, durationMs: 0, addedAt: 0, source, releaseId: null,
});

describe('Library albums', () => {
  const all = [
    album('The Wall', 'Pink Floyd', 1979),
    album('Animals', 'Pink Floyd', 1977),
    album('Album 10', 'The Beatles', null, 'saved'),
    album('Album 9', 'Beyoncé', 2016, 'saved'),
  ];
  const titles = (a: AlbumSummaryDto[]) => a.map((x) => x.title);

  it('files names without a leading article, and finds them with or without accents', () => {
    expect(sortName('The Beatles')).toBe('Beatles');
    expect(sortName('A Tribe Called Quest')).toBe('Tribe Called Quest');
    expect(sortName('The')).toBe('The');
    expect(fold('Beyoncé')).toBe('beyonce');
  });

  it('keeps the newest first, or sorts by title, artist or year', () => {
    expect(titles(shownAlbums(all, 'added', 'all', ''))).toEqual(['The Wall', 'Animals', 'Album 10', 'Album 9']);
    // Numbers in order (9 before 10), "The Wall" under W.
    expect(titles(shownAlbums(all, 'title', 'all', ''))).toEqual(['Album 9', 'Album 10', 'Animals', 'The Wall']);
    // The Beatles under B, after Beyoncé; an artist's albums oldest first.
    expect(titles(shownAlbums(all, 'artist', 'all', ''))).toEqual(['Album 10', 'Album 9', 'Animals', 'The Wall']);
    // The newest year first, none last.
    expect(titles(shownAlbums(all, 'year', 'all', ''))).toEqual(['Album 9', 'The Wall', 'Animals', 'Album 10']);
  });

  it('filters by where the album is and by a word of its title or artist', () => {
    expect(titles(shownAlbums(all, 'added', 'saved', ''))).toEqual(['Album 10', 'Album 9']);
    expect(titles(shownAlbums(all, 'added', 'device', 'floyd'))).toEqual(['The Wall', 'Animals']);
    expect(titles(shownAlbums(all, 'added', 'all', 'BEYONCE'))).toEqual(['Album 9']);
  });

  it('does not reorder the list it was given', () => {
    const copy = [...all];
    shownAlbums(all, 'title', 'all', '');
    expect(all).toEqual(copy);
  });
});

describe('Library artists', () => {
  const a = (name: string, songCount: number, addedAt: number) => ({ key: `artist:${name.toLowerCase()}`, name, songCount, addedAt, thumbnail: null, onDevice: false });
  const list = [a('The Zephyrs', 5, 1), a('Björk', 3, 9), a('ABBA', 3, 4)];
  const names = (xs: { name: string }[]) => xs.map((x) => x.name);
  it('keeps the most songs first, sorts by name as shops file them, or the newest first', () => {
    expect(names(shownArtists([...list], 'songs', ''))).toEqual(['The Zephyrs', 'Björk', 'ABBA']);
    expect(names(shownArtists([...list], 'name', ''))).toEqual(['ABBA', 'Björk', 'The Zephyrs']);
    expect(names(shownArtists([...list], 'added', ''))).toEqual(['Björk', 'ABBA', 'The Zephyrs']);
  });
  it('finds a name in any case and without its accents', () => {
    expect(names(shownArtists([...list], 'songs', 'BJORK'))).toEqual(['Björk']);
    expect(names(shownArtists([...list], 'songs', 'nobody'))).toEqual([]);
  });
});
