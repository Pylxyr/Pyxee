import { tick } from 'svelte';
import { nav } from './nav.svelte';
import { player } from './player.svelte';
import { prefersReducedMotion } from './motion';
import { feel } from './haptics';
import { linearEasing, rubber, settleOpen, SHEET_SPRING, simulateSpring, supportsLinearEasing, Velocity } from './spring';

/**
 * The player as one sheet. The bar at the bottom (the dock, or the deck of a wide window) can be pulled up into Now
 * Playing, and Now Playing pulled down by its top or its cover. While a hand holds it the sheet is exactly under the
 * pointer; on release it carries the speed of the hand into a spring (see `spring.ts`) that decides, by where the sheet
 * would coast to, whether it ends open or closed. A click that did not move is left alone, and the click a drag would
 * end with is dropped.
 *
 * Cost: while a pointer is down and moving, one transform write per move; the release is one Web Animations transform
 * on the compositor. Nothing else runs, before or after.
 */

/** Moves shorter than this are a click, not a drag. */
export const DRAG_START_PX = 8;
/** How far past the edge a pull is allowed to give way. */
const OVERPULL_PX = 56;
/** Now Playing is pulled down this far (as a fraction of its height, counting where a flick would carry it) to close. */
const CLOSE_AT = 0.3;
const CLOSE_RADIUS = '24px 24px 0 0';

/** Test seam: the clock the release speed is measured on. */
export const sheetClock = { now: (): number => (typeof performance !== 'undefined' ? performance.now() : Date.now()) };

/** Moves `el` to `to` (px from its open position) from `from`, by the spring that carries `velocity` px/s. Resolves when it
 *  is there. `alongside` gives other elements' keyframes (from, to) that run on the same spring (the page receding). */
export function settle(
  el: HTMLElement,
  from: number,
  to: number,
  velocity: number,
  alongside: { el: HTMLElement; frames: Keyframe[] }[] = [],
): Promise<void> {
  const rest = () => {
    el.style.transform = `translateY(${to}px)`;
  };
  const dist = to - from;
  if (Math.abs(dist) < 1 || prefersReducedMotion() || typeof el.animate !== 'function' || (typeof document !== 'undefined' && document.hidden)) {
    rest();
    return Promise.resolve();
  }
  const frames = [{ transform: `translateY(${from}px)` }, { transform: `translateY(${to}px)` }];
  let timing: KeyframeAnimationOptions;
  if (supportsLinearEasing()) {
    const run = simulateSpring(SHEET_SPRING, velocity / dist);
    timing = { duration: run.duration, easing: linearEasing(run), fill: 'forwards' };
  } else {
    timing = { duration: 360, easing: 'cubic-bezier(0.2, 0.9, 0.3, 1)', fill: 'forwards' };
  }
  const a = el.animate(frames, timing);
  const others = alongside.map((o) => o.el.animate(o.frames, timing));
  const done = () => {
    rest();
    a.cancel();
    for (const o of others) o.cancel();
  };
  return a.finished.then(done, done);
}

/**
 * On a phone, the page behind Now Playing steps back while a hand (or the Back gesture) moves the sheet: it shrinks a
 * little, rounds its corners and dims, so the sheet reads as a layer above it. `open` is how far the sheet is up, 0 to 1.
 * Inline styles on the shell and the scrim, written once per move; nothing is left on them once the sheet is at rest.
 */
export const RECEDE_SCALE = 0.06;
export const RECEDE_RADIUS = 28;
export const RECEDE_DIM = 0.5;

function recession(): { shell: HTMLElement; scrim: HTMLElement } | null {
  if (typeof document === 'undefined' || document.documentElement.dataset.os !== 'android' || prefersReducedMotion()) return null;
  const shell = document.querySelector<HTMLElement>('.shell');
  const scrim = document.querySelector<HTMLElement>('.np-scrim');
  return shell && scrim ? { shell, scrim } : null;
}

export function recedeFrames(open: number): { shell: Keyframe; scrim: Keyframe } {
  const p = Math.min(1, Math.max(0, open));
  return {
    shell: { transform: `scale(${(1 - RECEDE_SCALE * p).toFixed(4)})`, borderRadius: `${(RECEDE_RADIUS * p).toFixed(1)}px` },
    scrim: { opacity: (RECEDE_DIM * p).toFixed(3) },
  };
}

function recede(open: number): void {
  const r = recession();
  if (!r) return;
  const f = recedeFrames(open);
  r.shell.style.transform = String(f.shell.transform);
  r.shell.style.borderRadius = String(f.shell.borderRadius);
  r.scrim.style.opacity = String(f.scrim.opacity);
}

function recedeAlongside(from: number, to: number): { el: HTMLElement; frames: Keyframe[] }[] {
  const r = recession();
  if (!r) return [];
  const a = recedeFrames(from);
  const b = recedeFrames(to);
  return [
    { el: r.shell, frames: [a.shell, b.shell] },
    { el: r.scrim, frames: [a.scrim, b.scrim] },
  ];
}

function clearRecession(): void {
  const r = recession();
  if (!r) return;
  r.shell.style.transform = '';
  r.shell.style.borderRadius = '';
  r.scrim.style.opacity = '';
}

/** How far up the sheet is (0 closed, 1 open) at `offset` px below its open place in a sheet `size` px tall. */
const openness = (offset: number, size: number) => (size > 0 ? 1 - offset / size : 1);

type Mode = 'open' | 'close';

/** The sheet's element: Now Playing's root. */
const sheetEl = () => document.querySelector<HTMLElement>('[data-np-sheet]');

/** Presses that belong to a control with its own drag. */
const OWN_DRAG = 'input, textarea, select, [role="slider"], [data-no-sheet]';

function attach(node: HTMLElement, mode: Mode): () => void {
  let id = -1;
  let phase: 'idle' | 'pressed' | 'dragging' = 'idle';
  let x0 = 0;
  let y0 = 0;
  let lastY = 0;
  let size = 0;
  let offset = 0;
  let sheet: HTMLElement | null = null;
  let vel = new Velocity();
  let swallow = false;
  let swallowTimer: ReturnType<typeof setTimeout> | undefined;

  const offsetFor = (y: number): number => {
    const dy = y - y0;
    if (mode === 'open') {
      const up = -dy; // how far the hand has gone up
      return up >= size ? -rubber(up - size, OVERPULL_PX) : size - Math.max(0, up);
    }
    return dy >= 0 ? Math.min(dy, size) : -rubber(-dy, OVERPULL_PX);
  };
  const place = () => {
    offset = offsetFor(lastY);
    if (sheet) {
      sheet.style.transform = `translateY(${offset}px)`;
      recede(openness(offset, size));
    }
  };
  const prepare = (el: HTMLElement) => {
    sheet = el;
    size = el.getBoundingClientRect().height || window.innerHeight;
    el.style.willChange = 'transform';
    el.style.borderRadius = CLOSE_RADIUS;
    place();
  };

  const down = (e: PointerEvent) => {
    if (phase !== 'idle' || !e.isPrimary || e.button !== 0 || nav.sheetBusy) return;
    const t = e.target instanceof Element ? e.target : null;
    if (!t || t.closest(OWN_DRAG)) return;
    if (mode === 'open' ? !player.shown || nav.nowPlayingOpen : !nav.nowPlayingOpen || !t.closest('[data-sheet-grab]')) return;
    phase = 'pressed';
    id = e.pointerId;
    x0 = e.clientX;
    y0 = lastY = e.clientY;
    vel = new Velocity();
    vel.push(sheetClock.now(), e.clientY);
    // On the window, not the bar: a quick flick leaves the bar before the first move arrives.
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
  };

  const begin = () => {
    phase = 'dragging';
    try {
      node.setPointerCapture(id);
    } catch {
      /* a pointer that is already gone */
    }
    if (mode === 'open') {
      nav.beginSheet('closed');
      size = window.innerHeight;
      // Not in the page until the next render: the pointer keeps moving, and `place` writes once the sheet exists.
      void tick().then(() => {
        if (phase !== 'dragging') return;
        const el = sheetEl();
        if (el) prepare(el);
      });
    } else {
      nav.beginSheet('open');
      const el = sheetEl();
      if (el) prepare(el);
    }
  };

  const move = (e: PointerEvent) => {
    if (e.pointerId !== id || phase === 'idle') return;
    lastY = e.clientY;
    vel.push(sheetClock.now(), e.clientY);
    if (phase === 'pressed') {
      const dx = e.clientX - x0;
      const dy = e.clientY - y0;
      const wanted = mode === 'open' ? -dy : dy; // up opens, down closes
      if (Math.abs(dx) > DRAG_START_PX && Math.abs(dx) > Math.abs(dy)) {
        phase = 'idle'; // a sideways drag is somebody else's (a slider, a row)
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', up);
        window.removeEventListener('pointercancel', cancel);
        return;
      }
      if (wanted < DRAG_START_PX || Math.abs(dy) < Math.abs(dx)) return;
      begin();
    }
    place();
  };

  const finish = (cancelled: boolean) => {
    if (phase === 'idle') return;
    const wasDragging = phase === 'dragging';
    phase = 'idle';
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', cancel);
    try {
      node.releasePointerCapture(id);
    } catch {
      /* already released */
    }
    if (!wasDragging) return;
    swallow = true;
    clearTimeout(swallowTimer);
    swallowTimer = setTimeout(() => (swallow = false), 80);
    const v = cancelled ? 0 : vel.perSecond(sheetClock.now());
    const el = sheet ?? sheetEl();
    sheet = null;
    const open = mode === 'open' ? settleOpen(offset, v, size) : settleOpen(offset, v, size, CLOSE_AT);
    if (!el) {
      void nav.endSheet(open);
      return;
    }
    feel(open ? 'confirm' : 'tick');
    void settle(el, offset, open ? 0 : size, v, recedeAlongside(openness(offset, size), open ? 1 : 0)).then(() => {
      el.style.willChange = '';
      el.style.borderRadius = '';
      el.style.transform = '';
      clearRecession();
      void nav.endSheet(open);
    });
  };

  const up = (e: PointerEvent) => {
    if (e.pointerId === id) finish(false);
  };
  const cancel = (e: PointerEvent) => {
    if (e.pointerId === id) finish(true);
  };
  const click = (e: MouseEvent) => {
    if (!swallow) return;
    swallow = false;
    e.stopImmediatePropagation();
    e.preventDefault();
  };

  node.addEventListener('pointerdown', down);
  node.addEventListener('click', click, true);
  return () => {
    node.removeEventListener('pointerdown', down);
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', cancel);
    node.removeEventListener('click', click, true);
    clearTimeout(swallowTimer);
  };
}

/** Svelte action for the bar at the bottom: pulled up, it opens Now Playing. */
export function openByDrag(node: HTMLElement) {
  return { destroy: attach(node, 'open') };
}

/** Svelte action for Now Playing's root: pulled down by an element marked `data-sheet-grab` (its top, its cover), it closes. */
export function dismissByDrag(node: HTMLElement) {
  return { destroy: attach(node, 'close') };
}

/**
 * The system's Back gesture held over Now Playing (Android's predictive back): the sheet goes a little way down with the
 * gesture's progress, the page behind it showing and stepping forward again. Let go, it either closes (the cover
 * shrinking into the dock, as the close button does) or comes back up.
 */
export const BACK_PEEK = 0.14;
let peek: { el: HTMLElement; size: number; offset: number } | null = null;

/** Follows the gesture: `progress` 0 to 1. False when there is no Now Playing to move. */
export function peekBack(progress: number): boolean {
  if (!peek) {
    if (!nav.nowPlayingOpen || nav.sheetBusy) return false;
    const el = sheetEl();
    if (!el) return false;
    nav.npCovering = false; // the page behind is drawn again while it shows
    el.style.willChange = 'transform';
    el.style.borderRadius = CLOSE_RADIUS;
    peek = { el, size: el.getBoundingClientRect().height || window.innerHeight, offset: 0 };
  }
  peek.offset = Math.min(1, Math.max(0, progress)) * BACK_PEEK * peek.size;
  peek.el.style.transform = `translateY(${peek.offset}px)`;
  recede(openness(peek.offset, peek.size));
  return true;
}

/** The gesture is over: `commit` closes Now Playing from where it is, otherwise it settles back open. */
export async function endPeek(commit: boolean): Promise<void> {
  const p = peek;
  peek = null;
  if (commit) {
    // The view transition takes its picture of the sheet where the gesture left it; the page's recession is cleared as
    // the closed state is drawn, and the sheet's own styles leave with it.
    nav.closeNowPlaying(undefined, clearRecession);
    return;
  }
  if (!p) return;
  await settle(p.el, p.offset, 0, 0, recedeAlongside(openness(p.offset, p.size), 1));
  p.el.style.willChange = '';
  p.el.style.borderRadius = '';
  p.el.style.transform = '';
  clearRecession();
  nav.npCovering = nav.nowPlayingOpen;
}
