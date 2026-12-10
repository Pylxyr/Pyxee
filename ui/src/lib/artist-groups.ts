import type { ArtistSummaryDto } from './bindings/ArtistSummaryDto';
import { isVideoStill, mostCommon, norm, unknown, type DeviceSong, type SavedSong } from './album-groups';
import { creditedArtists } from './featured';

/**
 * Library -> Artists for the demo backend: the same rules as `crates/app/src/artists.rs`, which is the source of truth.
 * Both are checked against `artist-groups.cases.json`, so a rule changed in one and not the other fails a test.
 */
export function artistGroups(saved: SavedSong[], device: DeviceSong[]): ArtistSummaryDto[] {
  const cmp = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);
  // Newest first, so the cover and the name of a tie come from the song added last.
  const songs = [
    ...[...saved].sort((a, b) => b.addedAt - a.addedAt || cmp(a.track.key, b.track.key)).map((s) => ({ key: s.track.key, credit: s.track.artist, addedAt: s.addedAt, thumbnail: s.track.thumbnail, onDevice: false })),
    // Seconds on disk; the library's times are milliseconds.
    ...[...device].sort((a, b) => cmp(a.path, b.path)).map((d) => ({ key: d.track.key, credit: d.track.artist, addedAt: d.modified * 1000, thumbnail: null, onDevice: true })),
  ];
  const byKey = new Map<string, { names: string[]; songs: Set<string>; addedAt: number; covers: string[]; onDevice: boolean }>();
  for (const s of songs) {
    for (const name of creditedArtists(s.credit).filter((n) => !unknown(n))) {
      const key = `artist:${norm(name)}`;
      const a = byKey.get(key) ?? byKey.set(key, { names: [], songs: new Set(), addedAt: 0, covers: [], onDevice: false }).get(key)!;
      a.names.push(name);
      a.songs.add(s.key);
      a.addedAt = Math.max(a.addedAt, s.addedAt);
      if (s.thumbnail) a.covers.push(s.thumbnail);
      a.onDevice ||= s.onDevice;
    }
  }
  return [...byKey]
    .map(([key, a]) => ({
      key,
      name: mostCommon(a.names) ?? '',
      songCount: a.songs.size,
      addedAt: a.addedAt,
      // A video's still is a cover only when the artist has nothing better.
      thumbnail: a.covers.find((c) => !isVideoStill(c)) ?? a.covers[0] ?? null,
      onDevice: a.onDevice,
    }))
    .sort((a, b) => b.songCount - a.songCount || cmp(a.name.toLowerCase(), b.name.toLowerCase()) || cmp(a.key, b.key));
}
