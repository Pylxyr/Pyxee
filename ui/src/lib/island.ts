/**
 * The navigation island of a narrow window: a floating pill with the four places that can be dragged to five spots and
 * snaps to the nearest one (thrown, it goes where the throw points). Its corners follow the window's corners: at rest a
 * corner beside a window corner is concentric with it, and while it is dragged each corner rounds off or tightens with
 * how close it is to a window corner. Scrolling a page down slides it out of the way; scrolling up brings it back.
 * Everything here is plain geometry, tested on its own; `Island.svelte` does the pointer and the drawing.
 */

export type Anchor = 'bottom-start' | 'bottom' | 'bottom-end' | 'start' | 'end';

export const ANCHORS: readonly Anchor[] = ['bottom-start', 'bottom', 'bottom-end', 'start', 'end'];
export const DEFAULT_ANCHOR: Anchor = 'bottom';

/** Spoken names, for the move button and its announcements. */
export const ANCHOR_NAMES: Record<Anchor, string> = {
  'bottom-start': 'bottom left',
  bottom: 'bottom',
  'bottom-end': 'bottom right',
  start: 'left side',
  end: 'right side',
};

export function isAnchor(v: unknown): v is Anchor {
  return typeof v === 'string' && (ANCHORS as readonly string[]).includes(v);
}

/** Lying along the bottom, or standing at a side. */
export function orientation(a: Anchor): 'row' | 'column' {
  return a === 'start' || a === 'end' ? 'column' : 'row';
}

export interface Box {
  width: number;
  height: number;
}
export interface Point {
  x: number;
  y: number;
}

/** One place in the island (icon over its name), the padding round them and the grip to move it by. */
export const ITEM = { w: 60, h: 52 } as const;
export const PAD = 6;
export const GRIP = 24;

/** The island's size at `anchor`: a row of the places along the bottom, a column of them at a side. */
export function islandSize(anchor: Anchor, items = 4): Box {
  return orientation(anchor) === 'row'
    ? { width: items * ITEM.w + GRIP + 2 * PAD, height: ITEM.h + 2 * PAD }
    : { width: ITEM.w + 2 * PAD, height: items * ITEM.h + GRIP + 2 * PAD };
}

/** Space kept between the island and the edges of the page. */
export const INSET = 12;

/** Where the island's top-left corner goes for `anchor`, in a page of `page` size, for an island of `size`. */
export function anchorPoint(anchor: Anchor, page: Box, size: Box, inset = INSET): Point {
  const bottom = page.height - size.height - inset;
  const middleY = Math.max(inset, (page.height - size.height) / 2);
  switch (anchor) {
    case 'bottom-start':
      return { x: inset, y: bottom };
    case 'bottom':
      return { x: (page.width - size.width) / 2, y: bottom };
    case 'bottom-end':
      return { x: page.width - size.width - inset, y: bottom };
    case 'start':
      return { x: inset, y: middleY };
    case 'end':
      return { x: page.width - size.width - inset, y: middleY };
  }
}

/** How far a release coasts (ms of travel at the release speed) before the nearest spot is picked. */
export const COAST_MS = 160;

/**
 * The spot a released island goes to: its centre is carried along by the release speed (px/s) for `COAST_MS`, then the
 * nearest spot's centre wins. `sizeOf` gives the island's size at each spot (it is a row at the bottom, a column at a side).
 */
export function snapAnchor(center: Point, velocity: Point, page: Box, sizeOf: (a: Anchor) => Box): Anchor {
  const px = center.x + (velocity.x * COAST_MS) / 1000;
  const py = center.y + (velocity.y * COAST_MS) / 1000;
  let best: Anchor = DEFAULT_ANCHOR;
  let bestD = Infinity;
  for (const a of ANCHORS) {
    const s = sizeOf(a);
    const p = anchorPoint(a, page, s);
    const d = Math.hypot(p.x + s.width / 2 - px, p.y + s.height / 2 - py);
    if (d < bestD) {
      bestD = d;
      best = a;
    }
  }
  return best;
}

/** The spot the arrow keys lead to from `a` (null: nothing that way). Left and right walk the bottom; up goes to a side. */
export function stepAnchor(a: Anchor, key: string): Anchor | null {
  const left = 'ArrowLeft';
  const right = 'ArrowRight';
  const moves: Record<Anchor, Partial<Record<string, Anchor>>> = {
    'bottom-start': { [right]: 'bottom', ArrowUp: 'start' },
    bottom: { [left]: 'bottom-start', [right]: 'bottom-end' },
    'bottom-end': { [left]: 'bottom', ArrowUp: 'end' },
    start: { ArrowDown: 'bottom-start', [right]: 'end' },
    end: { ArrowDown: 'bottom-end', [left]: 'start' },
  };
  return moves[a][key] ?? null;
}

export interface Corners {
  /** top-left, top-right, bottom-right, bottom-left, in px. */
  tl: number;
  tr: number;
  br: number;
  bl: number;
}

/** How near (px) a corner of the island must come to a window corner before it starts to take that corner's shape. */
export const MORPH_RANGE = 96;

/**
 * The island's corner radii at `at` (its top-left) in a page of `page` size. A pill everywhere (`pill`, half its short
 * side) until a corner of it nears a corner of the page; then that corner moves, smoothly with the distance, towards the
 * radius that is concentric with the page corner (`pageRadius - gap`, never under `min`).
 */
export function cornerRadii(at: Point, size: Box, page: Box, pageRadius: number, min = 8): Corners {
  const pill = Math.min(size.width, size.height) / 2;
  const shape = (cx: number, cy: number, px: number, py: number) => {
    const gap = Math.max(Math.abs(cx - px), Math.abs(cy - py));
    const near = Math.max(0, Math.min(1, 1 - gap / MORPH_RANGE));
    const concentric = Math.min(pill, Math.max(min, pageRadius - gap));
    return Math.round(pill + (concentric - pill) * near);
  };
  const r = at.x + size.width;
  const b = at.y + size.height;
  return {
    tl: shape(at.x, at.y, 0, 0),
    tr: shape(r, at.y, page.width, 0),
    br: shape(r, b, page.width, page.height),
    bl: shape(at.x, b, 0, page.height),
  };
}

/** Where the island goes when it hides: off the edge it lies along (its own size plus the inset, and a little more). */
export function hideOffset(a: Anchor, size: Box, inset = INSET): Point {
  const by = (n: number) => n + inset + 8;
  if (a === 'start') return { x: -by(size.width), y: 0 };
  if (a === 'end') return { x: by(size.width), y: 0 };
  return { x: 0, y: by(size.height) };
}

export interface ScrollState {
  hidden: boolean;
  /** Distance scrolled in the current direction (positive: down). */
  run: number;
  last: number;
}

export const SCROLL_START: ScrollState = { hidden: false, run: 0, last: 0 };
/** Scrolled down this far in one go hides the island; up this far shows it. */
export const HIDE_AFTER = 48;
export const SHOW_AFTER = 24;

/**
 * The next state after a scroll to `top` (of `max`, the furthest it can go). Near the top or the end the island is
 * always shown (there is nothing more to make room for, and the end is where one looks for the way on).
 */
export function onScroll(s: ScrollState, top: number, max: number): ScrollState {
  const dy = top - s.last;
  if (top <= 8 || max - top <= 8) return { hidden: false, run: 0, last: top };
  const run = Math.sign(dy) === Math.sign(s.run) || s.run === 0 ? s.run + dy : dy;
  if (!s.hidden && run >= HIDE_AFTER) return { hidden: true, run: 0, last: top };
  if (s.hidden && run <= -SHOW_AFTER) return { hidden: false, run: 0, last: top };
  return { hidden: s.hidden, run, last: top };
}
