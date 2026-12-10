import type { PlaylistEntryDto } from './bindings/PlaylistEntryDto';

/** What a playlist can be sorted by (Sort on the playlist's page). The order is saved as the playlist's own. */
export type PlaylistSort = 'title' | 'artist' | 'album' | 'length' | 'added-new' | 'added-old';

export const SORTS: { by: PlaylistSort; label: string; done: string }[] = [
  { by: 'title', label: 'Title', done: 'by title' },
  { by: 'artist', label: 'Artist', done: 'by artist' },
  { by: 'album', label: 'Album', done: 'by album' },
  { by: 'length', label: 'Length', done: 'by length' },
  { by: 'added-new', label: 'Recently added', done: 'newest first' },
  { by: 'added-old', label: 'Oldest added', done: 'oldest first' },
];

// Letters compare as a reader expects: case and accents aside ("élan" by "Elan"), numbers by value ("Track 2" before
// "Track 10"). The listener's own language decides the alphabet.
const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true, ignorePunctuation: false });
const text = (a: string, b: string): number => collator.compare(a.trim(), b.trim());
/** "The Beatles" is found under B, as in record shops; a name that is only "The" stays as it is. */
const artistKey = (name: string): string => name.trim().replace(/^the\s+(?=\S)/i, '');
/** Something missing (no album, no length) goes last whichever way the list runs. */
function missingLast<T>(a: T | null | undefined, b: T | null | undefined, cmp: (x: T, y: T) => number): number {
  if (a == null || (typeof a === 'string' && !a.trim())) return b == null || (typeof b === 'string' && !b.trim()) ? 0 : 1;
  if (b == null || (typeof b === 'string' && !b.trim())) return -1;
  return cmp(a, b);
}

/**
 * The entry ids of `entries` in the order `by` puts them. Ties keep the order they had, so an album's songs stay in
 * track order under Artist or Album, and sorting twice changes nothing.
 */
export function sortedEntryIds(entries: PlaylistEntryDto[], by: PlaylistSort): number[] {
  const at = new Map(entries.map((e, i) => [e.entryId, i]));
  const cmp = (a: PlaylistEntryDto, b: PlaylistEntryDto): number => {
    const x = a.track, y = b.track;
    switch (by) {
      case 'title':
        return text(x.title, y.title) || text(x.artist, y.artist);
      case 'artist':
        return text(artistKey(x.artist), artistKey(y.artist)) || missingLast(x.album?.title, y.album?.title, text);
      case 'album':
        return missingLast(x.album?.title, y.album?.title, text) || text(artistKey(x.artist), artistKey(y.artist));
      case 'length':
        return missingLast(x.durationMs, y.durationMs, (p, q) => p - q);
      // Entries older than the record of when they came in have no time: they are the oldest.
      case 'added-new':
        return (b.addedAt ?? -Infinity) - (a.addedAt ?? -Infinity) || b.entryId - a.entryId;
      case 'added-old':
        return (a.addedAt ?? -Infinity) - (b.addedAt ?? -Infinity) || a.entryId - b.entryId;
    }
  };
  return [...entries].sort((a, b) => cmp(a, b) || at.get(a.entryId)! - at.get(b.entryId)!).map((e) => e.entryId);
}
