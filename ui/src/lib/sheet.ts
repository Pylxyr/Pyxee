import { tick } from 'svelte';
import { nav } from './nav.svelte';
import { player } from './player.svelte';
import { prefersReducedMotion } from './motion';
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
 *  is there. */
export function settle(
  el: HTMLElement,
  from: number,
  to: number,
  velocity: number,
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
  const done = () => {
    rest();
    a.cancel();
  };
  return a.finished.then(done, done);
}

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
    void settle(el, offset, open ? 0 : size, v).then(() => {
      el.style.willChange = '';
      el.style.borderRadius = '';
      el.style.transform = '';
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
