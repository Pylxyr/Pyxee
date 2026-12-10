import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { DeviceSong, SavedSong } from './album-groups';
import { artistGroups } from './artist-groups';
import type { ArtistSummaryDto } from './bindings/ArtistSummaryDto';

/** The cases `crates/app/src/artists.rs` runs too: the demo backend lists artists as the app does. */
interface Case {
  name: string;
  saved: { key: string; title: string; artist: string; thumbnail: string | null; addedAt: number }[];
  device: { path: string; title: string; artist: string; modified: number }[];
  expect: ArtistSummaryDto[];
}
const cases = (JSON.parse(readFileSync(resolve(process.cwd(), 'src/lib/artist-groups.cases.json'), 'utf8')) as { cases: Case[] }).cases;

describe('artistGroups (shared cases with artists.rs)', () => {
  it('has cases', () => expect(cases.length).toBeGreaterThan(2));
  it.each(cases.map((c) => [c.name, c] as const))('%s', (_, c) => {
    const saved: SavedSong[] = c.saved.map((s) => ({ track: { key: s.key, title: s.title, artist: s.artist, durationMs: null, thumbnail: s.thumbnail }, addedAt: s.addedAt }));
    const device: DeviceSong[] = c.device.map((f) => ({
      track: { key: `file:${f.path}`, title: f.title, artist: f.artist, durationMs: null, thumbnail: null },
      path: f.path, album: '', albumArtist: '', discNo: null, trackNo: null, year: null, modified: f.modified,
    }));
    expect(artistGroups(saved, device)).toEqual(c.expect);
  });
});
