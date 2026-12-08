import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { TrackDto } from './bindings/TrackDto';
import { artistNames, creditedArtists, listening, seededOrder } from './featured';

/**
 * Home's "Your mixes", made on this PC from the history kept here (nothing is sent anywhere): the artists you play
 * most, each with the artists you play in the same sittings, and the songs of theirs you have played or like.
 */
export interface Mix {
  id: string;
  /** The artist the mix is built around, as the songs' credits write it. */
  lead: string;
  /** The artists in it, the lead first, as the credits write them. */
  artists: string[];
  tracks: TrackDto[];
}

/** Plays more than this far apart are two sittings. */
const SESSION_GAP_MS = 45 * 60_000;
/** Artists that join the lead in a mix, at most. */
const COMPANIONS = 3;
/** A mix needs at least this many songs. */
const MIN_SONGS = 4;
/** Songs in a mix, at most. */
const MIX_SIZE = 40;

/** How often each two artists were played in the same sitting (keys "a\u0000b", a before b). */
export function together(history: HistoryItemDto[]): Map<string, number> {
  const pairs = new Map<string, number>();
  const sorted = [...history].sort((a, b) => a.playedAt - b.playedAt);
  let session = new Set<string>();
  let last = -Infinity;
  const close = () => {
    const names = [...session].sort();
    for (let i = 0; i < names.length; i++)
      for (let j = i + 1; j < names.length; j++) {
        const k = `${names[i]}\u0000${names[j]}`;
        pairs.set(k, (pairs.get(k) ?? 0) + 1);
      }
    session = new Set();
  };
  for (const h of sorted) {
    if (h.playedAt - last > SESSION_GAP_MS) close();
    last = h.playedAt;
    for (const a of artistNames(h.track.artist)) session.add(a);
  }
  close();
  return pairs;
}

const pairKey = (a: string, b: string) => (a < b ? `${a}\u0000${b}` : `${b}\u0000${a}`);

/**
 * Up to `count` mixes. `liked` are songs you like (they count as one play of today), so a mix has them even when you
 * have not played them lately. The songs are in an order of the day: the same all day, another one tomorrow.
 */
export function buildMixes(history: HistoryItemDto[], liked: TrackDto[], now: number, day: string, count = 6): Mix[] {
  const items: HistoryItemDto[] = [...history, ...liked.map((track) => ({ track, playedAt: now }))];
  const heard = listening(items, now);
  const pairs = together(history);
  // Each song once, with how much it has been played (recent plays weigh more, as for the artists).
  const songs = new Map<string, { track: TrackDto; weight: number; names: string[] }>();
  for (const [i, h] of items.entries()) {
    const weight = Math.pow(0.5, Math.max(0, now - h.playedAt) / 86_400_000 / 14);
    const s = songs.get(h.track.key);
    if (s) s.weight += weight;
    else songs.set(h.track.key, { track: h.track, weight: weight + 1e-9 * (items.length - i), names: artistNames(h.track.artist) });
  }
  // Names are matched in lower case; a mix shows them as the first credit that names them writes them.
  const written = new Map<string, string>();
  for (const h of items) for (const a of creditedArtists(h.track.artist)) if (!written.has(a.toLowerCase())) written.set(a.toLowerCase(), a);
  const left = [...heard.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([a]) => a);
  // A mix is made of artists some song credits first: "Wren & Co." makes no "Co. Mix", and a guest leads no mix.
  const firsts = new Set(items.map((h) => artistNames(h.track.artist)[0]).filter((a) => a !== undefined));
  const taken = new Set<string>();
  const mixes: Mix[] = [];
  for (const lead of left) {
    if (mixes.length >= count) break;
    if (taken.has(lead) || !firsts.has(lead)) continue;
    const companions = left
      .filter((a) => a !== lead && firsts.has(a) && !taken.has(a) && (pairs.get(pairKey(lead, a)) ?? 0) > 0)
      .sort((a, b) => (pairs.get(pairKey(lead, b)) ?? 0) - (pairs.get(pairKey(lead, a)) ?? 0) || (heard.get(b) ?? 0) - (heard.get(a) ?? 0))
      .slice(0, COMPANIONS);
    const artists = [lead, ...companions];
    const inMix = [...songs.values()].filter((s) => s.names.some((n) => artists.includes(n) && !taken.has(n)));
    taken.add(lead);
    if (inMix.length < MIN_SONGS) continue; // the lead alone is too little: its companions stay free for another mix
    for (const a of companions) taken.add(a);
    // The song you play most of the lead's opens it (its cover is the mix's); the rest in today's order.
    const first = inMix.filter((s) => s.names.includes(lead)).sort((a, b) => b.weight - a.weight)[0]!;
    const rest = seededOrder(
      inMix.filter((s) => s !== first),
      `mix:${lead}:${day}`,
    );
    mixes.push({ id: `mix:${lead}`, lead: written.get(lead) ?? lead, artists: artists.map((a) => written.get(a) ?? a), tracks: [first, ...rest].slice(0, MIX_SIZE).map((s) => s.track) });
  }
  return mixes;
}

/** "A", "A and B", "A, B and C". */
export function artistLine(names: string[]): string {
  return names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}
