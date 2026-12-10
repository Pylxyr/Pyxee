import type { ExploreShelfDto } from './bindings/ExploreShelfDto';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { PlaylistCoverDto } from './bindings/PlaylistCoverDto';

/**
 * Home's featured playlists: every day a few of YouTube Music's genre playlists, from the genres you play most and the one
 * of the song playing now. Everything here runs on this PC. YouTube Music is only asked for its public genre pages (the
 * same requests Explore makes, with nothing about you in them); which genres you play is worked out here, from the
 * history Pyxee keeps on this PC, and never leaves it.
 */

/** What is kept of one genre page: the artists on it (to match your listening against) and its playlists. */
export interface GenrePage {
  title: string;
  params: string;
  artists: string[];
  playlists: PlaylistCoverDto[];
}

/** A playlist picked for today, and the genre it was picked for. */
export interface Featured {
  playlist: PlaylistCoverDto;
  genre: string;
  /** Why it is here, in a few words ("Because you play J-Pop"). */
  reason: string;
  /** Whether its genre matches what you play (or what plays now); one that does not is only today's pick of a genre. */
  matched: boolean;
}

/** The artists named in a credit: "A, B & C feat. D" is four. Lower case, so they can be compared. */
export function artistNames(credit: string): string[] {
  return creditedArtists(credit).map((s) => s.toLowerCase());
}

/**
 * The same artists as the credit writes them, for showing ("Sān-Z, HOYO-MiX & Reol" is three). The rules of
 * `crates/core/src/credits.rs`, checked against the same cases (`credits.cases.json`): `,` `&` `・` `、` split anywhere;
 * `and`, `x`, `with`, `feat(.)`, `ft(.)` and `/` only standing alone, so "Featherstone" and "AC/DC" stay whole; "Co." or
 * "Friends" after `&` or `and` ends the name before it ("Wren & Co.").
 */
export function creditedArtists(credit: string): string[] {
  // Each part with the mark or word before it.
  const parts: { before: string | null; name: string }[] = [];
  let before: string | null = null;
  let words: string[] = [];
  const cut = (next: string) => {
    parts.push({ before, name: words.join(' ') });
    before = next;
    words = [];
  };
  for (const piece of credit.split(/(?<=[,&・、])/)) {
    const mark = /[,&・、]$/.test(piece) ? piece.slice(-1) : null;
    for (const word of (mark ? piece.slice(0, -1) : piece).split(/\s+/).filter(Boolean)) {
      if (JOINS.has(word.toLowerCase())) cut(word.toLowerCase());
      else words.push(word);
    }
    if (mark) cut(mark);
  }
  cut('');
  const out: string[] = [];
  for (const { before: j, name } of parts) {
    if (!/[\p{L}\p{N}]/u.test(name)) continue;
    if ((j === '&' || j === 'and') && out.length > 0 && ENDS_A_NAME.has(name.toLowerCase())) out[out.length - 1] += ` ${j} ${name}`;
    else out.push(name);
  }
  return out;
}
const JOINS = new Set(['and', 'x', 'with', 'feat', 'feat.', 'ft', 'ft.', '/']);
const ENDS_A_NAME = new Set(['co', 'co.', 'company', 'friends']);

/** The artists of a genre page: those of its songs, and those its playlists name in their subtitles. */
export function pageArtists(shelves: ExploreShelfDto[], max = 300): string[] {
  const out = new Set<string>();
  for (const s of shelves) {
    if (s.kind === 'songs') for (const t of s.tracks) for (const a of artistNames(t.artist)) out.add(a);
    else if (s.kind === 'artists') for (const a of s.artists) for (const n of artistNames(a.name)) out.add(n);
    else if (s.kind === 'albums') for (const al of s.albums) for (const n of artistNames(al.artist)) out.add(n);
    else for (const p of s.playlists) for (const n of artistNames(p.subtitle.replace(/^.*?•\s*/, ''))) out.add(n);
  }
  return [...out].slice(0, max);
}

/** The playlists of a genre page, each once. */
export function pagePlaylists(shelves: ExploreShelfDto[]): PlaylistCoverDto[] {
  const seen = new Set<string>();
  const out: PlaylistCoverDto[] = [];
  for (const s of shelves) if (s.kind === 'playlists') for (const p of s.playlists) if (!seen.has(p.id) && seen.add(p.id)) out.push(p);
  return out;
}

const DAY_MS = 86_400_000;
/** A play loses half its weight every two weeks: what you play these days counts most. */
const HALF_LIFE_DAYS = 14;

/** How much you have been listening to each artist, from the history on this PC (recent plays weigh more). */
export function listening(history: HistoryItemDto[], now: number): Map<string, number> {
  const w = new Map<string, number>();
  for (const h of history) {
    const age = Math.max(0, now - h.playedAt) / DAY_MS;
    const weight = Math.pow(0.5, age / HALF_LIFE_DAYS);
    for (const a of artistNames(h.track.artist)) w.set(a, (w.get(a) ?? 0) + weight);
  }
  return w;
}

/** How well each genre matches your listening: the weight of every artist of yours that its page names. */
export function scoreGenres(pages: GenrePage[], heard: Map<string, number>): Map<string, number> {
  const scores = new Map<string, number>();
  for (const p of pages) {
    let s = 0;
    for (const a of p.artists) s += heard.get(a) ?? 0;
    scores.set(p.title, s);
  }
  return scores;
}

/** The genre the song playing now belongs to, if one of the pages names its artist (the best-matching one wins). */
export function genreOf(pages: GenrePage[], artist: string | null, heard: Map<string, number>): string | null {
  if (!artist) return null;
  const names = artistNames(artist);
  const scores = scoreGenres(pages, heard);
  let best: string | null = null;
  for (const p of pages) {
    if (!p.artists.some((a) => names.includes(a))) continue;
    if (best === null || (scores.get(p.title) ?? 0) > (scores.get(best) ?? 0)) best = p.title;
  }
  return best;
}

/** The day as a key ("2026-12-08", local time): the picks change once a day. */
export function dayKey(d: Date): string {
  const z = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${z(d.getMonth() + 1)}-${z(d.getDate())}`;
}

/** A number from a string, the same every time (FNV-1a). */
function hash(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 0x01000193);
  return h >>> 0;
}

/** `items` in an order that depends only on `seed`: the same all day, another one tomorrow. */
export function seededOrder<T>(items: readonly T[], seed: string): T[] {
  let x = hash(seed) || 1;
  const rnd = () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return (x >>> 0) / 0x1_0000_0000;
  };
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [out[i], out[j]] = [out[j]!, out[i]!];
  }
  return out;
}

/**
 * Today's featured playlists: the genres in order of how well they match you (the one of the song playing now first,
 * then the rest; genres that match nothing follow in today's order), and from each in turn one of its playlists, a
 * different one each day. At most `count`, each playlist once.
 */
export function pickFeatured(pages: GenrePage[], scores: Map<string, number>, current: string | null, day: string, count: number): Featured[] {
  const shuffled = seededOrder(pages, `genres:${day}`);
  const order = shuffled
    .map((p, i) => ({ p, i, s: scores.get(p.title) ?? 0 }))
    .sort((a, b) => Number(b.p.title === current) - Number(a.p.title === current) || b.s - a.s || a.i - b.i)
    .map((x) => x.p)
    .filter((p) => p.playlists.length > 0);
  const lists = order.map((p) => seededOrder(p.playlists, `${p.title}:${day}`));
  const out: Featured[] = [];
  const seen = new Set<string>();
  // Round after round: one playlist from each genre in order, so the genres you play most come first and are not all there is.
  for (let round = 0; out.length < count && lists.some((l) => l.length > round); round++) {
    for (let g = 0; g < order.length && out.length < count; g++) {
      const p = lists[g]![round];
      if (!p || seen.has(p.id)) continue;
      seen.add(p.id);
      const page = order[g]!;
      const why = page.title === current ? `Like what's playing: ${page.title}` : (scores.get(page.title) ?? 0) > 0 ? `Because you play ${page.title}` : `Today in ${page.title}`;
      out.push({ playlist: p, genre: page.title, reason: why, matched: page.title === current || (scores.get(page.title) ?? 0) > 0 });
    }
  }
  return out;
}
