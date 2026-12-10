import type { AlbumSummaryDto } from './bindings/AlbumSummaryDto';
import type { TrackDto } from './bindings/TrackDto';

/**
 * Library -> Albums for the demo backend: the same rules as `crates/app/src/albums.rs`, which is the source of truth.
 * Both are checked against `album-groups.cases.json`, so a rule changed in one and not the other fails a test.
 */

export const VARIOUS_ARTISTS = 'Various artists';
const UNKNOWN_ARTIST = 'Unknown artist';
/** Parts of a key are joined with this, as in Rust: it is in no title, artist or path. */
const SEP = '\u001f';

/** A song kept in the library and when it came in (ms). */
export interface SavedSong { track: TrackDto; addedAt: number }

/** A song of the chosen folders with the tags grouping reads (`LocalTrack`). */
export interface DeviceSong {
  track: TrackDto;
  /** The file's path; the song's key is `file:` and this. */
  path: string;
  album: string;
  albumArtist: string;
  discNo: number | null;
  trackNo: number | null;
  year: number | null;
  /** Seconds since 1970, as on disk. */
  modified: number;
}

export interface AlbumGroup { summary: AlbumSummaryDto; tracks: TrackDto[] }

export const norm = (text: string): string => text.split(/\s+/).filter(Boolean).join(' ').toLowerCase();
export const unknown = (artist: string): boolean => !artist.trim() || artist.trim().toLowerCase() === UNKNOWN_ARTIST.toLowerCase();
/** Rust's `str` order (by code point, which is code unit order for the text these keys hold). */
const cmp = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/** A list per key, the keys in the order they first came. */
function bucket<T>(): { put(key: string, item: T): void; list: Map<string, T[]> } {
  const list = new Map<string, T[]>();
  return { list, put: (key, item) => void (list.get(key) ?? list.set(key, []).get(key)!).push(item) };
}

/** The text most values agree on (the first of the most frequent). */
export function mostCommon(values: string[]): string | null {
  const counts = new Map<string, number>();
  for (const v of values) if (v.trim()) counts.set(v, (counts.get(v) ?? 0) + 1);
  let best: string | null = null;
  for (const [v, n] of counts) if (best === null || n > counts.get(best)!) best = v;
  return best;
}

const folderOf = (path: string): string => {
  const i = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  return i < 0 ? '' : path.slice(0, i);
};

/** A song's cover that is a still of a video, not its release's (`is_video_still`). */
export function isVideoStill(url: string): boolean {
  if (!url.startsWith('https://')) return false;
  const rest = url.slice(8);
  const slash = rest.indexOf('/');
  const [host, path] = slash < 0 ? [rest, ''] : [rest.slice(0, slash), rest.slice(slash + 1)];
  return (host === 'ytimg.com' || host.endsWith('.ytimg.com')) && (path.startsWith('vi/') || path.startsWith('vi_webp/'));
}

function deviceGroups(songs: DeviceSong[]): AlbumGroup[] {
  const keyed = bucket<DeviceSong>();
  const untagged = bucket<DeviceSong>();
  for (const t of songs) {
    if (!t.album.trim()) continue;
    const title = norm(t.album);
    if (t.albumArtist.trim()) keyed.put(`device:aa${SEP}${norm(t.albumArtist)}${SEP}${title}`, t);
    else untagged.put(title, t);
  }
  for (const [title, list] of untagged.list) {
    const artists = new Set(list.filter((t) => !unknown(t.track.artist)).map((t) => norm(t.track.artist)));
    if (artists.size <= 1) {
      const artist = [...artists][0] ?? '';
      for (const t of list) keyed.put(`device:a${SEP}${artist}${SEP}${title}`, t);
    } else {
      for (const t of list) keyed.put(`device:dir${SEP}${folderOf(t.path)}${SEP}${title}`, t);
    }
  }
  return [...keyed.list].map(([key, list]) => {
    list.sort(
      (a, b) =>
        (a.discNo ?? 1) - (b.discNo ?? 1) ||
        (a.trackNo ?? Number.MAX_SAFE_INTEGER) - (b.trackNo ?? Number.MAX_SAFE_INTEGER) ||
        cmp(a.track.title.toLowerCase(), b.track.title.toLowerCase()) ||
        cmp(a.path.toLowerCase(), b.path.toLowerCase()),
    );
    let artist = mostCommon(list.map((t) => t.albumArtist.trim()));
    if (artist === null) {
      const named = new Set(list.filter((t) => !unknown(t.track.artist)).map((t) => norm(t.track.artist)));
      artist =
        named.size === 0 ? UNKNOWN_ARTIST
        : named.size === 1 ? (mostCommon(list.map((t) => t.track.artist.trim()).filter((a) => !unknown(a))) ?? '')
        : VARIOUS_ARTISTS;
    }
    const years = list.flatMap((t) => (t.year === null ? [] : [t.year]));
    const tracks = list.map((t) => t.track);
    return {
      summary: {
        key,
        title: mostCommon(list.map((t) => t.album.trim())) ?? '',
        artist,
        year: years.length ? Math.min(...years) : null,
        thumbnail: tracks[0]?.thumbnail ?? null,
        songCount: list.length,
        durationMs: list.reduce((n, t) => n + (t.track.durationMs ?? 0), 0),
        addedAt: Math.max(0, ...list.map((t) => t.modified * 1000)),
        source: 'device',
        releaseId: null,
      },
      tracks,
    };
  });
}

function savedGroups(saved: SavedSong[]): AlbumGroup[] {
  const keyed = bucket<SavedSong>();
  const titleOnly: SavedSong[] = [];
  for (const s of saved) {
    const a = s.track.album;
    if (!a?.title.trim()) continue;
    if (a.id) keyed.put(`saved:id${SEP}${a.id}`, s);
    else titleOnly.push(s);
  }
  // A song that knows only its album's title joins the release of that title by the same artist.
  const releases = new Map<string, { key: string; artists: Set<string> }[]>();
  for (const [key, list] of keyed.list) {
    const title = norm(list[0]?.track.album?.title ?? '');
    const r = releases.get(title) ?? releases.set(title, []).get(title)!;
    r.push({ key, artists: new Set(list.map((s) => norm(s.track.artist))) });
  }
  for (const s of titleOnly) {
    const title = norm(s.track.album?.title ?? '');
    const artist = norm(s.track.artist);
    const release = releases.get(title)?.find((r) => r.artists.has(artist))?.key;
    keyed.put(release ?? `saved:t${SEP}${artist}${SEP}${title}`, s);
  }
  return [...keyed.list].map(([key, list]) => {
    list.sort((a, b) => a.addedAt - b.addedAt); // stable, as Rust's sort_by_key
    const tracks = list.map((s) => s.track);
    const thumbs = tracks.flatMap((t) => (t.thumbnail ? [t.thumbnail] : []));
    return {
      summary: {
        key,
        title: mostCommon(list.map((s) => s.track.album?.title.trim() ?? '')) ?? '',
        artist: mostCommon(list.map((s) => s.track.artist.trim()).filter((a) => !unknown(a))) ?? UNKNOWN_ARTIST,
        year: null,
        thumbnail: thumbs.find((c) => !isVideoStill(c)) ?? thumbs[0] ?? null,
        songCount: list.length,
        durationMs: list.reduce((n, s) => n + (s.track.durationMs ?? 0), 0),
        addedAt: Math.max(0, ...list.map((s) => s.addedAt)),
        source: 'saved',
        releaseId: list.find((s) => s.track.album?.id)?.track.album?.id ?? null,
      },
      tracks,
    };
  });
}

/** Every album, the most recently added first, and how many saved songs are in none (`albums.rs` `groups`). */
export function albumGroups(saved: SavedSong[], device: DeviceSong[]): { albums: AlbumGroup[]; withoutAlbum: number } {
  // A liked file that is in the folders is the folder's song; one no longer there is a saved song.
  const onDevice = new Set(device.map((t) => t.track.key));
  const kept = saved.filter((s) => !onDevice.has(s.track.key));
  const albums = [...deviceGroups(device), ...savedGroups(kept)].sort(
    (a, b) =>
      b.summary.addedAt - a.summary.addedAt ||
      cmp(a.summary.title.toLowerCase(), b.summary.title.toLowerCase()) ||
      cmp(a.summary.key, b.summary.key),
  );
  return { albums, withoutAlbum: kept.filter((s) => !s.track.album?.title.trim()).length };
}
