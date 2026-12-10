import type { AlbumSummaryDto } from './bindings/AlbumSummaryDto';
import type { ArtistSummaryDto } from './bindings/ArtistSummaryDto';
import type { AlbumSort, ArtistSort } from './prefs.svelte';

/** Which albums Library's Albums shows: all, those of saved songs, or those of the songs on this device. */
export type AlbumFilter = 'all' | 'saved' | 'device';

/** A name as it sorts: without a leading "The", "A" or "An", as record shops file them ("The Beatles" under B). */
export function sortName(name: string): string {
  const n = name.trim();
  const m = /^(the|a|an)\s+(\S.*)$/i.exec(n);
  return m ? m[2]! : n;
}

/** Letters without case or accents, to find "Beyoncé" by typing "beyonce". */
export function fold(s: string): string {
  return s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true });
const byName = (a: string, b: string) => collator.compare(sortName(a), sortName(b));

/**
 * The albums to show, in order. `albums` arrives the most recently added first, which `added` keeps. `title` and `artist`
 * go from A to Z (an artist's albums oldest first, as a discography reads); `year` puts the newest first and those
 * without a year last. `query` matches the title or the artist, in any case and with or without accents.
 */
export function shownAlbums(albums: AlbumSummaryDto[], sort: AlbumSort, filter: AlbumFilter, query: string): AlbumSummaryDto[] {
  const q = fold(query.trim());
  const shown = albums.filter((a) => (filter === 'all' || a.source === filter) && (!q || fold(a.title).includes(q) || fold(a.artist).includes(q)));
  const title = (a: AlbumSummaryDto, b: AlbumSummaryDto) => byName(a.title, b.title) || collator.compare(a.artist, b.artist);
  switch (sort) {
    case 'title':
      return shown.sort(title);
    case 'artist':
      return shown.sort((a, b) => byName(a.artist, b.artist) || (a.year ?? 9999) - (b.year ?? 9999) || title(a, b));
    case 'year':
      return shown.sort((a, b) => (b.year ?? -1) - (a.year ?? -1) || title(a, b));
    default:
      return shown;
  }
}

/**
 * The artists to show, in order. `artists` arrives with the most songs first, which `songs` keeps. `name` goes from A to
 * Z as record shops file them; `added` puts the artist of the newest song first. `query` matches the name in any case
 * and with or without accents.
 */
export function shownArtists(artists: ArtistSummaryDto[], sort: ArtistSort, query: string): ArtistSummaryDto[] {
  const q = fold(query.trim());
  const shown = artists.filter((a) => !q || fold(a.name).includes(q));
  if (sort === 'name') return shown.sort((a, b) => byName(a.name, b.name));
  if (sort === 'added') return shown.sort((a, b) => b.addedAt - a.addedAt || byName(a.name, b.name));
  return shown;
}
