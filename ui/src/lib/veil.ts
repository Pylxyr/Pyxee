/**
 * The spoiler veil's particles: a field of fine dots over something hidden. Drawn once, moved only by the pointer
 * (they part around it) and, once, by the reveal (they drift out from where it was pressed and fade). Nothing runs
 * while the veil is left alone.
 */
export interface Particle {
  x: number;
  y: number;
  r: number;
  a: number;
}

/** A small, fast generator, so a veil's field is the same each time it is drawn (no flicker on a redraw). */
function rng(seed: string): () => number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) h = Math.imul(h ^ seed.charCodeAt(i), 16777619);
  return () => {
    h = Math.imul(h ^ (h >>> 15), 2246822507);
    h = Math.imul(h ^ (h >>> 13), 3266489909);
    return ((h ^= h >>> 16) >>> 0) / 4294967296;
  };
}

/** One dot per `area` square pixels (about), at most `max`. */
export function particles(seed: string, w: number, h: number, area = 40, max = 1200): Particle[] {
  const n = Math.min(max, Math.max(0, Math.round((w * h) / area)));
  const next = rng(seed);
  return Array.from({ length: n }, () => ({ x: next() * w, y: next() * h, r: 0.5 + next() * 0.9, a: 0.2 + next() * 0.45 }));
}

/** Where a dot is drawn with the pointer at `p`: pushed straight out of a `radius` around it, most at the centre. */
export function parted(d: Particle, p: { x: number; y: number } | null, radius = 34, push = 16): { x: number; y: number } {
  if (!p) return d;
  const dx = d.x - p.x;
  const dy = d.y - p.y;
  const dist = Math.hypot(dx, dy);
  if (dist >= radius || dist === 0) return d;
  const k = (1 - dist / radius) * push;
  return { x: d.x + (dx / dist) * k, y: d.y + (dy / dist) * k };
}

/** A dot `t` of the way (0..1) through the reveal: drifting out from `from`, fading. */
export function scattered(d: Particle, from: { x: number; y: number }, t: number): { x: number; y: number; a: number } {
  const dx = d.x - from.x;
  const dy = d.y - from.y;
  const dist = Math.hypot(dx, dy) || 1;
  const ease = 1 - (1 - t) ** 3;
  const go = 18 + 40 * ease;
  return { x: d.x + (dx / dist) * go * ease, y: d.y + (dy / dist) * go * ease, a: d.a * (1 - t) };
}
