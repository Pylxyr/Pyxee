import { Velocity } from './spring';
import { prefersReducedMotion, tokenEase } from './motion';
import { feel } from './haptics';

/**
 * The song in the phone's bottom bar can be swiped aside: to the left for the next song, to the right for the one
 * before, as on the lock screen of many phones. The song follows the finger; let go far enough (or flicked), it slides
 * out and the other one slides in from the other side; otherwise it springs back. Only on a phone, and only a drag that
 * is more sideways than up (an upward one opens Now Playing: sheet.ts).
 *
 * Cost: one transform write per move while a finger is on it, and two one-shot Web Animations when it is let go.
 */

/** A sideways move this long starts the swipe. */
export const SWIPE_START_PX = 10;
/** Let go past this share of the bar's width, the song changes. */
export const SWIPE_COMMIT = 0.32;
/** A flick at least this fast (px/s) changes it too, from a shorter move. */
export const SWIPE_FLICK = 650;
export const SWIPE_FLICK_MIN_PX = 28;

export type Skip = 'next' | 'previous';

/** What a swipe that ends at `dx` px (left negative) at `vx` px/s does on a bar `width` px wide. */
export function swipeOutcome(dx: number, vx: number, width: number): Skip | null {
  const far = Math.abs(dx) >= width * SWIPE_COMMIT;
  const flicked = Math.abs(vx) >= SWIPE_FLICK && Math.abs(dx) >= SWIPE_FLICK_MIN_PX && Math.sign(vx) === Math.sign(dx);
  if (!far && !flicked) return null;
  return dx < 0 ? 'next' : 'previous';
}

/** Past a quarter of the width the song gives way less and less, so it never leaves under the finger. */
export function follow(dx: number, width: number): number {
  const free = width * 0.45;
  const a = Math.abs(dx);
  if (a <= free) return dx;
  return Math.sign(dx) * (free + (a - free) * 0.35);
}

export interface SwipeOptions {
  onskip: (skip: Skip) => void;
  /** Whether a swipe may start now (a phone, a song in the bar). */
  enabled: () => boolean;
}

/** Svelte action for the element that moves (the song's cover and title in the bottom bar). */
export function swipeToSkip(node: HTMLElement, opts: SwipeOptions) {
  let options = opts;
  let id = -1;
  let x0 = 0;
  let y0 = 0;
  let dx = 0;
  let phase: 'idle' | 'pressed' | 'swiping' = 'idle';
  let vel = new Velocity();
  let swallow = false;

  const reset = () => {
    node.style.transform = '';
    node.style.opacity = '';
    node.style.willChange = '';
  };

  const down = (e: PointerEvent) => {
    if (phase !== 'idle' || !e.isPrimary || e.button !== 0 || !options.enabled()) return;
    phase = 'pressed';
    id = e.pointerId;
    x0 = e.clientX;
    y0 = e.clientY;
    dx = 0;
    vel = new Velocity();
    vel.push(performance.now(), e.clientX);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
  };

  const stopListening = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    window.removeEventListener('pointercancel', cancel);
  };

  const move = (e: PointerEvent) => {
    if (e.pointerId !== id) return;
    vel.push(performance.now(), e.clientX);
    const mx = e.clientX - x0;
    const my = e.clientY - y0;
    if (phase === 'pressed') {
      if (Math.abs(my) > SWIPE_START_PX && Math.abs(my) >= Math.abs(mx)) {
        phase = 'idle'; // up or down: the sheet's
        stopListening();
        return;
      }
      if (Math.abs(mx) < SWIPE_START_PX) return;
      phase = 'swiping';
      node.style.willChange = 'transform';
      try {
        node.setPointerCapture(id);
      } catch {
        /* gone already */
      }
    }
    dx = mx;
    const width = node.getBoundingClientRect().width || 1;
    node.style.transform = `translateX(${follow(dx, width).toFixed(1)}px)`;
    node.style.opacity = String(1 - Math.min(0.6, Math.abs(dx) / width));
  };

  const finish = (cancelled: boolean) => {
    const was = phase;
    phase = 'idle';
    stopListening();
    if (was !== 'swiping') return;
    swallow = true;
    setTimeout(() => (swallow = false), 80);
    const width = node.getBoundingClientRect().width || 1;
    const shown = follow(dx, width);
    const skip = cancelled ? null : swipeOutcome(dx, vel.perSecond(performance.now()), width);
    const from = { transform: `translateX(${shown}px)`, opacity: node.style.opacity || '1' };
    const quiet = prefersReducedMotion() || typeof node.animate !== 'function';
    if (!skip) {
      if (quiet) return reset();
      const back = node.animate([from, { transform: 'translateX(0px)', opacity: '1' }], { duration: 380, easing: tokenEase('--spring', 'cubic-bezier(0.2, 0.9, 0.3, 1.2)') });
      void back.finished.then(reset, reset);
      return;
    }
    feel('confirm');
    const dir = skip === 'next' ? -1 : 1;
    if (quiet) {
      reset();
      options.onskip(skip);
      return;
    }
    const out = node.animate([from, { transform: `translateX(${dir * width * 0.6}px)`, opacity: '0' }], { duration: 140, easing: 'cubic-bezier(0.3, 0, 1, 1)', fill: 'forwards' });
    const arrive = () => {
      options.onskip(skip);
      const inn = node.animate([{ transform: `translateX(${-dir * width * 0.35}px)`, opacity: '0' }, { transform: 'translateX(0px)', opacity: '1' }], { duration: 420, easing: tokenEase('--spring', 'cubic-bezier(0.2, 0.9, 0.3, 1.1)') });
      out.cancel();
      reset();
      void inn.finished.catch(() => {});
    };
    void out.finished.then(arrive, () => reset());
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
  return {
    update(next: SwipeOptions) {
      options = next;
    },
    destroy() {
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('click', click, true);
      stopListening();
      reset();
    },
  };
}
