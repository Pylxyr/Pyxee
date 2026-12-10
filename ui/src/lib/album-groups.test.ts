import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { albumGroups, isVideoStill, type DeviceSong, type SavedSong } from './album-groups';

/** The cases `crates/app/src/albums.rs` runs too: the demo backend groups albums as the app does. */
interface Case {
  name: string;
  device: { path: string; title: string; artist: string; album: string; albumArtist: string; discNo: number | null; trackNo: number | null; year: number | null; modified: number; durationMs: number }[];
  saved: { key: string; title: string; artist: string; album: string | null; albumId: string | null; thumbnail: string | null; addedAt: number; durationMs: number }[];
  expect: {
    withoutAlbum: number;
    albums: { key: string; title: string; artist: string; songs: string[]; addedAt: number; durationMs: number; source: string; releaseId: string | null; year: number | null; thumbnail?: string | null }[];
  };
}
const cases = (JSON.parse(readFileSync(resolve(process.cwd(), 'src/lib/album-groups.cases.json'), 'utf8')) as { cases: Case[] }).cases;

describe('albumGroups (shared cases with albums.rs)', () => {
  it('has cases', () => expect(cases.length).toBeGreaterThan(2));
  it.each(cases.map((c) => [c.name, c] as const))('%s', (_, c) => {
    const device: DeviceSong[] = c.device.map((f) => ({
      track: { key: `file:${f.path}`, title: f.title, artist: f.artist, durationMs: f.durationMs, thumbnail: null },
      path: f.path,
      album: f.album,
      albumArtist: f.albumArtist,
      discNo: f.discNo,
      trackNo: f.trackNo,
      year: f.year,
      modified: f.modified,
    }));
    const saved: SavedSong[] = c.saved.map((s) => ({
      track: {
        key: s.key,
        title: s.title,
        artist: s.artist,
        durationMs: s.durationMs,
        thumbnail: s.thumbnail,
        ...(s.album === null ? {} : { album: { title: s.album, ...(s.albumId ? { id: s.albumId } : {}) } }),
      },
      addedAt: s.addedAt,
    }));
    const got = albumGroups(saved, device);
    expect(got.withoutAlbum).toBe(c.expect.withoutAlbum);
    expect(
      got.albums.map(({ summary: a, tracks }) => ({
        key: a.key,
        title: a.title,
        artist: a.artist,
        songs: tracks.map((t) => t.key),
        addedAt: a.addedAt,
        durationMs: a.durationMs,
        source: a.source,
        releaseId: a.releaseId,
        year: a.year,
        // A file's cover is served by the app; only the cover of an album of online songs is compared.
        ...(a.source === 'saved' && tracks.some((t) => !t.key.startsWith('file:')) ? { thumbnail: a.thumbnail } : {}),
      })),
    ).toEqual(c.expect.albums);
  });
});

describe('isVideoStill', () => {
  it('knows a video still from a release cover', () => {
    expect(isVideoStill('https://i.ytimg.com/vi/abc/hqdefault.jpg')).toBe(true);
    expect(isVideoStill('https://i.ytimg.com/vi_webp/abc/x.webp')).toBe(true);
    expect(isVideoStill('https://lh3.googleusercontent.com/abc')).toBe(false);
    expect(isVideoStill('http://i.ytimg.com/vi/abc/x.jpg')).toBe(false);
    expect(isVideoStill('https://evilytimg.com/vi/x')).toBe(false);
  });
});
